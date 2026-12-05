use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::mem::zeroed;
use std::ptr::null_mut;
use std::rc::Rc;

use native_windows_gui as win;
use winapi::shared::windef::{HWND, POINT, RECT};
use winapi::um::commdlg::{CF_FORCEFONTEXIST, CF_INITTOLOGFONTSTRUCT, CF_SCREENFONTS, CHOOSEFONTW, ChooseFontW, CommDlgExtendedError};
use winapi::um::winuser::*;

use super::{error, FaultResult, Property};
use crate::abi::*;

macro_rules! widgets {
    ($($name:ident : $ty:ty),+ $(,)?) => {
        enum Widget { $($name($ty)),+ }
        impl Widget {
            fn control(&self) -> win::ControlHandle {
                match self { $(Self::$name(value) => value.handle),+ }
            }
        }
    };
}

widgets!(
    Window: win::Window, Panel: win::Frame, Label: win::Label, Button: win::Button,
    Input: win::TextInput, Text: win::TextBox, Check: win::CheckBox, Radio: win::RadioButton,
    Combo: win::ComboBox<String>, List: win::ListBox<String>, Slider: win::TrackBar,
    Progress: win::ProgressBar,
);

struct Node {
    widget: Widget,
    parent: Option<usize>,
    visible: bool,
}

type Event = (i32, Vec<Property>);

