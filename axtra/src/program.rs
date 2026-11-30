#[path = "vm.rs"]
mod vm;

use std::sync::Arc;

pub(super) fn execute(
    functions: Vec<axc::ir::Function>,
    types: axc::ir::TypeTable,
    interactive: bool,
) -> i32 {
    let program = Arc::new(vm::Program::new(functions, types, interactive));
    axrt::interpreter::resize_globals(program.globals());
    program.execute(0, None);
    axrt::ax_finish()
}
