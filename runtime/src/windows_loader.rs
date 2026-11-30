use std::ffi::c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    pub(super) fn LoadLibraryExW(path: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    pub(super) fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
    pub(super) fn FreeLibrary(module: *mut c_void) -> i32;
}
