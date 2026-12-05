use super::*;
use std::io;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
use windows as os;

#[cfg(not(any(unix, windows)))]
mod os {
    use super::io;
    fn unsupported<T>() -> io::Result<T> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "operation unavailable on this target",
        ))
    }
    pub(super) fn calendar(_: i64, _: bool) -> io::Result<String> {
        unsupported()
    }
    pub(super) fn event(_: bool) -> io::Result<Option<(&'static str, String)>> {
        unsupported()
    }
    pub(super) fn raw(_: bool) -> io::Result<()> {
        unsupported()
    }
    pub(super) fn clipboard_read() -> io::Result<Option<String>> {
        unsupported()
    }
    pub(super) fn clipboard_write(_: Option<&str>) -> io::Result<()> {
        unsupported()
    }
    pub(super) fn clipboard_has() -> io::Result<bool> {
        unsupported()
    }
}

pub(super) fn calendar(seconds: f64, local: bool) -> FaultResult<String> {
    if !seconds.is_finite()
        || !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&seconds)
    {
        return Err(value_error("timestamp is outside the supported range"));
    }
    os::calendar(seconds.floor() as i64, local).map_err(os_error("TimeError"))
}

#[cfg(all(windows, feature = "interpreter"))]
pub(crate) fn read_console_clipboard() -> io::Result<Option<String>> {
    os::clipboard_read()
}

impl State {
    #[inline(always)]
    pub(super) fn std_terminal<const OP: u32>(&mut self) -> FaultResult<Handle> {
        if matches!(OP, SET_RAW_MODE | RESTORE_MODE) {
            os::raw(OP == SET_RAW_MODE).map_err(os_error("TerminalError"))?;
            return Ok(0);
        }
        let keys_only = matches!(OP, READ_KEY | POLL_KEY);
        if matches!(OP, READ_KEY | READ_EVENT) {
            output::flush_pending().map_err(os_error("IoError"))?;
        }
        loop {
            let event = os::event(matches!(OP, READ_KEY | READ_EVENT))
                .map_err(os_error("TerminalError"))?;
            let Some((kind, key)) = event else {
                return Ok(0);
            };
            if keys_only {
                if kind == "key" {
                    return Ok(self.std_box_text(key));
                }
            } else {
                let kind = self.std_box_text(kind);
                let key = self.std_box_text(key);
                return Ok(self.std_record(&[("kind", kind), ("key", key)]));
            }
        }
    }

    #[inline(always)]
    pub(super) fn std_clipboard<const OP: u32>(&mut self, a: Handle) -> FaultResult<Handle> {
        let error = os_error("ClipboardError");
        match OP {
            READ_CLIPBOARD => Ok(os::clipboard_read()
                .map_err(error)?
                .map_or(0, |text| self.std_box_text(text))),
            WRITE_CLIPBOARD => {
                os::clipboard_write(Some(self.word(a)?.as_ref())).map_err(error)?;
                Ok(0)
            }
            CLEAR_CLIPBOARD => {
                os::clipboard_write(None).map_err(error)?;
                Ok(0)
            }
            HAS_CLIPBOARD => Ok(self.allocate(Value::Bool(os::clipboard_has().map_err(error)?))),
            _ => unreachable!(),
        }
    }
}
