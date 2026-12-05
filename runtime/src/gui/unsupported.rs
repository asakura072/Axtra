use super::{error, FaultResult, Property};

pub(crate) struct Backend;

impl Backend {
    pub(in crate::gui) fn new() -> FaultResult<Self> {
        Err(error("this Axtra runtime has no native GUI backend for this platform"))
    }

    pub(in crate::gui) fn create(&mut self, _: &str, _: Option<usize>) -> FaultResult<usize> { unreachable!() }
    pub(in crate::gui) fn get(&mut self, _: usize, _: &str) -> FaultResult<Property> { unreachable!() }
    pub(in crate::gui) fn set(&mut self, _: usize, _: &str, _: Property) -> FaultResult<()> { unreachable!() }
    pub(in crate::gui) fn listen(&mut self, _: usize, _: &str, _: i32) -> FaultResult<()> { unreachable!() }
    pub(in crate::gui) fn poll(&mut self) -> FaultResult<i32> { unreachable!() }
    pub(in crate::gui) fn event_arg(&self, _: usize) -> Property { unreachable!() }
    pub(in crate::gui) fn close(&mut self, _: usize, _: bool) -> FaultResult<()> { unreachable!() }
    pub(in crate::gui) fn message_box(&mut self, _: &str, _: &str, _: bool) -> FaultResult<bool> { unreachable!() }
    pub(in crate::gui) fn files(&mut self, _: u32) -> FaultResult<Property> { unreachable!() }
    pub(in crate::gui) fn select_color(&mut self) -> FaultResult<Property> { unreachable!() }
    pub(in crate::gui) fn select_font(&mut self) -> FaultResult<Property> { unreachable!() }
}
