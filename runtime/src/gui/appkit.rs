use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use objc2::rc::{autoreleasepool, Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{class, define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSArray, NSDate, NSPoint, NSRect, NSSize, NSString, NSURL};

use super::{error, FaultResult, Property};
use crate::abi::*;

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

type Queue = Rc<RefCell<VecDeque<(i32, Vec<Property>)>>>;

struct Action {
    queue: Queue,
    id: i32,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Action]
    struct EventTarget;

    impl EventTarget {
        #[unsafe(method(axtraAction:))]
        fn action(&self, _sender: &AnyObject) {
            self.ivars().queue.borrow_mut().push_back((self.ivars().id, vec![]));
        }

        #[unsafe(method(windowShouldClose:))]
        fn closing(&self, window: &AnyObject) -> bool {
            unsafe { let _: () = msg_send![window, orderOut: None::<&AnyObject>]; }
            self.ivars().queue.borrow_mut().push_back((self.ivars().id, vec![]));
            false
        }
    }
);

impl EventTarget {
    fn new(main: MainThreadMarker, queue: Queue, id: i32) -> Retained<Self> {
        let object = Self::alloc(main).set_ivars(Action { queue, id });
        unsafe { msg_send![super(object), init] }
    }
}

struct Node {
    widget: Retained<AnyObject>,
    view: Retained<AnyObject>,
    action: Option<Retained<EventTarget>>,
    delegate: Option<Retained<EventTarget>>,
    parent: Option<usize>,
    kind: String,
    visible: bool,
    resize_id: i32,
    x: f64, y: f64, width: f64, height: f64,
    items: Vec<String>,
}

pub(crate) struct Backend {
    app: Retained<AnyObject>,
    main: MainThreadMarker,
    nodes: Vec<Option<Node>>,
    queue: Queue,
    current: Vec<Property>,
    started: bool,
}

