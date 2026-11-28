use super::*;
use std::ffi::c_void;

type WinHandle = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct Calendar {
    year: u16,
    month: u16,
    weekday: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    millis: u16,
}

#[repr(C)]
#[derive(Default)]
struct FileTime {
    low: u32,
    high: u32,
}

impl From<u64> for FileTime {
    fn from(ticks: u64) -> Self {
        Self {
            low: ticks as u32,
            high: (ticks >> 32) as u32,
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct InputRecord {
    event: u16,
    padding: u16,
    down: i32,
    repeat: u16,
    key: u16,
    scan: u16,
    character: u16,
    controls: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn FileTimeToSystemTime(time: *const FileTime, calendar: *mut Calendar) -> i32;
    fn SystemTimeToFileTime(calendar: *const Calendar, time: *mut FileTime) -> i32;
    fn SystemTimeToTzSpecificLocalTimeEx(
        zone: WinHandle,
        utc: *const Calendar,
        local: *mut Calendar,
    ) -> i32;
    fn GetStdHandle(which: u32) -> WinHandle;
    fn GetConsoleMode(input: WinHandle, mode: *mut u32) -> i32;
    fn SetConsoleMode(input: WinHandle, mode: u32) -> i32;
    fn GetNumberOfConsoleInputEvents(input: WinHandle, count: *mut u32) -> i32;
    fn ReadConsoleInputW(
        input: WinHandle,
        records: *mut InputRecord,
        count: u32,
        read: *mut u32,
    ) -> i32;
    fn GlobalAlloc(flags: u32, bytes: usize) -> WinHandle;
    fn GlobalLock(memory: WinHandle) -> WinHandle;
    fn GlobalUnlock(memory: WinHandle) -> i32;
    fn GlobalSize(memory: WinHandle) -> usize;
    fn GlobalFree(memory: WinHandle) -> WinHandle;
    fn LoadLibraryExW(name: *const u16, file: WinHandle, flags: u32) -> WinHandle;
    fn GetProcAddress(module: WinHandle, name: *const u8) -> WinHandle;
    fn FreeLibrary(module: WinHandle) -> i32;
}

macro_rules! clipboard_api {
    ($($field:ident = $name:literal ($($arg:ty),*) -> $result:ty;)*) => {
        struct ClipboardApi {
            $($field: unsafe extern "system" fn($($arg),*) -> $result,)*
        }

        impl ClipboardApi {
            fn get() -> io::Result<&'static Self> {
                static API: LazyLock<Result<ClipboardApi, i32>> = LazyLock::new(|| {
                    let library: Vec<_> = "user32.dll".encode_utf16().chain([0]).collect();
                    // LOAD_LIBRARY_SEARCH_SYSTEM32 keeps lookup in the system directory.
                    let module = unsafe { LoadLibraryExW(library.as_ptr(), std::ptr::null_mut(), 0x800) };
                    let error = || io::Error::last_os_error().raw_os_error().unwrap_or(31);
                    if module.is_null() { return Err(error()); }
                    $(
                        let $field = unsafe { GetProcAddress(module, concat!($name, "\0").as_ptr()) };
                        if $field.is_null() {
                            let code = error();
                            unsafe { FreeLibrary(module); }
                            return Err(code);
                        }
                        // The symbol has the Win32 ABI declared below. Keep the module loaded.
                        let $field = unsafe {
                            std::mem::transmute::<WinHandle, unsafe extern "system" fn($($arg),*) -> $result>($field)
                        };
                    )*
                    Ok(ClipboardApi { $($field,)* })
                });
                API.as_ref().map_err(|&code| io::Error::from_raw_os_error(code))
            }
        }
    };
}

clipboard_api! {
    open = "OpenClipboard" (WinHandle) -> i32;
    close = "CloseClipboard" () -> i32;
    empty = "EmptyClipboard" () -> i32;
    read = "GetClipboardData" (u32) -> WinHandle;
    write = "SetClipboardData" (u32, WinHandle) -> WinHandle;
    has = "IsClipboardFormatAvailable" (u32) -> i32;
    create_window = "CreateWindowExW" (u32, *const u16, *const u16, u32, i32, i32, i32, i32,
        WinHandle, WinHandle, WinHandle, WinHandle) -> WinHandle;
    destroy_window = "DestroyWindow" (WinHandle) -> i32;
}

pub(super) fn calendar(seconds: i64, local: bool) -> io::Result<String> {
    let ticks = (i128::from(seconds) + 11_644_473_600) * 10_000_000;
    let ticks = u64::try_from(ticks).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "timestamp outside FILETIME range",
        )
    })?;
    let mut utc = Calendar::default();
    // Win32 fills the caller-owned calendar and preserves the UTC offset when converted.
    if unsafe { FileTimeToSystemTime(&ticks.into(), &mut utc) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let (calendar, zone) = if local {
        let mut calendar = Calendar::default();
        let mut local_ticks = FileTime::default();
        if unsafe { SystemTimeToTzSpecificLocalTimeEx(std::ptr::null_mut(), &utc, &mut calendar) }
            == 0
            || unsafe { SystemTimeToFileTime(&calendar, &mut local_ticks) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let local_ticks = (u64::from(local_ticks.high) << 32) | u64::from(local_ticks.low);
        let minutes = (i128::from(local_ticks) - i128::from(ticks)) / 600_000_000;
        let sign = if minutes < 0 { '-' } else { '+' };
        let minutes = minutes.abs();
        (
            calendar,
            format!("{sign}{:02}{:02}", minutes / 60, minutes % 60),
        )
    } else {
        (utc, "Z".to_owned())
    };
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{zone}",
        calendar.year,
        calendar.month,
        calendar.day,
        calendar.hour,
        calendar.minute,
        calendar.second
    ))
}

