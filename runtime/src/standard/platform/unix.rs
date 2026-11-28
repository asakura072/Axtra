use super::*;
use std::ffi::CStr;
use std::io::Write;
use std::process::{Command, Stdio};

pub(super) fn calendar(seconds: i64, local: bool) -> io::Result<String> {
    #[allow(clippy::useless_conversion)]
    let seconds = seconds.try_into().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "timestamp outside time_t range",
        )
    })?;
    let mut time = std::mem::MaybeUninit::<libc::tm>::uninit();
    let format = if local {
        c"%Y-%m-%dT%H:%M:%S%z"
    } else {
        c"%Y-%m-%dT%H:%M:%SZ"
    };
    let mut buffer = [0 as libc::c_char; 64];
    // The time functions populate caller-owned storage, including the local offset.
    unsafe {
        let converted = if local {
            libc::localtime_r(&seconds, time.as_mut_ptr())
        } else {
            libc::gmtime_r(&seconds, time.as_mut_ptr())
        };
        if converted.is_null() {
            return Err(io::Error::last_os_error());
        }
        if libc::strftime(
            buffer.as_mut_ptr(),
            buffer.len(),
            format.as_ptr(),
            converted,
        ) == 0
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "could not format calendar time",
            ));
        }
        Ok(CStr::from_ptr(buffer.as_ptr())
            .to_string_lossy()
            .into_owned())
    }
}

const INPUT: libc::c_int = libc::STDIN_FILENO;
static ORIGINAL: Mutex<Option<libc::termios>> = Mutex::new(None);
static PENDING: Mutex<Vec<u8>> = Mutex::new(Vec::new());

pub(super) fn raw(enabled: bool) -> io::Result<()> {
    let mut original = mutex(&ORIGINAL);
    // Both tcgetattr and tcsetattr operate on this process's terminal descriptor.
    unsafe {
        if enabled && original.is_none() {
            let mut settings = std::mem::MaybeUninit::<libc::termios>::uninit();
            if libc::tcgetattr(INPUT, settings.as_mut_ptr()) != 0 {
                return Err(io::Error::last_os_error());
            }
            let saved = settings.assume_init();
            let mut raw = saved;
            libc::cfmakeraw(&mut raw);
            if libc::tcsetattr(INPUT, libc::TCSANOW, &raw) != 0 {
                return Err(io::Error::last_os_error());
            }
            *original = Some(saved);
        } else if !enabled && let Some(saved) = &*original {
            if libc::tcsetattr(INPUT, libc::TCSANOW, saved) != 0 {
                return Err(io::Error::last_os_error());
            }
            *original = None;
        }
    }
    Ok(())
}

fn byte(timeout: i32) -> io::Result<Option<u8>> {
    let mut fd = libc::pollfd {
        fd: INPUT,
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        // poll assures the following one-byte read can make progress.
        let ready = unsafe { libc::poll(&mut fd, 1, timeout) };
        if ready == 0 {
            return Ok(None);
        }
        if ready < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted && timeout < 0 {
                continue;
            }
            return Err(error);
        }
        let mut data: u8 = 0;
        match unsafe { libc::read(INPUT, (&mut data as *mut u8).cast(), 1) } {
            0 => return Ok(None),
            1 => return Ok(Some(data)),
            _ => {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted && timeout < 0 {
                    continue;
                }
                if error.kind() == io::ErrorKind::WouldBlock {
                    return Ok(None);
                }
                return Err(error);
            }
        }
    }
}

pub(super) fn event(blocking: bool) -> io::Result<Option<(&'static str, String)>> {
    let timeout = if blocking { -1 } else { 0 };
    let mut pending = mutex(&PENDING);
    if pending.is_empty() {
        let Some(first) = byte(timeout)? else {
            return Ok(None);
        };
        pending.push(first);
    }
    let first = pending[0];
    if first == 27 {
        if pending.len() == 1
            && let Some(next) = byte(if blocking { 10 } else { 0 })?
        {
            pending.push(next);
        }
        if pending
            .get(1)
            .is_some_and(|value| matches!(value, b'[' | b'O'))
        {
            if pending.len() == 2
                && let Some(next) = byte(if blocking { 10 } else { 0 })?
            {
                pending.push(next);
            }
            if let Some(key) = match pending.get(2) {
                Some(b'A') => Some("Up"),
                Some(b'B') => Some("Down"),
                Some(b'C') => Some("Right"),
                Some(b'D') => Some("Left"),
                Some(b'H') => Some("Home"),
                Some(b'F') => Some("End"),
                _ => None,
            } {
                pending.drain(..3);
                return Ok(Some(("key", key.to_owned())));
            }
        }
        pending.remove(0);
        return Ok(Some(("key", "Escape".to_owned())));
    }
    let width = match first {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => 1,
    };
    while pending.len() < width {
        let Some(next) = byte(timeout)? else {
            return Ok(None);
        };
        if next & 0xC0 != 0x80 {
            pending.clear();
            pending.push(next);
            return Ok(Some(("key", "\u{fffd}".to_owned())));
        }
        pending.push(next);
    }
    let key = String::from_utf8_lossy(&pending[..width]).into_owned();
    pending.drain(..width);
    Ok(Some(("key", key)))
}

enum Clipboard {
    Mac,
    Wayland,
    X11,
}

fn clipboard() -> io::Result<Clipboard> {
    if cfg!(target_os = "macos") {
        Ok(Clipboard::Mac)
    } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        Ok(Clipboard::Wayland)
    } else if std::env::var_os("DISPLAY").is_some() {
        Ok(Clipboard::X11)
    } else {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "no desktop clipboard session",
        ))
    }
}

pub(super) fn clipboard_read() -> io::Result<Option<String>> {
    let (program, args): (&str, &[&str]) = match clipboard()? {
        Clipboard::Mac => ("pbpaste", &[]),
        Clipboard::Wayland => ("wl-paste", &["--no-newline", "--type", "text"]),
        Clipboard::X11 => ("xclip", &["-selection", "clipboard", "-out"]),
    };
    let result = Command::new(program).args(args).output()?;
    if !result.status.success() || result.stdout.is_empty() {
        return Ok(None);
    }
    String::from_utf8(result.stdout)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub(super) fn clipboard_has() -> io::Result<bool> {
    clipboard_read().map(|text| text.is_some())
}

pub(super) fn clipboard_write(text: Option<&str>) -> io::Result<()> {
    let (program, args): (&str, &[&str]) = match clipboard()? {
        Clipboard::Mac => ("pbcopy", &[]),
        Clipboard::Wayland if text.is_none() => ("wl-copy", &["--clear"]),
        Clipboard::Wayland => ("wl-copy", &["--type", "text/plain;charset=utf-8"]),
        Clipboard::X11 => ("xclip", &["-selection", "clipboard", "-in"]),
    };
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let result = child
        .stdin
        .take()
        .unwrap()
        .write_all(text.unwrap_or("").as_bytes());
    let status = child.wait()?;
    result?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("{program} failed with {status}")))
    }
}