fn frame(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn bounds(view: &AnyObject) -> NSRect { unsafe { msg_send![view, bounds] } }

impl Backend {
    pub(crate) fn new() -> FaultResult<Self> {
        let main = MainThreadMarker::new().ok_or_else(|| error("AppKit must be used from the main thread"))?;
        let app = unsafe {
            let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
            let _: bool = msg_send![&*app, setActivationPolicy: 0isize];
            let _: () = msg_send![&*app, finishLaunching];
            app
        };
        Ok(Self { app, main, nodes: vec![], queue: Default::default(), current: vec![], started: false })
    }

    fn node(&self, id: usize) -> FaultResult<&Node> {
        self.nodes.get(id).and_then(Option::as_ref).ok_or_else(|| error("the GUI component was destroyed"))
    }

    pub(crate) fn create(&mut self, kind: &str, parent: Option<usize>) -> FaultResult<usize> {
        let id = self.nodes.len();
        let (widget, view, x, y, width, height) = if let Some(parent) = parent {
            let parent_view = &*self.node(parent)?.view;
            let y = self.nodes.iter().flatten().filter(|node| node.parent == Some(parent))
                .map(|node| node.y + node.height + 6.0).reduce(f64::max).unwrap_or(8.0);
            let (width, height) = if kind == "panel" { (240.0, 140.0) } else { (130.0, 30.0) };
            let rect = frame(8.0, bounds(parent_view).size.height - y - height, width, height);
            let view: Retained<AnyObject> = unsafe {
                match kind {
                    "label" => msg_send![class!(NSTextField), labelWithString: &*NSString::from_str("")],
                    "textbox" => msg_send![class!(NSTextField), textFieldWithString: &*NSString::from_str("")],
                    "button" | "checkbox" | "radio" => {
                        let button: Retained<AnyObject> = msg_send![class!(NSButton), new];
                        let button_type = match kind { "checkbox" => 3usize, "radio" => 4usize, _ => 0usize };
                        let _: () = msg_send![&*button, setButtonType: button_type];
                        button
                    }
                    "panel" | "group" => msg_send![class!(NSView), new],
                    "combobox" => {
                        let raw: Allocated<AnyObject> = msg_send![class!(NSPopUpButton), alloc];
                        msg_send![raw, initWithFrame: rect, pullsDown: false]
                    }
                    "slider" => {
                        let slider: Retained<AnyObject> = msg_send![class!(NSSlider), new];
                        let _: () = msg_send![&*slider, setMaxValue: 100f64];
                        slider
                    }
                    "progressbar" => msg_send![class!(NSProgressIndicator), new],
                    _ => return Err(error(format!("the AppKit backend has no {kind} control"))),
                }
            };
            unsafe {
                let _: () = msg_send![&*view, setFrame: rect];
                let _: () = msg_send![parent_view, addSubview: &*view];
            }
            (view.clone(), view, 8.0, y, width, height)
        } else {
            let window: Retained<AnyObject> = unsafe {
                let raw: Allocated<AnyObject> = msg_send![class!(NSWindow), alloc];
                msg_send![raw, initWithContentRect: frame(0., 0., 640., 480.), styleMask: 15usize, backing: 2usize, defer: false]
            };
            unsafe {
                let _: () = msg_send![&*window, setReleasedWhenClosed: false];
                let _: () = msg_send![&*window, setTitle: &*NSString::from_str("Axtra")];
                let _: () = msg_send![&*window, center];
            }
            let view = unsafe { msg_send![&*window, contentView] };
            (window, view, 0.0, 0.0, 640.0, 480.0)
        };
        self.nodes.push(Some(Node { widget, view, action: None, delegate: None, parent, kind: kind.into(), visible: true, resize_id: 0, x, y, width, height, items: vec![] }));
        Ok(id)
    }

    pub(crate) fn get(&mut self, id: usize, name: &str) -> FaultResult<Property> {
        let node = self.node(id)?;
        let widget = &*node.widget;
        Ok(unsafe { match (name, node.kind.as_str()) {
            ("title" | "text", "window" | "dialog" | "button" | "checkbox" | "radio") => {
                let title: Retained<NSString> = msg_send![widget, title];
                Property::Text(title.to_string())
            }
            ("text", "label" | "textbox") => {
                let text: Retained<NSString> = msg_send![widget, stringValue];
                Property::Text(text.to_string())
            }
            ("x", _) => Property::Real(node.x),
            ("y", _) => Property::Real(node.y),
            ("width", _) => Property::Real(bounds(&node.view).size.width),
            ("height", _) => Property::Real(bounds(&node.view).size.height),
            ("visible", "window" | "dialog") => Property::Bool(if self.started { msg_send![widget, isVisible] } else { node.visible }),
            ("visible", _) => Property::Bool(node.visible),
            ("enabled", "button" | "checkbox" | "radio" | "label" | "textbox" | "combobox" | "slider") => Property::Bool(msg_send![widget, isEnabled]),
            ("readonly", "textbox") => { let editable: bool = msg_send![widget, isEditable]; Property::Bool(!editable) }
            ("checked", "checkbox" | "radio") => { let state: isize = msg_send![widget, state]; Property::Bool(state != 0) }
            ("items", "combobox") => Property::Items(node.items.clone()),
            ("selected", "combobox") => { let index: isize = msg_send![widget, indexOfSelectedItem]; Property::Int(index as i32) }
            ("value", "slider" | "progressbar") => { let value: f64 = msg_send![widget, doubleValue]; Property::Int(value.round() as i32) }
            ("opacity", _) => Property::Real(msg_send![widget, alphaValue]),
            _ => return Err(error(format!("property {name} is unavailable on this AppKit component"))),
        } })
    }

    pub(crate) fn set(&mut self, id: usize, name: &str, value: Property) -> FaultResult<()> {
        let parent_height = self.node(id)?.parent.map(|id| self.node(id).map(|node| bounds(&node.view).size.height)).transpose()?;
        let node = self.nodes[id].as_mut().unwrap();
        let widget = &*node.widget;
        unsafe { match (name, node.kind.as_str()) {
            ("title" | "text", "window" | "dialog" | "button" | "checkbox" | "radio") => { let _: () = msg_send![widget, setTitle: &*NSString::from_str(value.string()?)]; }
            ("text", "label" | "textbox") => { let _: () = msg_send![widget, setStringValue: &*NSString::from_str(value.string()?)]; }
            ("x" | "y" | "width" | "height", _) if !matches!(value, Property::Empty) => {
                let n = value.number()?;
                match name { "x" => node.x = n, "y" => node.y = n, "width" => node.width = n.max(1.0), _ => node.height = n.max(1.0) }
                if let Some(parent) = parent_height {
                    let _: () = msg_send![widget, setFrame: frame(node.x, parent - node.y - node.height, node.width, node.height)];
                } else if matches!(name, "width" | "height") {
                    let _: () = msg_send![widget, setContentSize: NSSize::new(node.width, node.height)];
                } else {
                    let _: () = msg_send![widget, setFrameTopLeftPoint: NSPoint::new(node.x, node.y)];
                }
            }
            ("width" | "height", _) => {
                if parent_height.is_some() && matches!(node.kind.as_str(), "label" | "textbox" | "button") {
                    let _: () = msg_send![widget, sizeToFit];
                }
            }
            ("visible", "window" | "dialog") => {
                node.visible = value.boolean()?;
                if self.started {
                    if node.visible { let _: () = msg_send![widget, makeKeyAndOrderFront: None::<&AnyObject>]; }
                    else { let _: () = msg_send![widget, orderOut: None::<&AnyObject>]; }
                }
            }
            ("visible", _) => { node.visible = value.boolean()?; let _: () = msg_send![widget, setHidden: !node.visible]; }
            ("enabled", "button" | "checkbox" | "radio" | "label" | "textbox" | "combobox" | "slider") => { let _: () = msg_send![widget, setEnabled: value.boolean()?]; }
            ("readonly", "textbox") => { let _: () = msg_send![widget, setEditable: !value.boolean()?]; }
            ("checked", "checkbox" | "radio") => { let _: () = msg_send![widget, setState: isize::from(value.boolean()?)]; }
            ("items", "combobox") => {
                let Property::Items(items) = value else { return Err(error("items requires str[]")); };
                if node.items != items {
                    let _: () = msg_send![widget, removeAllItems];
                    for item in &items { let _: () = msg_send![widget, addItemWithTitle: &*NSString::from_str(item)]; }
                    node.items = items;
                }
            }
            ("selected", "combobox") => { let _: () = msg_send![widget, selectItemAtIndex: value.int()? as isize]; }
            ("value", "slider" | "progressbar") => { let _: () = msg_send![widget, setDoubleValue: value.number()?]; }
            ("opacity", _) => { let _: () = msg_send![widget, setAlphaValue: value.number()?.clamp(0.0, 1.0)]; }
            _ => return Err(error(format!("property {name} is unavailable on this AppKit component"))),
        } }
        Ok(())
    }

    pub(crate) fn listen(&mut self, id: usize, name: &str, event: i32) -> FaultResult<()> {
        self.node(id)?;
        let node = self.nodes[id].as_mut().unwrap();
        match (name, node.kind.as_str()) {
            ("close", "window" | "dialog") => {
                let target = EventTarget::new(self.main, self.queue.clone(), event);
                unsafe { let _: () = msg_send![&*node.widget, setDelegate: &*target]; }
                node.delegate = Some(target);
            }
            ("resize", "window" | "dialog") => node.resize_id = event,
            ("click", "button" | "checkbox" | "radio") | ("change", "checkbox" | "radio" | "combobox" | "slider" | "textbox") => {
                if node.action.is_some() { return Err(error("this AppKit control already has an action handler")); }
                let target = EventTarget::new(self.main, self.queue.clone(), event);
                unsafe {
                    let _: () = msg_send![&*node.widget, setTarget: &*target];
                    let _: () = msg_send![&*node.widget, setAction: sel!(axtraAction:)];
                }
                node.action = Some(target);
            }
            _ => return Err(error(format!("event {name} is unavailable on this AppKit component"))),
        }
        Ok(())
    }

    pub(crate) fn poll(&mut self) -> FaultResult<i32> {
        if !self.started {
            for node in self.nodes.iter_mut().flatten().filter(|node| node.parent.is_none()) {
                if node.delegate.is_none() {
                    let delegate = EventTarget::new(self.main, self.queue.clone(), 0);
                    unsafe { let _: () = msg_send![&*node.widget, setDelegate: &*delegate]; }
                    node.delegate = Some(delegate);
                }
                if node.visible { unsafe { let _: () = msg_send![&*node.widget, makeKeyAndOrderFront: None::<&AnyObject>]; } }
            }
            unsafe { let _: () = msg_send![&*self.app, activateIgnoringOtherApps: true]; }
            self.started = true;
        }
        let mode = NSString::from_str("kCFRunLoopDefaultMode");
        loop {
            if let Some((event, args)) = self.queue.borrow_mut().pop_front() { self.current = args; return Ok(event); }
            if !self.nodes.iter().flatten().any(|node| node.parent.is_none() && unsafe { msg_send![&*node.widget, isVisible] }) {
                return Ok(-1);
            }
            autoreleasepool(|_| unsafe {
                let until = NSDate::distantFuture();
                let event: Option<Retained<AnyObject>> = msg_send![&*self.app, nextEventMatchingMask: usize::MAX, untilDate: &*until, inMode: &*mode, dequeue: true];
                if let Some(event) = event {
                    let _: () = msg_send![&*self.app, sendEvent: &*event];
                }
                let _: () = msg_send![&*self.app, updateWindows];
            });
            for node in self.nodes.iter_mut().flatten().filter(|node| node.parent.is_none()) {
                let size = bounds(&node.view).size;
                if size.width != node.width || size.height != node.height {
                    node.width = size.width;
                    node.height = size.height;
                    self.queue.borrow_mut().push_back((node.resize_id, vec![Property::Int(size.width as i32), Property::Int(size.height as i32)]));
                }
            }
        }
    }

    pub(crate) fn event_arg(&self, index: usize) -> Property { self.current.get(index).cloned().unwrap_or(Property::Empty) }

    pub(crate) fn close(&mut self, id: usize, window_only: bool) -> FaultResult<()> {
        let node = self.node(id)?;
        if window_only {
            if node.parent.is_some() { return Err(error("close_window expects a window")); }
            return self.set(id, "visible", Property::Bool(false));
        }
        unsafe {
            if node.parent.is_none() { let _: () = msg_send![&*node.widget, close]; }
            else { let _: () = msg_send![&*node.view, removeFromSuperview]; }
        }
        let mut removed = vec![id];
        for (other, node) in self.nodes.iter_mut().enumerate().skip(id) {
            if other == id || node.as_ref().and_then(|node| node.parent).is_some_and(|parent| removed.contains(&parent)) {
                *node = None;
                if other != id { removed.push(other); }
            }
        }
        Ok(())
    }

    pub(crate) fn message_box(&mut self, title: &str, text: &str, confirm: bool) -> FaultResult<bool> {
        Ok(unsafe {
            let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
            let _: () = msg_send![&*alert, setMessageText: &*NSString::from_str(title)];
            let _: () = msg_send![&*alert, setInformativeText: &*NSString::from_str(text)];
            let _: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*NSString::from_str("OK")];
            if confirm { let _: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*NSString::from_str("Cancel")]; }
            let response: isize = msg_send![&*alert, runModal];
            response == 1000
        })
    }

    pub(crate) fn files(&mut self, op: u32) -> FaultResult<Property> {
        Ok(unsafe {
            let panel: Retained<AnyObject> = if op == GUI_SAVE_FILE { msg_send![class!(NSSavePanel), savePanel] }
            else {
                let panel: Retained<AnyObject> = msg_send![class!(NSOpenPanel), openPanel];
                let _: () = msg_send![&*panel, setCanChooseDirectories: op == GUI_SELECT_DIR];
                let _: () = msg_send![&*panel, setCanChooseFiles: op != GUI_SELECT_DIR];
                let _: () = msg_send![&*panel, setAllowsMultipleSelection: op == GUI_SELECT_FILES];
                panel
            };
            let result: isize = msg_send![&*panel, runModal];
            if result != 1 { Property::Empty }
            else if op == GUI_SELECT_FILES {
                let urls: Retained<NSArray<NSURL>> = msg_send![&*panel, URLs];
                Property::Items((0..urls.count()).filter_map(|index| urls.objectAtIndex(index).path()).map(|path| path.to_string()).collect())
            } else {
                let url: Option<Retained<NSURL>> = msg_send![&*panel, URL];
                url.and_then(|url| url.path()).map_or(Property::Empty, |path| Property::Text(path.to_string()))
            }
        })
    }

    pub(crate) fn select_color(&mut self) -> FaultResult<Property> {
        Ok(unsafe {
            let frame = NSRect::new(NSPoint::ZERO, NSSize::new(220.0, 30.0));
            let raw: Allocated<AnyObject> = msg_send![class!(NSColorWell), alloc];
            let well: Retained<AnyObject> = msg_send![raw, initWithFrame: frame];
            let panel: Retained<AnyObject> = msg_send![class!(NSColorPanel), sharedColorPanel];
            let previous: bool = msg_send![&*panel, worksWhenModal];
            let _: () = msg_send![&*panel, setWorksWhenModal: true];
            let accepted = accessory_dialog("Select Color", &well);
            let _: () = msg_send![&*panel, setWorksWhenModal: previous];
            let _: () = msg_send![&*well, deactivate];
            let _: () = msg_send![&*panel, orderOut: None::<&AnyObject>];
            if !accepted { return Ok(Property::Empty); }
            let color: Retained<AnyObject> = msg_send![&*well, color];
            let srgb: Retained<AnyObject> = msg_send![class!(NSColorSpace), sRGBColorSpace];
            let converted: Option<Retained<AnyObject>> = msg_send![&*color, colorUsingColorSpace: &*srgb];
            converted.map_or(Property::Empty, |color| {
                let red: f64 = msg_send![&*color, redComponent];
                let green: f64 = msg_send![&*color, greenComponent];
                let blue: f64 = msg_send![&*color, blueComponent];
                super::selected_color([red, green, blue].map(super::color_channel))
            })
        })
    }

    pub(crate) fn select_font(&mut self) -> FaultResult<Property> {
        Ok(unsafe {
            let manager: Retained<AnyObject> = msg_send![class!(NSFontManager), sharedFontManager];
            let families: Retained<NSArray<NSString>> = msg_send![&*manager, availableFontFamilies];
            let frame = NSRect::new(NSPoint::ZERO, NSSize::new(260.0, 30.0));
            let raw: Allocated<AnyObject> = msg_send![class!(NSPopUpButton), alloc];
            let chooser: Retained<AnyObject> = msg_send![raw, initWithFrame: frame, pullsDown: false];
            let _: () = msg_send![&*chooser, addItemsWithTitles: &*families];
            if !accessory_dialog("Select Font", &chooser) { return Ok(Property::Empty); }
            let family: Option<Retained<NSString>> = msg_send![&*chooser, titleOfSelectedItem];
            family.map_or(Property::Empty, |family| Property::Text(family.to_string()))
        })
    }
}

fn accessory_dialog(title: &str, view: &AnyObject) -> bool {
    unsafe {
        let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
        let _: () = msg_send![&*alert, setMessageText: &*NSString::from_str(title)];
        let _: () = msg_send![&*alert, setAccessoryView: view];
        let _: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*NSString::from_str("OK")];
        let _: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*NSString::from_str("Cancel")];
        let response: isize = msg_send![&*alert, runModal];
        response == 1000
    }
}