#[derive(Default)]
struct Events {
    listeners: HashMap<(usize, &'static str), i32>,
    pending: VecDeque<Event>,
    selections: HashMap<usize, isize>,
}

pub(crate) struct Backend {
    bindings: HashMap<usize, win::EventHandler>,
    nodes: Vec<Option<Node>>,
    events: Rc<RefCell<Events>>,
    current: Vec<Property>,
    started: bool,
    bindings_dirty: bool,
}

impl Drop for Backend {
    fn drop(&mut self) {
        for (_, handler) in self.bindings.drain() {
            win::unbind_event_handler(&handler);
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn text(hwnd: HWND) -> String {
    unsafe {
        let mut text = vec![0; GetWindowTextLengthW(hwnd).max(0) as usize + 1];
        let length = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
        String::from_utf16_lossy(&text[..length.max(0) as usize])
    }
}

fn geometry(hwnd: HWND) -> (i32, i32, i32, i32, i32, i32) {
    unsafe {
        let mut outer: RECT = zeroed();
        let mut inner: RECT = zeroed();
        GetWindowRect(hwnd, &mut outer);
        GetClientRect(hwnd, &mut inner);
        let mut pos = POINT { x: outer.left, y: outer.top };
        let parent = GetParent(hwnd);
        if !parent.is_null() { ScreenToClient(parent, &mut pos); }
        (pos.x, pos.y, inner.right, inner.bottom, outer.right - outer.left, outer.bottom - outer.top)
    }
}

fn native_error(error: win::NwgError) -> crate::Fault { super::error(error.to_string()) }

fn emit(events: &mut Events, hwnd: HWND, name: &'static str, args: Vec<Property>) {
    if let Some(&id) = events.listeners.get(&(hwnd as usize, name)) {
        events.pending.push_back((id, args));
    } else if name == "resize" || name == "close" {
        events.pending.push_back((0, Vec::new()));
    }
}

fn callback(cell: &RefCell<Events>, event: win::Event, data: win::EventData, control: win::ControlHandle) {
    use win::Event::*;
    let Some(hwnd) = control.hwnd() else { return };
    let mut events = cell.borrow_mut();
    let (name, args) = match event {
        OnButtonClick | OnLabelClick => {
            let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32 & 0x0f;
            if matches!(style, BS_AUTOCHECKBOX | BS_AUTORADIOBUTTON | BS_CHECKBOX | BS_RADIOBUTTON) {
                let checked = unsafe { SendMessageW(hwnd, BM_GETCHECK, 0, 0) };
                if events.selections.insert(hwnd as usize, checked).unwrap_or(0) != checked {
                    emit(&mut events, hwnd, "change", vec![]);
                }
            }
            ("click", vec![])
        }
        OnButtonDoubleClick | OnLabelDoubleClick | OnListBoxDoubleClick => ("doubleclick", vec![]),
        OnComboxBoxSelection | OnListBoxSelect | TrackBarUpdated | OnTextInput => ("change", vec![]),
        OnMouseMove => {
            let mut point: POINT = unsafe { zeroed() };
            unsafe { GetCursorPos(&mut point); ScreenToClient(hwnd, &mut point); }
            ("mousemove", vec![Property::Int(point.x), Property::Int(point.y)])
        }
        OnKeyPress | OnKeyRelease => {
            let key = match data {
                win::EventData::OnKey(code) if code == VK_RETURN as u32 => "Enter".into(),
                win::EventData::OnKey(code) if code == VK_ESCAPE as u32 => "Escape".into(),
                win::EventData::OnKey(code) if code == VK_TAB as u32 => "Tab".into(),
                win::EventData::OnKey(code) => char::from_u32(code).filter(|c| c.is_ascii_alphanumeric()).map_or_else(|| code.to_string(), |c| c.to_string()),
                _ => String::new(),
            };
            (if event == OnKeyPress { "keydown" } else { "keyup" }, vec![Property::Text(key)])
        }
        OnResize => {
            let (_, _, width, height, _, _) = geometry(hwnd);
            ("resize", vec![Property::Int(width), Property::Int(height)])
        }
        OnWindowClose => {
            if let win::EventData::OnWindowClose(close) = data { close.close(false); }
            unsafe { ShowWindow(hwnd, SW_HIDE); }
            ("close", vec![])
        }
        _ => return,
    };
    emit(&mut events, hwnd, name, args);
}

impl Backend {
    pub(crate) fn new() -> FaultResult<Self> {
        win::init().map_err(native_error)?;
        Ok(Self { bindings: HashMap::new(), nodes: Vec::new(), events: Default::default(), current: Vec::new(), started: false, bindings_dirty: true })
    }

    fn node(&self, id: usize) -> FaultResult<&Node> {
        self.nodes.get(id).and_then(Option::as_ref).ok_or_else(|| error("the GUI component was destroyed"))
    }

    pub(crate) fn create(&mut self, kind: &str, parent: Option<usize>) -> FaultResult<usize> {
        let parent_handle = parent.map(|parent| self.node(parent).map(|node| node.widget.control())).transpose()?;
        let widget = if matches!(kind, "window" | "dialog") {
            let mut widget = win::Window::default();
            win::Window::builder().flags(win::WindowFlags::MAIN_WINDOW).size((640, 480))
                .title("Axtra").build(&mut widget).map_err(native_error)?;
            Widget::Window(widget)
        } else {
            let parent_handle = parent_handle.ok_or_else(|| error("a child component needs a parent"))?;
            let y = self.nodes.iter().flatten().filter(|node| node.parent == parent)
                .filter_map(|node| node.widget.control().hwnd())
                .map(|hwnd| { let (_, y, _, _, _, h) = geometry(hwnd); y + h + 6 }).max().unwrap_or(8);
            macro_rules! child {
                ($variant:ident, $ty:ident) => {{
                    let mut child = win::$ty::default();
                    win::$ty::builder().parent(parent_handle).position((8, y)).build(&mut child).map_err(native_error)?;
                    Widget::$variant(child)
                }};
            }
            match kind {
                "panel" | "group" => child!(Panel, Frame),
                "label" => child!(Label, Label),
                "button" => child!(Button, Button),
                "textbox" => child!(Input, TextInput),
                "textarea" => child!(Text, TextBox),
                "checkbox" => child!(Check, CheckBox),
                "radio" => child!(Radio, RadioButton),
                "combobox" => child!(Combo, ComboBox),
                "list" => child!(List, ListBox),
                "slider" => child!(Slider, TrackBar),
                "progressbar" => child!(Progress, ProgressBar),
                _ => return Err(error(format!("the Windows GUI backend has no {kind} control"))),
            }
        };
        let id = self.nodes.len();
        self.nodes.push(Some(Node { widget, parent, visible: true }));
        self.bindings_dirty = true;
        Ok(id)
    }

    pub(crate) fn get(&mut self, id: usize, name: &str) -> FaultResult<Property> {
        let node = self.node(id)?;
        let hwnd = node.widget.control().hwnd().unwrap();
        Ok(match name {
            "title" | "text" => Property::Text(text(hwnd)),
            "x" | "y" | "width" | "height" => {
                let (x, y, w, h, _, _) = geometry(hwnd);
                Property::Real(f64::from(match name { "x" => x, "y" => y, "width" => w, _ => h }))
            }
            "visible" => Property::Bool(if self.started { unsafe { IsWindowVisible(hwnd) != 0 } } else { node.visible }),
            "enabled" => Property::Bool(unsafe { IsWindowEnabled(hwnd) != 0 }),
            "readonly" => Property::Bool(unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32 & ES_READONLY != 0),
            "checked" => Property::Bool(unsafe { SendMessageW(hwnd, BM_GETCHECK, 0, 0) } != 0),
            "selected" => Property::Int(match &node.widget {
                Widget::Combo(widget) => widget.selection(),
                Widget::List(widget) => widget.selection(),
                _ => return Err(error("selected requires a list or combobox")),
            }.map_or(-1, |index| index as i32)),
            "items" => Property::Items(match &node.widget {
                Widget::Combo(widget) => widget.collection().clone(),
                Widget::List(widget) => widget.collection().clone(),
                _ => return Err(error("items requires a list or combobox")),
            }),
            "value" => Property::Int(match &node.widget {
                Widget::Slider(widget) => widget.pos() as i32,
                Widget::Progress(widget) => widget.pos() as i32,
                _ => return Err(error("value requires a slider or progressbar")),
            }),
            _ => return Err(error(format!("property {name} is unavailable on this Windows component"))),
        })
    }

    pub(crate) fn set(&mut self, id: usize, name: &str, value: Property) -> FaultResult<()> {
        let node = self.node(id)?;
        let hwnd = node.widget.control().hwnd().unwrap();
        match name {
            "text" | "title" => {
                let value = value.string()?;
                if value != text(hwnd) { unsafe { SetWindowTextW(hwnd, wide(value).as_ptr()); } }
            }
            "x" | "y" | "width" | "height" => {
                let (mut x, mut y, mut width, mut height, ow, oh) = geometry(hwnd);
                if !matches!(value, Property::Empty) {
                    let coordinate = value.int()?;
                    let original = match name { "x" => &mut x, "y" => &mut y, "width" => &mut width, _ => &mut height };
                    if coordinate != *original {
                        *original = coordinate;
                        let (_, _, cw, ch, _, _) = geometry(hwnd);
                        unsafe { SetWindowPos(hwnd, null_mut(), x, y, width.max(0) + (ow - cw), height.max(0) + (oh - ch), SWP_NOZORDER | SWP_NOACTIVATE); }
                    }
                }
            }
            "visible" => {
                let visible = value.boolean()?;
                if self.started || !matches!(node.widget, Widget::Window(_)) {
                    unsafe { ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE }); }
                }
                self.nodes[id].as_mut().unwrap().visible = visible;
            }
            "enabled" => unsafe { winapi::um::winuser::EnableWindow(hwnd, i32::from(value.boolean()?)); },
            "readonly" => unsafe { SendMessageW(hwnd, u32::from(EM_SETREADONLY), usize::from(value.boolean()?), 0); },
            "checked" => {
                let checked = usize::from(value.boolean()?);
                unsafe { SendMessageW(hwnd, BM_SETCHECK, checked, 0); }
                self.events.borrow_mut().selections.insert(hwnd as usize, checked as isize);
            }
            "items" => {
                let Property::Items(items) = value else { return Err(error("items needs str[]")); };
                match &node.widget {
                    Widget::Combo(widget) => { if *widget.collection() != items { widget.set_collection(items); } }
                    Widget::List(widget) => { if *widget.collection() != items { widget.set_collection(items); } }
                    _ => return Err(error("items requires a list or combobox")),
                }
            }
            "selected" => {
                let selected = usize::try_from(value.int()?).ok();
                match &node.widget {
                    Widget::Combo(widget) => widget.set_selection(selected),
                    Widget::List(widget) => widget.set_selection(selected),
                    _ => return Err(error("selected requires a list or combobox")),
                }
            }
            "value" => {
                let value = value.int()?.max(0);
                match &node.widget {
                    Widget::Slider(widget) => widget.set_pos(value as usize),
                    Widget::Progress(widget) => widget.set_pos(value as u32),
                    _ => return Err(error("value requires a slider or progressbar")),
                }
            }
            _ => return Err(error(format!("property {name} is unavailable on this Windows component"))),
        }
        Ok(())
    }

    pub(crate) fn listen(&mut self, id: usize, name: &str, event: i32) -> FaultResult<()> {
        let hwnd = self.node(id)?.widget.control().hwnd().unwrap();
        let name = match name {
            "click" => "click", "change" => "change", "close" => "close", "resize" => "resize",
            "doubleclick" => "doubleclick", "keydown" => "keydown", "keyup" => "keyup", "mousemove" => "mousemove",
            _ => return Err(error(format!("event {name} is unavailable on this Windows component"))),
        };
        self.events.borrow_mut().listeners.insert((hwnd as usize, name), event);
        Ok(())
    }

    pub(crate) fn poll(&mut self) -> FaultResult<i32> {
        if self.bindings_dirty {
            for (_, binding) in self.bindings.drain() { win::unbind_event_handler(&binding); }
            for (id, node) in self.nodes.iter().enumerate().filter_map(|(id, node)| node.as_ref().map(|node| (id, node))) {
                if matches!(node.widget, Widget::Window(_)) {
                    let control = node.widget.control();
                    let events = self.events.clone();
                    let binding = win::full_bind_event_handler(&control, move |event, data, source| callback(&events, event, data, source));
                    self.bindings.insert(id, binding);
                    if !self.started && node.visible { unsafe { ShowWindow(control.hwnd().unwrap(), SW_SHOW); } }
                }
            }
            self.started = true;
            self.bindings_dirty = false;
        }
        loop {
            if let Some((event, args)) = self.events.borrow_mut().pending.pop_front() {
                self.current = args;
                return Ok(event);
            }
            let visible = self.nodes.iter().flatten().any(|node| matches!(node.widget, Widget::Window(_))
                && unsafe { IsWindowVisible(node.widget.control().hwnd().unwrap()) != 0 });
            if !visible { return Ok(-1); }
            unsafe {
                let mut message: MSG = zeroed();
                match GetMessageW(&mut message, null_mut(), 0, 0) {
                    -1 => return Err(error("Windows failed to read a GUI message")),
                    0 => return Ok(-1),
                    _ => if IsDialogMessageW(GetAncestor(message.hwnd, GA_ROOT), &mut message) == 0 {
                        TranslateMessage(&message);
                        DispatchMessageW(&message);
                    },
                }
            }
        }
    }

    pub(crate) fn event_arg(&self, index: usize) -> Property {
        self.current.get(index).cloned().unwrap_or(Property::Empty)
    }

    pub(crate) fn close(&mut self, id: usize, window_only: bool) -> FaultResult<()> {
        if window_only {
            let node = self.node(id)?;
            if !matches!(node.widget, Widget::Window(_)) { return Err(error("close_window expects a window")); }
            self.set(id, "visible", Property::Bool(false))?;
            return Ok(());
        }
        self.node(id)?;
        // Unsubclass while all native child handles are still valid.
        let roots: Vec<_> = self.bindings.drain().collect();
        for (_, handler) in roots { win::unbind_event_handler(&handler); }
        let mut stack = vec![id];
        for other in id + 1..self.nodes.len() {
            if self.nodes[other].as_ref().and_then(|node| node.parent).is_some_and(|parent| stack.contains(&parent)) {
                stack.push(other);
            }
        }
        for id in stack.into_iter().rev() {
            if let Some(node) = self.nodes[id].take() {
                let hwnd = node.widget.control().hwnd().unwrap() as usize;
                self.events.borrow_mut().listeners.retain(|(other, _), _| *other != hwnd);
            }
        }
        self.bindings_dirty = true;
        Ok(())
    }

    pub(crate) fn message_box(&mut self, title: &str, message: &str, confirm: bool) -> FaultResult<bool> {
        let flags = if confirm { MB_OKCANCEL | MB_ICONQUESTION } else { MB_OK | MB_ICONINFORMATION };
        let result = unsafe { MessageBoxW(null_mut(), wide(message).as_ptr(), wide(title).as_ptr(), flags) };
        if result == 0 { Err(error("Windows could not open the message box")) } else { Ok(result == IDOK) }
    }

    pub(crate) fn files(&mut self, op: u32) -> FaultResult<Property> {
        use win::FileDialogAction::{Open, OpenDirectory, Save};
        let mut dialog = win::FileDialog::default();
        let action = match op { GUI_SELECT_DIR => OpenDirectory, GUI_SAVE_FILE => Save, _ => Open };
        win::FileDialog::builder().action(action).multiselect(op == GUI_SELECT_FILES).build(&mut dialog).map_err(native_error)?;
        let parent = self.nodes.iter().flatten().find(|node| matches!(node.widget, Widget::Window(_)) && node.visible).map(|node| node.widget.control());
        if !dialog.run(parent) { return Ok(Property::Empty); }
        Ok(if op == GUI_SELECT_FILES {
            Property::Items(dialog.get_selected_items().map_err(native_error)?.into_iter().map(|value| value.to_string_lossy().into_owned()).collect())
        } else {
            Property::Text(dialog.get_selected_item().map_err(native_error)?.to_string_lossy().into_owned())
        })
    }

    fn dialog_parent(&self) -> Option<win::ControlHandle> {
        self.nodes.iter().flatten()
            .find(|node| matches!(node.widget, Widget::Window(_)) && node.visible)
            .map(|node| node.widget.control())
    }

    pub(crate) fn select_color(&mut self) -> FaultResult<Property> {
        let mut dialog = win::ColorDialog::default();
        win::ColorDialog::builder().build(&mut dialog).map_err(native_error)?;
        Ok(if dialog.run(self.dialog_parent()) { super::selected_color(dialog.color()) } else { Property::Empty })
    }

    pub(crate) fn select_font(&mut self) -> FaultResult<Property> {
        let mut metrics: NONCLIENTMETRICSW = unsafe { zeroed() };
        metrics.cbSize = size_of::<NONCLIENTMETRICSW>() as u32;
        let initialized = unsafe {
            SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, metrics.cbSize, (&mut metrics as *mut NONCLIENTMETRICSW).cast(), 0)
        } != 0;
        let mut font = metrics.lfMessageFont;
        let mut dialog: CHOOSEFONTW = unsafe { zeroed() };
        dialog.lStructSize = size_of::<CHOOSEFONTW>() as u32;
        dialog.hwndOwner = self.dialog_parent().and_then(|control| control.hwnd()).unwrap_or(null_mut());
        dialog.lpLogFont = &mut font;
        dialog.Flags = CF_SCREENFONTS | CF_FORCEFONTEXIST;
        if initialized { dialog.Flags |= CF_INITTOLOGFONTSTRUCT; }
        if unsafe { ChooseFontW(&mut dialog) } == 0 {
            let code = unsafe { CommDlgExtendedError() };
            return if code == 0 { Ok(Property::Empty) } else { Err(error(format!("Windows could not open the font dialog ({code:#x})"))) };
        }
        let face = font.lfFaceName.split(|&unit| unit == 0).next().unwrap_or_default();
        Ok(Property::Text(String::from_utf16_lossy(face)))
    }
}
