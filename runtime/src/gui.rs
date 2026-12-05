#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::Backend;
#[cfg(target_os = "linux")]
mod gtk;
#[cfg(target_os = "linux")]
pub(super) use gtk::Backend;
#[cfg(target_os = "macos")]
mod appkit;
#[cfg(target_os = "macos")]
pub(super) use appkit::Backend;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod unsupported;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub(super) use unsupported::Backend;

use super::{abi::*, Fault, FaultResult, Fixed, Handle, Number, State, Value};
use num_traits::ToPrimitive;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Debug)]
pub(super) enum Property {
    Empty,
    Bool(bool),
    Text(String),
    Items(Vec<String>),
    Int(i32),
    Real(f64),
}

pub(super) fn error(message: impl Into<String>) -> Fault {
    Fault::new("ValueError", message)
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn selected_color(rgb: [u8; 3]) -> Property {
    let [red, green, blue] = rgb;
    Property::Text(format!("#{red:02X}{green:02X}{blue:02X}"))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn color_channel(value: f64) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

struct Listener {
    component: usize,
    event: i32,
    values: Rc<Vec<Handle>>,
}

struct GuiRuntime {
    backend: Backend,
    parents: Vec<Option<usize>>,
    listeners: HashMap<i32, Listener>,
    capture: Option<Rc<Vec<Handle>>>,
    next_listener: i32,
}

impl GuiRuntime {
    fn new() -> FaultResult<Self> {
        Ok(Self { backend: Backend::new()?, parents: vec![], listeners: HashMap::new(), capture: None, next_listener: -2 })
    }

    fn poll(&mut self) -> FaultResult<i32> {
        self.capture = None;
        loop {
            let event = self.backend.poll()?;
            if event >= -1 { return Ok(event); }
            if let Some(listener) = self.listeners.get(&event) {
                self.capture = Some(listener.values.clone());
                return Ok(listener.event);
            }
        }
    }

    fn remove_listeners(&mut self, component: usize) {
        self.listeners.retain(|_, listener| {
            let mut parent = Some(listener.component);
            while let Some(id) = parent {
                if id == component { return false; }
                parent = self.parents[id];
            }
            true
        });
    }
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
impl Property {
    fn number(&self) -> FaultResult<f64> {
        match self {
            Self::Int(value) => Ok(f64::from(*value)),
            Self::Real(value) if value.is_finite() => Ok(*value),
            _ => Err(error("expected a finite GUI coordinate")),
        }
    }

    fn int(&self) -> FaultResult<i32> {
        self.number()?.round().to_i32().ok_or_else(|| error("GUI coordinate is out of range"))
    }

    fn string(&self) -> FaultResult<&str> {
        if let Self::Text(value) = self { Ok(value) } else { Err(error("expected GUI text")) }
    }

    fn boolean(&self) -> FaultResult<bool> {
        if let Self::Bool(value) = self { Ok(*value) } else { Err(error("expected a GUI flag")) }
    }
}

impl State {
    fn gui_system(&mut self) -> FaultResult<&mut GuiRuntime> {
        if self.gui.is_none() {
            self.gui = Some(Box::new(GuiRuntime::new()?));
        }
        Ok(self.gui.as_mut().and_then(|backend| backend.downcast_mut()).expect("GUI backend type"))
    }

    fn gui_backend(&mut self) -> FaultResult<&mut Backend> { Ok(&mut self.gui_system()?.backend) }

    fn gui_handle(&self, id: Handle) -> FaultResult<usize> {
        match self.value(id) {
            Some(Value::Gui(handle)) => Ok(*handle),
            _ => Err(error("expected a GUI component")),
        }
    }

    fn gui_value(&self, id: Handle, property: &str) -> FaultResult<Property> {
        Ok(match self.value(id) {
            None => Property::Empty,
            Some(Value::Bool(value)) => Property::Bool(*value),
            Some(Value::Text(value)) => Property::Text(value.to_string()),
            Some(Value::Number(value)) if matches!(property, "selected" | "value") => Property::Int(
                value.integer()?.to_i32().ok_or_else(|| error("GUI index or value is out of range"))?
            ),
            Some(Value::Number(value)) => Property::Real(value.real()),
            Some(Value::Array { values, .. }) => Property::Items(
                values.iter().map(|&value| self.word(value).map(|text| text.into_owned())).collect::<FaultResult<_>>()?
            ),
            _ => return Err(error("invalid value for GUI property")),
        })
    }

    fn box_gui_value(&mut self, value: Property) -> Handle {
        match value {
            Property::Empty => 0,
            Property::Bool(value) => self.allocate(Value::Bool(value)),
            Property::Text(value) => self.std_box_text(value),
            Property::Items(value) => self.std_box_strings(value),
            Property::Int(value) => self.allocate(Value::Number(Number::Fixed(Fixed::new(value as i128 as u128, I32)))),
            Property::Real(value) => self.allocate(Value::Number(Number::Float(value, R64))),
        }
    }

    pub(super) fn gui_operation<const OP: u32>(&mut self, a: Handle, b: Handle, c: Handle, text: &str) -> FaultResult<Handle> {
        let value = match OP {
            GUI_CREATE => {
                let parent = if a == 0 { None } else { Some(self.gui_handle(a)?) };
                if parent.is_some() && matches!(text, "window" | "dialog") { return Err(error("a window cannot be a child component")); }
                let gui = self.gui_system()?;
                let component = gui.backend.create(text, parent)?;
                debug_assert_eq!(component, gui.parents.len());
                gui.parents.push(parent);
                return Ok(self.allocate(Value::Gui(component)));
            }
            GUI_GET => {
                let id = self.gui_handle(a)?;
                self.gui_backend()?.get(id, text)?
            }
            GUI_SET => {
                let id = self.gui_handle(a)?;
                let value = self.gui_value(b, text)?;
                self.gui_backend()?.set(id, text, value)?;
                Property::Empty
            }
            GUI_LISTEN => {
                let id = self.gui_handle(a)?;
                if c == 0 {
                    self.gui_backend()?.listen(id, text, b as i32)?;
                } else {
                    let captures = self.array(c)?.0.clone();
                    let gui = self.gui_system()?;
                    let event = gui.next_listener;
                    gui.next_listener = event.checked_sub(1).ok_or_else(|| error("too many GUI event listeners"))?;
                    gui.backend.listen(id, text, event)?;
                    gui.listeners.insert(event, Listener { component: id, event: b as i32, values: captures });
                }
                Property::Empty
            }
            GUI_POLL => Property::Int(self.gui_system()?.poll()?),
            GUI_EVENT_ARG => self.gui_backend()?.event_arg(a as usize),
            GUI_CAPTURE => {
                return Ok(self.gui_system()?.capture.as_ref().and_then(|values| values.get(a as usize)).copied().unwrap_or(0));
            }
            GUI_INDEX_SET => {
                let index = self.number(b)?.integer()?.to_usize().ok_or_else(|| error("a component index is out of range"))?;
                let length = index.checked_add(1).ok_or_else(|| error("a component index is out of range"))?;
                let entry = a.checked_sub(1).and_then(|index| self.values.get_mut(index as usize)).and_then(Option::as_mut);
                let Some(Value::Array { values, bound: None, .. }) = entry else { return Err(error("expected a component array")); };
                let values = Rc::make_mut(values);
                if length > values.len() {
                    values.try_reserve(length - values.len()).map_err(|_| error("component array is too large"))?;
                    values.resize(length, 0);
                }
                if values[index] != 0 { return Err(error("a component already occupies this index")); }
                values[index] = c;
                Property::Empty
            }
            GUI_DESTROY | GUI_CLOSE => {
                let id = self.gui_handle(a)?;
                let gui = self.gui_system()?;
                gui.backend.close(id, OP == GUI_CLOSE)?;
                if OP == GUI_DESTROY { gui.remove_listeners(id); }
                Property::Empty
            }
            GUI_MESSAGE_BOX | GUI_CONFIRM_BOX => {
                let title = if a == 0 { String::new() } else { self.word(a)?.into_owned() };
                let message = if b == 0 { title.clone() } else { self.word(b)?.into_owned() };
                let accepted = self.gui_backend()?.message_box(&title, &message, OP == GUI_CONFIRM_BOX)?;
                if OP == GUI_CONFIRM_BOX { Property::Bool(accepted) } else { Property::Empty }
            }
            GUI_SELECT_FILE | GUI_SELECT_FILES | GUI_SELECT_DIR | GUI_SAVE_FILE => self.gui_backend()?.files(OP)?,
            GUI_SELECT_COLOR => self.gui_backend()?.select_color()?,
            GUI_SELECT_FONT => self.gui_backend()?.select_font()?,
            _ => unreachable!("unknown GUI operation"),
        };
        Ok(self.box_gui_value(value))
    }
}