static ORIGINAL: Mutex<Option<u32>> = Mutex::new(None);
static INPUT: Mutex<(Option<u16>, Option<(String, u16)>)> = Mutex::new((None, None));

fn console() -> io::Result<WinHandle> {
    // STD_INPUT_HANDLE is encoded as the unsigned representation of -10.
    let handle = unsafe { GetStdHandle(-10_i32 as u32) };
    if handle.is_null() || handle as isize == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(handle)
}

pub(super) fn raw(enabled: bool) -> io::Result<()> {
    let mut original = mutex(&ORIGINAL);
    if enabled && original.is_none() {
        let input = console()?;
        let mut mode = 0;
        if unsafe { GetConsoleMode(input, &mut mode) } == 0
            || unsafe { SetConsoleMode(input, (mode & !(1 | 2 | 4 | 0x200)) | 0x8) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        *original = Some(mode);
    } else if !enabled && let Some(mode) = *original {
        if unsafe { SetConsoleMode(console()?, mode) } == 0 {
            return Err(io::Error::last_os_error());
        }
        *original = None;
    }
    Ok(())
}

pub(super) fn event(blocking: bool) -> io::Result<Option<(&'static str, String)>> {
    let input = console()?;
    let mut state = mutex(&INPUT);
    if let Some((key, repeats)) = &mut state.1 {
        let result = key.clone();
        *repeats -= 1;
        if *repeats == 0 {
            state.1 = None;
        }
        return Ok(Some(("key", result)));
    }
    loop {
        let mut count = 0;
        if !blocking {
            if unsafe { GetNumberOfConsoleInputEvents(input, &mut count) } == 0 {
                return Err(io::Error::last_os_error());
            }
            if count == 0 {
                return Ok(None);
            }
        }
        let mut record = InputRecord::default();
        if unsafe { ReadConsoleInputW(input, &mut record, 1, &mut count) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if count == 0 {
            return Ok(None);
        }
        match record.event {
            2 => return Ok(Some(("mouse", String::new()))),
            4 => return Ok(Some(("resize", String::new()))),
            16 => return Ok(Some(("focus", String::new()))),
            1 if record.down != 0 => {}
            _ => continue,
        }
        let key = match record.character {
            0xD800..=0xDBFF => {
                state.0 = Some(record.character);
                continue;
            }
            0xDC00..=0xDFFF => {
                let high = state.0.take().unwrap_or(0);
                String::from_utf16_lossy(&[high, record.character])
            }
            0 => match record.key {
                0x21 => "PageUp".to_owned(),
                0x22 => "PageDown".to_owned(),
                0x23 => "End".to_owned(),
                0x24 => "Home".to_owned(),
                0x25 => "Left".to_owned(),
                0x26 => "Up".to_owned(),
                0x27 => "Right".to_owned(),
                0x28 => "Down".to_owned(),
                0x2d => "Insert".to_owned(),
                0x2e => "Delete".to_owned(),
                0x70..=0x87 => format!("F{}", record.key - 0x6f),
                _ => continue,
            },
            27 => "Escape".to_owned(),
            unit => {
                state.0 = None;
                String::from_utf16_lossy(&[unit])
            }
        };
        if record.repeat > 1 {
            state.1 = Some((key.clone(), record.repeat - 1));
        }
        return Ok(Some(("key", key)));
    }
}

const UNICODE_TEXT: u32 = 13;

struct Clipboard {
    window: WinHandle,
    api: &'static ClipboardApi,
}

impl Clipboard {
    fn open(writing: bool) -> io::Result<Self> {
        let api = ClipboardApi::get()?;
        let null = std::ptr::null_mut();
        let window = if writing {
            // An invisible built-in STATIC window can own the clipboard in a console process.
            let class = [83, 84, 65, 84, 73, 67, 0];
            let window = unsafe {
                (api.create_window)(
                    0,
                    class.as_ptr(),
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    -3_isize as WinHandle,
                    null,
                    null,
                    null,
                )
            };
            if window.is_null() {
                return Err(io::Error::last_os_error());
            }
            window
        } else {
            null
        };
        if unsafe { (api.open)(window) } == 0 {
            let error = io::Error::last_os_error();
            if !window.is_null() {
                unsafe {
                    (api.destroy_window)(window);
                }
            }
            return Err(error);
        }
        Ok(Self { window, api })
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            (self.api.close)();
            if !self.window.is_null() {
                (self.api.destroy_window)(self.window);
            }
        }
    }
}

pub(super) fn clipboard_has() -> io::Result<bool> {
    let api = ClipboardApi::get()?;
    Ok(unsafe { (api.has)(UNICODE_TEXT) } != 0)
}

pub(super) fn clipboard_read() -> io::Result<Option<String>> {
    let clipboard = Clipboard::open(false)?;
    unsafe {
        if (clipboard.api.has)(UNICODE_TEXT) == 0 {
            return Ok(None);
        }
        let memory = (clipboard.api.read)(UNICODE_TEXT);
        if memory.is_null() {
            return Err(io::Error::last_os_error());
        }
        let length = GlobalSize(memory) / 2;
        let text = GlobalLock(memory).cast::<u16>();
        if text.is_null() {
            return Err(io::Error::last_os_error());
        }
        let units = std::slice::from_raw_parts(text, length);
        let end = units.iter().position(|&unit| unit == 0).unwrap_or(length);
        let result = String::from_utf16(&units[..end]);
        GlobalUnlock(memory);
        result
            .map(Some)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

pub(super) fn clipboard_write(text: Option<&str>) -> io::Result<()> {
    let text = text
        .map(|text| {
            if text.contains('\0') {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "clipboard text contains NUL",
                ));
            }
            Ok(text.encode_utf16().chain([0]).collect::<Vec<_>>())
        })
        .transpose()?;
    let clipboard = Clipboard::open(true)?;
    unsafe {
        if (clipboard.api.empty)() == 0 {
            return Err(io::Error::last_os_error());
        }
        if let Some(units) = text {
            let memory = GlobalAlloc(2, units.len() * 2);
            if memory.is_null() {
                return Err(io::Error::last_os_error());
            }
            let destination = GlobalLock(memory).cast::<u16>();
            if destination.is_null() {
                let error = io::Error::last_os_error();
                GlobalFree(memory);
                return Err(error);
            }
            std::ptr::copy_nonoverlapping(units.as_ptr(), destination, units.len());
            GlobalUnlock(memory);
            if (clipboard.api.write)(UNICODE_TEXT, memory).is_null() {
                let error = io::Error::last_os_error();
                GlobalFree(memory);
                return Err(error);
            }
            // On success ownership of the memory transfers to the system.
        }
    }
    Ok(())
}
