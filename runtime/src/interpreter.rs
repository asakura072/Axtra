//! Rust entry points for executing semantic IR inside the interpreter.

use super::*;
use std::ffi::OsString;
use std::sync::OnceLock;

pub use crate::standard::{ax_thread_result, spawn_interpreted};

#[cfg(windows)]
pub fn read_console_clipboard() -> std::io::Result<Option<String>> {
    crate::standard::read_console_clipboard()
}

pub(super) static ARGUMENTS: OnceLock<Vec<OsString>> = OnceLock::new();

pub fn set_arguments(args: Vec<OsString>) {
    assert!(ARGUMENTS.set(args).is_ok(), "arguments already initialized");
}

/// The interactive global frame survives each execution of the entry point.
pub fn resize_globals(size: usize) {
    let state = runtime();
    state.roots[0].resize(size, 0);
    state
        .regions
        .retain(|&(frame, slot), _| frame != 0 || slot < size);
    // A new program can reuse the addresses of the previous one's schema text.
    state.cli_schemas = None;
}

macro_rules! dispatch_entries {
    ($($op:ident => $entry:ident,)*) => {
        pub fn execute(op: u32, [a, b, c]: [u64; 3], text: &str) -> u64 {
            match op {
                $($op => $entry(a, b, c, text.as_ptr(), text.len() as u64),)*
                _ => {
                    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
                    if let Some(value) = system::execute(op, [a, b, c], text) {
                        return value;
                    }
                    fault(format!("unknown interpreter operation {op}"))
                }
            }
        }
    };
}

runtime_entries!(dispatch_entries);

pub fn fault(message: String) -> u64 {
    runtime().pending = Some(Fault::new("ValueError", message));
    0
}
