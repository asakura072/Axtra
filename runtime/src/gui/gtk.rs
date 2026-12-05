use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::null_mut;
use std::rc::Rc;

use super::{error, FaultResult, Property};
use crate::abi::*;

type Widget = *mut c_void;
type Signal = unsafe extern "C" fn();
type DestroySignal = unsafe extern "C" fn(Widget, Widget);

macro_rules! gtk_api {
    ($($name:ident : $ty:ty),+ $(,)?) => {
        struct Gtk { $( $name: $ty ),+ }
        impl Gtk {
            unsafe fn load(handle: Widget) -> FaultResult<Self> {
                Ok(Self { $($name: {
                    let name = concat!(stringify!($name), "\0");
                    let ptr = unsafe { libc::dlsym(handle, name.as_ptr().cast()) };
                    if ptr.is_null() {
                        return Err(error(format!("GTK 3 does not export {}", stringify!($name))));
                    }
                    unsafe { std::mem::transmute::<Widget, $ty>(ptr) }
                }),+ })
            }
        }
    };
}

gtk_api!(
    gtk_init_check: unsafe extern "C" fn(Widget, Widget) -> c_int,
    gtk_window_new: unsafe extern "C" fn(c_int) -> Widget,
    gtk_window_set_default_size: unsafe extern "C" fn(Widget, c_int, c_int),
    gtk_window_resize: unsafe extern "C" fn(Widget, c_int, c_int),
    gtk_window_move: unsafe extern "C" fn(Widget, c_int, c_int),
    gtk_window_set_title: unsafe extern "C" fn(Widget, *const c_char),
    gtk_window_get_title: unsafe extern "C" fn(Widget) -> *const c_char,
    gtk_container_add: unsafe extern "C" fn(Widget, Widget),
    gtk_fixed_new: unsafe extern "C" fn() -> Widget,
    gtk_fixed_put: unsafe extern "C" fn(Widget, Widget, c_int, c_int),
    gtk_fixed_move: unsafe extern "C" fn(Widget, Widget, c_int, c_int),
    gtk_label_new: unsafe extern "C" fn(*const c_char) -> Widget,
    gtk_label_get_text: unsafe extern "C" fn(Widget) -> *const c_char,
    gtk_label_set_text: unsafe extern "C" fn(Widget, *const c_char),
    gtk_button_new: unsafe extern "C" fn() -> Widget,
    gtk_button_get_label: unsafe extern "C" fn(Widget) -> *const c_char,
    gtk_button_set_label: unsafe extern "C" fn(Widget, *const c_char),
    gtk_entry_new: unsafe extern "C" fn() -> Widget,
    gtk_entry_get_text: unsafe extern "C" fn(Widget) -> *const c_char,
    gtk_entry_set_text: unsafe extern "C" fn(Widget, *const c_char),
    gtk_editable_get_editable: unsafe extern "C" fn(Widget) -> c_int,
    gtk_editable_set_editable: unsafe extern "C" fn(Widget, c_int),
    gtk_check_button_new: unsafe extern "C" fn() -> Widget,
    gtk_radio_button_new: unsafe extern "C" fn(Widget) -> Widget,
    gtk_toggle_button_get_active: unsafe extern "C" fn(Widget) -> c_int,
    gtk_toggle_button_set_active: unsafe extern "C" fn(Widget, c_int),
    gtk_combo_box_text_new: unsafe extern "C" fn() -> Widget,
    gtk_combo_box_text_remove_all: unsafe extern "C" fn(Widget),
    gtk_combo_box_text_append_text: unsafe extern "C" fn(Widget, *const c_char),
    gtk_combo_box_get_active: unsafe extern "C" fn(Widget) -> c_int,
    gtk_combo_box_set_active: unsafe extern "C" fn(Widget, c_int),
    gtk_separator_new: unsafe extern "C" fn(c_int) -> Widget,
    gtk_scale_new_with_range: unsafe extern "C" fn(c_int, f64, f64, f64) -> Widget,
    gtk_range_get_value: unsafe extern "C" fn(Widget) -> f64,
    gtk_range_set_value: unsafe extern "C" fn(Widget, f64),
    gtk_progress_bar_new: unsafe extern "C" fn() -> Widget,
    gtk_progress_bar_get_fraction: unsafe extern "C" fn(Widget) -> f64,
    gtk_progress_bar_set_fraction: unsafe extern "C" fn(Widget, f64),
    gtk_widget_show: unsafe extern "C" fn(Widget),
    gtk_widget_hide: unsafe extern "C" fn(Widget),
    gtk_widget_destroy: unsafe extern "C" fn(Widget),
    gtk_widget_get_visible: unsafe extern "C" fn(Widget) -> c_int,
    gtk_widget_set_sensitive: unsafe extern "C" fn(Widget, c_int),
    gtk_widget_get_sensitive: unsafe extern "C" fn(Widget) -> c_int,
    gtk_widget_set_size_request: unsafe extern "C" fn(Widget, c_int, c_int),
    gtk_widget_get_allocated_width: unsafe extern "C" fn(Widget) -> c_int,
    gtk_widget_get_allocated_height: unsafe extern "C" fn(Widget) -> c_int,
    gtk_widget_set_opacity: unsafe extern "C" fn(Widget, f64),
    gtk_widget_get_opacity: unsafe extern "C" fn(Widget) -> f64,
    gtk_main_iteration_do: unsafe extern "C" fn(c_int) -> c_int,
    gtk_dialog_run: unsafe extern "C" fn(Widget) -> c_int,
    gtk_message_dialog_new: unsafe extern "C" fn(Widget, c_int, c_int, c_int, *const c_char, ...) -> Widget,
    gtk_file_chooser_dialog_new: unsafe extern "C" fn(*const c_char, Widget, c_int, *const c_char, ...) -> Widget,
    gtk_file_chooser_set_select_multiple: unsafe extern "C" fn(Widget, c_int),
    gtk_file_chooser_get_filename: unsafe extern "C" fn(Widget) -> *mut c_char,
    gtk_file_chooser_get_filenames: unsafe extern "C" fn(Widget) -> *mut List,
    gtk_color_chooser_dialog_new: unsafe extern "C" fn(*const c_char, Widget) -> Widget,
    gtk_color_chooser_set_use_alpha: unsafe extern "C" fn(Widget, c_int),
    gtk_color_chooser_get_rgba: unsafe extern "C" fn(Widget, *mut Rgba),
    gtk_font_chooser_dialog_new: unsafe extern "C" fn(*const c_char, Widget) -> Widget,
    gtk_font_chooser_get_font_family: unsafe extern "C" fn(Widget) -> Widget,
    pango_font_family_get_name: unsafe extern "C" fn(Widget) -> *const c_char,
    g_free: unsafe extern "C" fn(Widget),
    g_slist_free: unsafe extern "C" fn(*mut List),
    g_signal_connect_data: unsafe extern "C" fn(Widget, *const c_char, Option<Signal>, Widget, Option<DestroySignal>, u32) -> libc::c_ulong,
);

