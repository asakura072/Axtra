#![no_std]

mod windows_console;

use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::slice;
use windows_console::{ConsoleStream, STD_ERROR, STD_OUTPUT};

const CAPACITY: usize = 8192;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn RtlCopyMemory(destination: *mut c_void, source: *const c_void, size: usize);
}

struct Output {
    stream: ConsoleStream,
    initialized: bool,
    len: usize,
    buffer: [u8; CAPACITY],
}

impl Output {
    fn write(&self, mut bytes: &[u8]) -> bool {
        while !bytes.is_empty() {
            let Ok(n) = self.stream.write_bytes(bytes) else {
                return false;
            };
            if n == 0 || n > bytes.len() {
                return false;
            }
            // The progress check above bounds the new slice.
            bytes = unsafe { bytes.get_unchecked(n..) };
        }
        true
    }

    fn flush(&mut self) -> bool {
        let n = core::mem::take(&mut self.len);
        self.write(unsafe { self.buffer.get_unchecked(..n) })
    }

    fn buffer(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() > CAPACITY - self.len && !self.flush() {
            return false;
        }
        if bytes.len() >= CAPACITY {
            return self.write(bytes);
        }
        // The buffer is private, and the capacity check makes the copy fit.
        unsafe {
            RtlCopyMemory(
                self.buffer.as_mut_ptr().add(self.len).cast(),
                bytes.as_ptr().cast(),
                bytes.len(),
            );
        }
        self.len += bytes.len();
        true
    }
}

struct LocalOutput(UnsafeCell<Output>);

// The lightweight output backend can run only on its one entry thread.
unsafe impl Sync for LocalOutput {}

static OUTPUT: LocalOutput = LocalOutput(UnsafeCell::new(Output {
    stream: ConsoleStream::EMPTY,
    initialized: false,
    len: 0,
    buffer: [0; CAPACITY],
}));

fn status(ok: bool) -> u32 {
    if ok {
        return 0;
    }
    let error = ConsoleStream::new(STD_ERROR);
    let _ = error.write_bytes(b"IoError: could not write to stdout\n");
    1
}

/// # Safety
/// Nonempty buffers point to immutable compiler-emitted globals. The wide length
/// is in UTF-16 code units. Calls come from a single thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ax_windows_stdout(
    utf8: *const u8,
    bytes: usize,
    utf16: *const u16,
    units: usize,
) -> u32 {
    if bytes == 0 {
        return 0;
    }
    let output = unsafe { &mut *OUTPUT.0.get() };
    if !output.initialized {
        output.stream = ConsoleStream::new(STD_OUTPUT);
        output.initialized = true;
    }
    if output.stream.terminal {
        status(
            output
                .stream
                .write_wide(unsafe { slice::from_raw_parts(utf16, units) })
                .is_ok(),
        )
    } else {
        status(output.buffer(unsafe { slice::from_raw_parts(utf8, bytes) }))
    }
}

/// # Safety
/// Called from the same single entry thread as ax_windows_stdout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ax_windows_stdout_finish() -> u32 {
    let output = unsafe { &mut *OUTPUT.0.get() };
    status(output.flush())
}
