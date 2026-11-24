#![no_std]

use core::ffi::c_void;
use core::ptr::null_mut;

type Handle = *mut c_void;

const STD_OUTPUT: u32 = -11_i32 as u32;
const STD_ERROR: u32 = -12_i32 as u32;
const INVALID_HANDLE: Handle = -1_isize as Handle;
const ERROR_INVALID_HANDLE: u32 = 6;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetStdHandle(kind: u32) -> Handle;
    fn GetLastError() -> u32;
    fn GetConsoleMode(handle: Handle, mode: *mut u32) -> i32;
    fn WriteConsoleW(
        handle: Handle,
        buffer: *const u16,
        units: u32,
        written: *mut u32,
        reserved: *mut c_void,
    ) -> i32;
    fn WriteFile(
        handle: Handle,
        buffer: *const c_void,
        bytes: u32,
        written: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
}

/// # Safety
/// Nonempty buffers point to immutable compiler-emitted globals. The wide length
/// is in UTF-16 code units.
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
    let handle = unsafe { GetStdHandle(STD_OUTPUT) };
    if handle.is_null() {
        return 0;
    }
    let ok = if handle == INVALID_HANDLE {
        unsafe { GetLastError() == ERROR_INVALID_HANDLE }
    } else {
        let mut mode = 0;
        if unsafe { GetConsoleMode(handle, &mut mode) } != 0 {
            write_chunks(handle, utf16.cast(), units, true)
        } else {
            write_chunks(handle, utf8, bytes, false)
        }
    };
    if ok {
        return 0;
    }
    let error = unsafe { GetStdHandle(STD_ERROR) };
    if !error.is_null() && error != INVALID_HANDLE {
        let message = b"IoError: could not write to stdout\n";
        write_chunks(error, message.as_ptr(), message.len(), false);
    }
    1
}

fn write_chunks(handle: Handle, mut data: *const u8, mut remaining: usize, wide: bool) -> bool {
    while remaining != 0 {
        let mut written = 0;
        let mut count = remaining.min(4096) as u32;
        let success = if wide {
            let pointer = data.cast::<u16>();
            if (count as usize) < remaining {
                // A chunk boundary must not split a surrogate pair.
                let last = unsafe { pointer.wrapping_add(count.wrapping_sub(1) as usize).read() };
                if (0xD800..=0xDBFF).contains(&last) {
                    count = count.wrapping_sub(1);
                }
            }
            unsafe { WriteConsoleW(handle, pointer, count, &mut written, null_mut()) }
        } else {
            unsafe { WriteFile(handle, data.cast(), count, &mut written, null_mut()) }
        };
        if success == 0 {
            return unsafe { GetLastError() == ERROR_INVALID_HANDLE };
        }
        if written == 0 || written > count {
            return false;
        }
        remaining = remaining.wrapping_sub(written as usize);
        data = data.wrapping_add((written as usize) << usize::from(wide));
    }
    true
}
