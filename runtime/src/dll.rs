use super::{Fault, FaultResult, Handle, Number, Value, abi::*, read_text, runtime};
use crate::standard::mutex;
use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

#[cfg(windows)]
mod os {
    use super::*;
    use crate::windows_loader::{FreeLibrary, GetProcAddress, LoadLibraryExW};
    use std::os::windows::ffi::OsStrExt;

    pub fn filename(name: &str) -> String {
        format!("{name}.dll")
    }
    pub fn open(path: &Path) -> *mut c_void {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS
        unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), 0x1100) }
    }
    pub fn get(module: *mut c_void, name: &CString) -> *mut c_void {
        unsafe { GetProcAddress(module, name.as_ptr().cast()) }
    }
    pub fn close(module: *mut c_void) {
        unsafe { FreeLibrary(module) };
    }
    pub fn error() -> String {
        std::io::Error::last_os_error().to_string()
    }
}

#[cfg(unix)]
mod os {
    use super::*;
    use std::ffi::CStr;
    use std::os::unix::ffi::OsStrExt;

    pub fn filename(name: &str) -> String {
        let extension = if cfg!(target_os = "macos") {
            "dylib"
        } else {
            "so"
        };
        format!("lib{name}.{extension}")
    }
    pub fn open(path: &Path) -> *mut c_void {
        let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
            return std::ptr::null_mut();
        };
        unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) }
    }
    pub fn get(module: *mut c_void, name: &CString) -> *mut c_void {
        unsafe { libc::dlsym(module, name.as_ptr()) }
    }
    pub fn close(module: *mut c_void) {
        unsafe { libc::dlclose(module) };
    }
    pub fn error() -> String {
        let info = unsafe { libc::dlerror() };
        if info.is_null() {
            "no address returned".into()
        } else {
            unsafe { CStr::from_ptr(info) }
                .to_string_lossy()
                .into_owned()
        }
    }
}

static LIBRARIES: LazyLock<Mutex<HashMap<String, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn load(library: &str) -> FaultResult<*mut c_void> {
    if let Some(&handle) = mutex(&LIBRARIES).get(library) {
        return Ok(handle as *mut c_void);
    }
    let executable = std::env::current_exe().map_err(|error| {
        Fault::new(
            "LibraryError",
            format!("could not locate the executable: {error}"),
        )
    })?;
    let path = executable.with_file_name(os::filename(library));
    // The path is absolute and the cache lock is released before initialization.
    let handle = os::open(&path);
    if handle.is_null() {
        let error = os::error();
        return Err(Fault::new(
            "LibraryError",
            format!("could not load {}: {error}", path.display()),
        ));
    }
    let retained = {
        let mut libraries = mutex(&LIBRARIES);
        match libraries.entry(library.to_owned()) {
            std::collections::hash_map::Entry::Occupied(entry) => Some(*entry.get()),
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(handle as usize);
                None
            }
        }
    };
    if let Some(existing) = retained {
        // Balance the extra OS reference from a concurrent first call.
        os::close(handle);
        return Ok(existing as *mut c_void);
    }
    Ok(handle)
}

fn symbol(library: &str, export: &str) -> FaultResult<*mut c_void> {
    let module = load(library)?;
    let name =
        CString::new(export).map_err(|_| Fault::new("LibraryError", "invalid DLL export name"))?;
    let address = os::get(module, &name);
    if address.is_null() {
        let error = os::error();
        Err(Fault::new(
            "LibraryError",
            format!("{library} does not export {export}: {error}"),
        ))
    } else {
        Ok(address)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_load_dll(
    library: *const u8,
    library_len: u64,
    export: *const u8,
    export_len: u64,
) -> *mut c_void {
    match symbol(
        read_text(library, library_len),
        read_text(export, export_len),
    ) {
        Ok(address) => address,
        Err(error) => {
            runtime().pending = Some(error);
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ax_dll_argument(handle: Handle, ty: u32) -> u64 {
    let state = runtime();
    if state.pending.is_some() {
        return 0;
    }
    match state.value(handle) {
        Some(Value::Bool(value)) if ty == BOOL => u64::from(*value),
        Some(Value::Number(Number::Float(value, kind))) if *kind == ty => value.to_bits(),
        Some(Value::Number(Number::Fixed(value))) if value.ty == ty => value.bits as u64,
        _ => {
            state.pending = Some(Fault::new(
                "LibraryError",
                "DLL argument needs a non-null C ABI scalar of the declared type",
            ));
            0
        }
    }
}