#[repr(C)]
struct List { data: Widget, next: *mut List }

#[repr(C)]
struct Allocation { x: c_int, y: c_int, width: c_int, height: c_int }

#[derive(Default)]
#[repr(C)]
struct Rgba { red: f64, green: f64, blue: f64, alpha: f64 }

type Event = (i32, Vec<Property>);
type Queue = Rc<RefCell<VecDeque<Event>>>;

struct Handler { queue: Queue, id: i32 }

unsafe extern "C" fn release(signal: Widget, _: Widget) { drop(unsafe { Box::from_raw(signal.cast::<Handler>()) }); }
unsafe extern "C" fn signal(_: Widget, signal: Widget) {
    let handler = unsafe { &*signal.cast::<Handler>() };
    handler.queue.borrow_mut().push_back((handler.id, vec![]));
}
unsafe extern "C" fn resize(_: Widget, allocation: *const Allocation, signal: Widget) {
    let handler = unsafe { &*signal.cast::<Handler>() };
    let allocation = unsafe { &*allocation };
    handler.queue.borrow_mut().push_back((handler.id, vec![Property::Int(allocation.width), Property::Int(allocation.height)]));
}
unsafe extern "C" fn close_window(widget: Widget, _: Widget, data: Widget) -> c_int {
    let (hide, queue, id) = unsafe { &*data.cast::<CloseSignal>() };
    unsafe { hide(widget); }
    queue.borrow_mut().push_back((*id, vec![]));
    1
}

