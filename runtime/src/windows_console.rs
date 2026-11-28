use core::ffi::c_void;
use core::ptr::null_mut;

type Handle = *mut c_void;

pub const STD_OUTPUT: u32 = -11_i32 as u32;
pub const STD_ERROR: u32 = -12_i32 as u32;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_WRITE_FAULT: u32 = 29;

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

pub struct ConsoleStream {
    handle: usize,
    pub terminal: bool,
}

impl ConsoleStream {
    pub const EMPTY: Self = Self {
        handle: 0,
        terminal: false,
    };

    pub fn new(kind: u32) -> Self {
        let handle = unsafe { GetStdHandle(kind) };
        if handle.is_null() {
            return Self::EMPTY;
        }
        let mut mode = 0;
        Self {
            handle: handle as usize,
            terminal: unsafe { GetConsoleMode(handle, &mut mode) != 0 },
        }
    }

    pub fn write_bytes(&self, bytes: &[u8]) -> Result<usize, u32> {
        if bytes.is_empty() || self.handle == 0 {
            return Ok(bytes.len());
        }
        let mut written = 0;
        let count = bytes.len().min(u32::MAX as usize) as u32;
        let result = unsafe {
            WriteFile(
                self.handle as Handle,
                bytes.as_ptr().cast(),
                count,
                &mut written,
                null_mut(),
            )
        };
        if result != 0 {
            Ok(written as usize)
        } else {
            match unsafe { GetLastError() } {
                ERROR_INVALID_HANDLE => Ok(bytes.len()),
                error => Err(error),
            }
        }
    }

    pub fn write_wide(&self, mut units: &[u16]) -> Result<(), u32> {
        while !units.is_empty() {
            let mut count = units.len().min(4096);
            if count < units.len()
                && (0xD800..=0xDBFF).contains(unsafe { units.get_unchecked(count - 1) })
            {
                count -= 1;
            }
            let mut written = 0;
            let result = unsafe {
                WriteConsoleW(
                    self.handle as Handle,
                    units.as_ptr(),
                    count as u32,
                    &mut written,
                    null_mut(),
                )
            };
            if result == 0 {
                return match unsafe { GetLastError() } {
                    ERROR_INVALID_HANDLE => Ok(()),
                    error => Err(error),
                };
            }
            let written = written as usize;
            if written == 0 || written > count {
                return Err(ERROR_WRITE_FAULT);
            }
            units = unsafe { units.get_unchecked(written..) };
        }
        Ok(())
    }
}
