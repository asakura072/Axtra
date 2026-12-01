use super::*;
#[path = "../../src/system_apis.rs"]
mod system_apis;
use system_apis::system_apis;
use std::ffi::c_void;

#[allow(dead_code)]
mod types {
    use super::c_void;

    pub type Void = ();
    pub type Int = i32;
    pub type Dword = u32;
    pub type Bool32 = i32;
    pub type Handle = super::Opaque;
    pub type Hwnd = super::Opaque;
    pub type Lpdword = *mut Dword;
    pub type LargeInteger = i64;
    pub type LargeIntegerPtr = *mut LargeInteger;
    pub type Ulonglong = u64;
    pub type Lpvoid = *mut c_void;
    pub type Lpcvoid = *const c_void;
    pub type Lpoverlapped = *mut c_void;
    pub type Lpcwstr = *const u16;
    pub type WinUint = u32;
    pub type Pid = i32;
    pub type Uid = u32;
    pub type Gid = u32;
    pub type Size = usize;
    pub type Ssize = isize;
    pub type VoidPtr = *mut c_void;
    pub type ConstVoidPtr = *const c_void;
    pub type Uint64 = u64;
}

#[repr(transparent)]
struct Opaque(*mut c_void);

trait NativeValue {
    fn read(state: &State, value: Handle) -> FaultResult<Self>
    where
        Self: Sized;
    fn store(self, state: &mut State) -> Handle;
}

macro_rules! integers {
    ($($rust:ty => $code:expr),* $(,)?) => {
        $(impl NativeValue for $rust {
            fn read(state: &State, value: Handle) -> FaultResult<Self> {
                Ok(state.fixed(value)?.bits as Self)
            }

            fn store(self, state: &mut State) -> Handle {
                state.allocate(Value::Number(Number::Fixed(Fixed::new(self as u128, $code))))
            }
        })*
    };
}

const UNSIGNED_POINTER: u32 = if usize::BITS == 64 { U64 } else { U32 };
const SIGNED_POINTER: u32 = if usize::BITS == 64 { I64 } else { I32 };
integers!(i32 => I32, u32 => U32, u64 => U64, usize => UNSIGNED_POINTER, isize => SIGNED_POINTER);

impl NativeValue for () {
    fn read(_: &State, _: Handle) -> FaultResult<Self> {
        Ok(())
    }

    fn store(self, _: &mut State) -> Handle {
        0
    }
}

impl NativeValue for Opaque {
    fn read(state: &State, value: Handle) -> FaultResult<Self> {
        Ok(Self(<*mut c_void as NativeValue>::read(state, value)?))
    }

    fn store(self, state: &mut State) -> Handle {
        self.0.store(state)
    }
}

impl<T> NativeValue for *mut T {
    fn read(state: &State, value: Handle) -> FaultResult<Self> {
        match state.value(value) {
            None if value == 0 => Ok(std::ptr::null_mut()),
            Some(Value::Pointer(address)) => Ok(*address as Self),
            _ => Err(Fault::new("ValueError", "expected a native pointer")),
        }
    }

    fn store(self, state: &mut State) -> Handle {
        if self.is_null() {
            0
        } else {
            state.allocate(Value::Pointer(self as usize))
        }
    }
}

impl<T> NativeValue for *const T {
    fn read(state: &State, value: Handle) -> FaultResult<Self> {
        Ok(<*mut T as NativeValue>::read(state, value)?.cast_const())
    }

    fn store(self, state: &mut State) -> Handle {
        self.cast_mut().store(state)
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(code: u32);
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

#[cfg(windows)]
fn user32_symbol(name: &'static [u8]) -> usize {
    use std::sync::OnceLock;
    static MODULE: OnceLock<usize> = OnceLock::new();
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
    let module = *MODULE.get_or_init(|| {
        let name: Vec<u16> = "user32.dll\0".encode_utf16().collect();
        unsafe {
            LoadLibraryExW(
                name.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            ) as usize
        }
    });
    if module == 0 {
        0
    } else {
        unsafe { GetProcAddress(module as *mut c_void, name.as_ptr()) as usize }
    }
}

macro_rules! declare_apis {
    (user32, $abi:literal, [$($link:tt)*], $($body:tt)*) => {};
    ($module:ident, $abi:literal, [$($link:tt)*], $($body:tt)*) => {
        $($link)*
        unsafe extern $abi { $($body)* }
    };
}

macro_rules! call_api {
    (user32, $abi:literal, $name:ident($($arg:ident: $param:ident),*) -> $result:ident) => {{
        type Entry = unsafe extern $abi fn($(types::$param),*) -> types::$result;
        static ENTRY: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let address = *ENTRY.get_or_init(|| {
            let last_error = unsafe { super::GetLastError() };
            let address = user32_symbol(concat!(stringify!($name), "\0").as_bytes());
            unsafe { super::SetLastError(last_error) };
            address
        });
        if address == 0 {
            return Err(Fault::new("SystemError", concat!("unavailable Win32 export ", stringify!($name))));
        }
        // The declaration above uses the exact ABI of this named system export.
        let entry = unsafe { std::mem::transmute::<usize, Entry>(address) };
        unsafe { entry($($arg),*) }
    }};
    ($module:ident, $abi:literal, $name:ident($($arg:ident: $param:ident),*) -> $result:ident) => {
        unsafe { $name($($arg),*) }
    };
}

macro_rules! adapters {
    ($($module:ident($platform:ident, $library:literal, $cfg:meta, $abi:literal, [$($link:tt)*]) {
        types [$($type:ident),*];
        $($id:literal $adapter:ident $name:ident($($arg:ident: $param:ident),*) -> $result:ident;)*
    })*) => {
        $(
            #[cfg($cfg)]
            #[allow(non_snake_case)]
            mod $module {
                use super::*;

                declare_apis!($module, $abi, [$($link)*],
                    $(fn $name($($arg: types::$param),*) -> types::$result;)*
                );

                $(
                    #[unsafe(no_mangle)]
                    pub extern "C" fn $adapter(
                        a: Handle, b: Handle, c: Handle, text: *const u8, size: u64,
                    ) -> Handle {
                        dispatch(|state, a, b, c, _| {
                            let inline = [a, b, c];
                            let arity = 0usize $(+ { let _ = stringify!($arg); 1 })*;
                            let operands = if arity > inline.len() {
                                state.array(a)?.0.as_slice()
                            } else {
                                &inline[..arity]
                            };
                            let mut args = operands.iter().copied();
                            $(let $arg = <types::$param as NativeValue>::read(
                                state, args.next().expect("compiled API argument")
                            )?;)*
                            let _ = &mut args;
                            // The frontend checks the signature and requires unsafe for raw pointers.
                            let result = call_api!($module, $abi, $name($($arg: $param),*) -> $result);
                            #[cfg(windows)]
                            let last_error = unsafe { super::GetLastError() };
                            let value = result.store(state);
                            #[cfg(windows)]
                            unsafe { super::SetLastError(last_error) };
                            Ok(value)
                        }, a, b, c, text, size)
                    }
                )*
            }
        )*

        #[cfg(feature = "interpreter")]
        pub fn execute(op: u32, [a, b, c]: [Handle; 3], text: &str) -> Option<Handle> {
            match op {
                $($(#[cfg($cfg)] $id => Some($module::$adapter(a, b, c, text.as_ptr(), text.len() as u64)),)*)*
                _ => None,
            }
        }
    };
}

system_apis!(adapters);