type CloseSignal = (unsafe extern "C" fn(Widget), Queue, i32);
unsafe extern "C" fn release_close(data: Widget, _: Widget) { drop(unsafe { Box::from_raw(data.cast::<CloseSignal>()) }); }

struct Node {
    kind: String,
    widget: Widget,
    container: Widget,
    parent: Option<usize>,
    visible: bool,
    close_id: i32,
    resize_id: i32,
    x: i32, y: i32, width: i32, height: i32,
    items: Vec<String>,
}

pub(crate) struct Backend {
    api: Gtk,
    nodes: Vec<Option<Node>>,
    queue: Queue,
    current: Vec<Property>,
    started: bool,
}

fn c_text(value: &str) -> FaultResult<CString> { CString::new(value).map_err(|_| error("GUI text cannot contain NUL")) }
fn read_text(value: *const c_char) -> String {
    if value.is_null() { String::new() } else { unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned() }
}

impl Drop for Backend {
    fn drop(&mut self) {
        for node in self.nodes.iter().flatten().filter(|node| node.parent.is_none()) {
            unsafe { (self.api.gtk_widget_destroy)(node.widget); }
        }
        // GTK registers process-wide types. Keep its library loaded.
    }
}

impl Backend {
    pub(crate) fn new() -> FaultResult<Self> {
        let handle = unsafe { libc::dlopen(c"libgtk-3.so.0".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if handle.is_null() { return Err(error("the Linux GUI backend requires GTK 3 (libgtk-3.so.0)")); }
        let api = unsafe { Gtk::load(handle)? };
        if unsafe { (api.gtk_init_check)(null_mut(), null_mut()) } == 0 {
            return Err(error("GTK could not connect to a graphical session"));
        }
        Ok(Self { api, nodes: vec![], queue: Default::default(), current: vec![], started: false })
    }

    fn node(&self, id: usize) -> FaultResult<&Node> {
        self.nodes.get(id).and_then(Option::as_ref).ok_or_else(|| error("the GUI component was destroyed"))
    }

    pub(crate) fn create(&mut self, kind: &str, parent: Option<usize>) -> FaultResult<usize> {
        let api = &self.api;
        let widget = unsafe { match kind {
            "window" | "dialog" => (api.gtk_window_new)(0),
            "panel" | "group" => (api.gtk_fixed_new)(),
            "label" => (api.gtk_label_new)(c"".as_ptr()),
            "button" => (api.gtk_button_new)(),
            "textbox" => (api.gtk_entry_new)(),
            "checkbox" => (api.gtk_check_button_new)(),
            "radio" => (api.gtk_radio_button_new)(null_mut()),
            "combobox" => (api.gtk_combo_box_text_new)(),
            "slider" => (api.gtk_scale_new_with_range)(0, 0.0, 100.0, 1.0),
            "progressbar" => (api.gtk_progress_bar_new)(),
            "separator" => (api.gtk_separator_new)(0),
            _ => return Err(error(format!("the GTK GUI backend has no {kind} control"))),
        } };
        let (container, x, y, width, height) = if let Some(parent) = parent {
            let dest = self.node(parent)?.container;
            if dest.is_null() { return Err(error("the parent is not a GUI container")); }
            let y = self.nodes.iter().flatten().filter(|node| node.parent == Some(parent))
                .map(|node| node.y + node.height.max(24) + 6).max().unwrap_or(8);
            unsafe { (api.gtk_fixed_put)(dest, widget, 8, y); (api.gtk_widget_show)(widget); }
            (if matches!(kind, "panel" | "group") { widget } else { null_mut() }, 8, y, -1, -1)
        } else {
            let child = unsafe { (api.gtk_fixed_new)() };
            unsafe { (api.gtk_container_add)(widget, child); (api.gtk_window_set_default_size)(widget, 640, 480); (api.gtk_widget_show)(child); }
            (child, 0, 0, 640, 480)
        };
        let id = self.nodes.len();
        self.nodes.push(Some(Node { kind: kind.into(), widget, container, parent, visible: true, close_id: 0, resize_id: 0, x, y, width, height, items: vec![] }));
        Ok(id)
    }

    pub(crate) fn get(&mut self, id: usize, name: &str) -> FaultResult<Property> {
        let node = self.node(id)?;
        let widget = node.widget;
        let api = &self.api;
        Ok(unsafe { match (name, node.kind.as_str()) {
            ("text" | "title", "window" | "dialog") => Property::Text(read_text((api.gtk_window_get_title)(widget))),
            ("text", "label") => Property::Text(read_text((api.gtk_label_get_text)(widget))),
            ("text", "textbox") => Property::Text(read_text((api.gtk_entry_get_text)(widget))),
            ("text", "button" | "checkbox" | "radio") => Property::Text(read_text((api.gtk_button_get_label)(widget))),
            ("x", _) => Property::Real(f64::from(node.x)),
            ("y", _) => Property::Real(f64::from(node.y)),
            ("width" | "height", _) => {
                let allocated = if name == "width" { (api.gtk_widget_get_allocated_width)(widget) } else { (api.gtk_widget_get_allocated_height)(widget) };
                let recorded = if name == "width" { node.width } else { node.height };
                Property::Real(f64::from(if self.started && allocated > 1 { allocated } else { recorded.max(1) }))
            }
            ("visible", _) => Property::Bool(if self.started { (api.gtk_widget_get_visible)(widget) != 0 } else { node.visible }),
            ("enabled", _) => Property::Bool((api.gtk_widget_get_sensitive)(widget) != 0),
            ("opacity", _) => Property::Real((api.gtk_widget_get_opacity)(widget)),
            ("readonly", "textbox") => Property::Bool((api.gtk_editable_get_editable)(widget) == 0),
            ("checked", "checkbox" | "radio") => Property::Bool((api.gtk_toggle_button_get_active)(widget) != 0),
            ("items", "combobox") => Property::Items(node.items.clone()),
            ("selected", "combobox") => Property::Int((api.gtk_combo_box_get_active)(widget)),
            ("value", "slider") => Property::Int((api.gtk_range_get_value)(widget).round() as i32),
            ("value", "progressbar") => Property::Int(((api.gtk_progress_bar_get_fraction)(widget) * 100.0).round() as i32),
            _ => return Err(error(format!("property {name} is unavailable on this GTK component"))),
        } })
    }

    pub(crate) fn set(&mut self, id: usize, name: &str, value: Property) -> FaultResult<()> {
        let node = self.node(id)?;
        let parent = node.parent.map(|id| self.node(id).map(|node| node.container)).transpose()?;
        let widget = node.widget;
        let node = self.nodes[id].as_mut().unwrap();
        let api = &self.api;
        unsafe { match (name, node.kind.as_str()) {
            ("text" | "title", "window" | "dialog") => (api.gtk_window_set_title)(widget, c_text(value.string()?)?.as_ptr()),
            ("text", "label") => (api.gtk_label_set_text)(widget, c_text(value.string()?)?.as_ptr()),
            ("text", "textbox") => {
                if value.string()? != read_text((api.gtk_entry_get_text)(widget)) {
                    (api.gtk_entry_set_text)(widget, c_text(value.string()?)?.as_ptr());
                }
            }
            ("text", "button" | "checkbox" | "radio") => (api.gtk_button_set_label)(widget, c_text(value.string()?)?.as_ptr()),
            ("x" | "y", _) if !matches!(value, Property::Empty) => {
                let position = value.int()?;
                let coordinate = if name == "x" { &mut node.x } else { &mut node.y };
                if *coordinate != position {
                    *coordinate = position;
                    if let Some(parent) = parent { (api.gtk_fixed_move)(parent, widget, node.x, node.y); }
                    else { (api.gtk_window_move)(widget, node.x, node.y); }
                }
            }
            ("width" | "height", _) => {
                let requested = if matches!(value, Property::Empty) { -1 } else { value.int()?.max(1) };
                let size = if name == "width" { &mut node.width } else { &mut node.height };
                if *size != requested {
                    *size = requested;
                    if parent.is_some() { (api.gtk_widget_set_size_request)(widget, node.width, node.height); }
                    else if self.started { (api.gtk_window_resize)(widget, node.width.max(1), node.height.max(1)); }
                    else { (api.gtk_window_set_default_size)(widget, node.width, node.height); }
                }
            }
            ("visible", _) => {
                node.visible = value.boolean()?;
                if self.started || parent.is_some() {
                    if node.visible { (api.gtk_widget_show)(widget); } else { (api.gtk_widget_hide)(widget); }
                }
            }
            ("enabled", _) => (api.gtk_widget_set_sensitive)(widget, i32::from(value.boolean()?)),
            ("opacity", _) => (api.gtk_widget_set_opacity)(widget, value.number()?.clamp(0.0, 1.0)),
            ("readonly", "textbox") => (api.gtk_editable_set_editable)(widget, i32::from(!value.boolean()?)),
            ("checked", "checkbox" | "radio") => (api.gtk_toggle_button_set_active)(widget, i32::from(value.boolean()?)),
            ("selected", "combobox") => (api.gtk_combo_box_set_active)(widget, value.int()?),
            ("items", "combobox") => {
                let Property::Items(items) = value else { return Err(error("items requires str[]")); };
                if items != node.items {
                    let encoded = items.iter().map(|value| c_text(value)).collect::<FaultResult<Vec<_>>>()?;
                    (api.gtk_combo_box_text_remove_all)(widget);
                    for item in encoded { (api.gtk_combo_box_text_append_text)(widget, item.as_ptr()); }
                    node.items = items;
                }
            }
            ("value", "slider") => (api.gtk_range_set_value)(widget, value.number()?),
            ("value", "progressbar") => (api.gtk_progress_bar_set_fraction)(widget, (value.number()? / 100.0).clamp(0.0, 1.0)),
            _ => return Err(error(format!("property {name} is unavailable on this GTK component"))),
        } }
        Ok(())
    }

    pub(crate) fn listen(&mut self, id: usize, name: &str, event: i32) -> FaultResult<()> {
        let node = self.node(id)?;
        let native = match (name, node.kind.as_str()) {
            ("close", "window" | "dialog") => { self.nodes[id].as_mut().unwrap().close_id = event; return Ok(()); }
            ("resize", "window" | "dialog") => { self.nodes[id].as_mut().unwrap().resize_id = event; return Ok(()); }
            ("click", "button" | "radio" | "checkbox") => c"clicked",
            ("change", "checkbox" | "radio") => c"toggled",
            ("change", "combobox" | "textbox") => c"changed",
            ("change", "slider") => c"value-changed",
            _ => return Err(error(format!("event {name} is unavailable on this GTK component"))),
        };
        let data = Box::into_raw(Box::new(Handler { queue: self.queue.clone(), id: event })).cast();
        let callback = unsafe { std::mem::transmute::<unsafe extern "C" fn(Widget, Widget), Signal>(signal) };
        unsafe { (self.api.g_signal_connect_data)(node.widget, native.as_ptr(), Some(callback), data, Some(release), 0); }
        Ok(())
    }

    pub(crate) fn poll(&mut self) -> FaultResult<i32> {
        let api = &self.api;
        if !self.started {
            for node in self.nodes.iter().flatten().filter(|node| node.parent.is_none()) {
                let data = Box::into_raw(Box::new((api.gtk_widget_hide, self.queue.clone(), node.close_id))).cast();
                let closing = unsafe { std::mem::transmute::<unsafe extern "C" fn(Widget, Widget, Widget) -> c_int, Signal>(close_window) };
                let resized = unsafe { std::mem::transmute::<unsafe extern "C" fn(Widget, *const Allocation, Widget), Signal>(resize) };
                let size_data = Box::into_raw(Box::new(Handler { queue: self.queue.clone(), id: node.resize_id })).cast();
                unsafe {
                    (api.g_signal_connect_data)(node.widget, c"delete-event".as_ptr(), Some(closing), data, Some(release_close), 0);
                    (api.g_signal_connect_data)(node.widget, c"size-allocate".as_ptr(), Some(resized), size_data, Some(release), 0);
                    if node.visible { (api.gtk_widget_show)(node.widget); }
                }
            }
            self.started = true;
        }
        loop {
            if let Some((event, args)) = self.queue.borrow_mut().pop_front() { self.current = args; return Ok(event); }
            if !self.nodes.iter().flatten().any(|node| node.parent.is_none() && unsafe { (api.gtk_widget_get_visible)(node.widget) != 0 }) {
                return Ok(-1);
            }
            unsafe { (api.gtk_main_iteration_do)(1); }
        }
    }

    pub(crate) fn event_arg(&self, index: usize) -> Property { self.current.get(index).cloned().unwrap_or(Property::Empty) }

    pub(crate) fn close(&mut self, id: usize, window_only: bool) -> FaultResult<()> {
        let node = self.node(id)?;
        if window_only {
            if node.parent.is_some() { return Err(error("close_window expects a window")); }
            return self.set(id, "visible", Property::Bool(false));
        }
        unsafe { (self.api.gtk_widget_destroy)(node.widget); }
        let mut removed = vec![id];
        for (other, entry) in self.nodes.iter_mut().enumerate().skip(id) {
            if other == id || entry.as_ref().and_then(|node| node.parent).is_some_and(|parent| removed.contains(&parent)) {
                *entry = None;
                if other != id { removed.push(other); }
            }
        }
        Ok(())
    }

    pub(crate) fn message_box(&mut self, title: &str, text: &str, confirm: bool) -> FaultResult<bool> {
        let text = c_text(text)?;
        let title = c_text(title)?;
        Ok(unsafe {
            let dialog = (self.api.gtk_message_dialog_new)(null_mut(), 1, if confirm { 2 } else { 0 }, if confirm { 5 } else { 1 }, c"%s".as_ptr(), text.as_ptr());
            (self.api.gtk_window_set_title)(dialog, title.as_ptr());
            let result = (self.api.gtk_dialog_run)(dialog);
            (self.api.gtk_widget_destroy)(dialog);
            result == -5
        })
    }

    pub(crate) fn files(&mut self, op: u32) -> FaultResult<Property> {
        let api = &self.api;
        let action = match op { GUI_SAVE_FILE => 1, GUI_SELECT_DIR => 2, _ => 0 };
        Ok(unsafe {
            let dialog = (api.gtk_file_chooser_dialog_new)(c"".as_ptr(), null_mut(), action, c"_Cancel".as_ptr(), -6, c"_OK".as_ptr(), -3, std::ptr::null::<c_char>());
            if op == GUI_SELECT_FILES { (api.gtk_file_chooser_set_select_multiple)(dialog, 1); }
            let value = if (api.gtk_dialog_run)(dialog) != -3 { Property::Empty }
            else if op == GUI_SELECT_FILES {
                let start = (api.gtk_file_chooser_get_filenames)(dialog);
                let mut cursor = start;
                let mut values = Vec::new();
                while !cursor.is_null() {
                    values.push(read_text((*cursor).data.cast()));
                    (api.g_free)((*cursor).data);
                    cursor = (*cursor).next;
                }
                (api.g_slist_free)(start);
                Property::Items(values)
            } else {
                let filename = (api.gtk_file_chooser_get_filename)(dialog);
                let text = read_text(filename);
                (api.g_free)(filename.cast());
                Property::Text(text)
            };
            (api.gtk_widget_destroy)(dialog);
            value
        })
    }

    fn dialog_parent(&self) -> Widget {
        self.nodes.iter().flatten().find(|node| node.parent.is_none() && node.visible)
            .map_or(null_mut(), |node| node.widget)
    }

    pub(crate) fn select_color(&mut self) -> FaultResult<Property> {
        let api = &self.api;
        Ok(unsafe {
            let dialog = (api.gtk_color_chooser_dialog_new)(c"Select Color".as_ptr(), self.dialog_parent());
            (api.gtk_color_chooser_set_use_alpha)(dialog, 0);
            let value = if (api.gtk_dialog_run)(dialog) == -5 {
                let mut color = Rgba::default();
                (api.gtk_color_chooser_get_rgba)(dialog, &mut color);
                super::selected_color([color.red, color.green, color.blue].map(super::color_channel))
            } else { Property::Empty };
            (api.gtk_widget_destroy)(dialog);
            value
        })
    }

    pub(crate) fn select_font(&mut self) -> FaultResult<Property> {
        let api = &self.api;
        Ok(unsafe {
            let dialog = (api.gtk_font_chooser_dialog_new)(c"Select Font".as_ptr(), self.dialog_parent());
            let value = if (api.gtk_dialog_run)(dialog) == -5 {
                let font = (api.gtk_font_chooser_get_font_family)(dialog);
                if font.is_null() { Property::Empty } else { Property::Text(read_text((api.pango_font_family_get_name)(font))) }
            } else { Property::Empty };
            (api.gtk_widget_destroy)(dialog);
            value
        })
    }
}
