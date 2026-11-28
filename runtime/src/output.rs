use std::io::{self, BufWriter, Write};
use std::sync::{Mutex, OnceLock};

#[cfg(windows)]
use crate::windows_console::{ConsoleStream, STD_ERROR, STD_OUTPUT};

static STDOUT: OnceLock<Mutex<Output>> = OnceLock::new();
static STDERR: OnceLock<Mutex<Output>> = OnceLock::new();
// The exit path can flush an active stream without pulling in the stdout
// implementation when the generated program has no output operations.
static FLUSH_STDOUT: OnceLock<fn() -> io::Result<()>> = OnceLock::new();

pub fn flush_pending() -> io::Result<()> {
    FLUSH_STDOUT.get().map_or(Ok(()), |flush| flush())
}

fn flush_stdout() -> io::Result<()> {
    with_output(true, Output::flush)
}

fn with_output<T>(
    stdout: bool,
    operation: impl FnOnce(&mut Output) -> io::Result<T>,
) -> io::Result<T> {
    let cell = if stdout { &STDOUT } else { &STDERR };
    let mutex = cell.get_or_init(|| {
        let output = Output::new(stdout);
        if stdout && matches!(output, Output::Buffered(_)) {
            let _ = FLUSH_STDOUT.set(flush_stdout);
        }
        Mutex::new(output)
    });
    let mut output = mutex.lock().unwrap_or_else(|error| error.into_inner());
    operation(&mut output)
}

pub fn text(stdout: bool, text: &str, newline: bool) -> io::Result<()> {
    with_output(stdout, |output| output.text(text, newline))
}

pub fn bytes(stdout: bool, bytes: &[u8]) -> io::Result<usize> {
    with_output(stdout, |output| match output {
        Output::Buffered(buffer) => buffer.write(bytes),
        Output::Immediate(stream) => stream.write(bytes),
    })
}

pub fn flush(stdout: bool) -> io::Result<()> {
    with_output(stdout, Output::flush)
}

enum Output {
    Buffered(BufWriter<RawStream>),
    Immediate(RawStream),
}

impl Output {
    fn new(stdout: bool) -> Self {
        let stream = RawStream::new(stdout);
        if stdout && !stream.terminal() {
            Self::Buffered(BufWriter::with_capacity(64 * 1024, stream))
        } else {
            Self::Immediate(stream)
        }
    }

    fn text(&mut self, text: &str, newline: bool) -> io::Result<()> {
        match self {
            Self::Buffered(buffer) => {
                buffer.write_all(text.as_bytes())?;
                if newline {
                    buffer.write_all(b"\n")?;
                }
                Ok(())
            }
            Self::Immediate(stream) => stream.text(text, newline),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Buffered(buffer) => buffer.flush(),
            Self::Immediate(stream) => stream.flush(),
        }
    }
}

#[cfg(windows)]
struct RawStream {
    console: ConsoleStream,
    wide: Vec<u16>,
    line: Vec<u8>,
}

#[cfg(windows)]
impl RawStream {
    fn new(stdout: bool) -> Self {
        Self {
            console: ConsoleStream::new(if stdout { STD_OUTPUT } else { STD_ERROR }),
            wide: Vec::new(),
            line: Vec::new(),
        }
    }

    fn terminal(&self) -> bool {
        self.console.terminal
    }

    fn text(&mut self, text: &str, newline: bool) -> io::Result<()> {
        if self.terminal() {
            self.wide.clear();
            if text.is_ascii() {
                self.wide.extend(text.bytes().map(u16::from));
            } else {
                self.wide.extend(text.encode_utf16());
            }
            if newline {
                self.wide.push(b'\n'.into());
            }
            return self.console.write_wide(&self.wide).map_err(win_error);
        }
        if newline {
            self.line.clear();
            self.line.extend_from_slice(text.as_bytes());
            self.line.push(b'\n');
            let mut line = &self.line[..];
            while !line.is_empty() {
                let written = self.console.write_bytes(line).map_err(win_error)?;
                if written == 0 {
                    return Err(io::ErrorKind::WriteZero.into());
                }
                line = &line[written..];
            }
            Ok(())
        } else {
            self.write_all(text.as_bytes())
        }
    }
}

#[cfg(windows)]
impl Write for RawStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if !self.terminal() {
            return self.console.write_bytes(bytes).map_err(win_error);
        }
        let text = match std::str::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) if error.valid_up_to() != 0 => {
                // Only consume the valid prefix. The next write reports the invalid byte.
                std::str::from_utf8(&bytes[..error.valid_up_to()]).unwrap()
            }
            Err(error) => return Err(io::Error::new(io::ErrorKind::InvalidData, error)),
        };
        self.text(text, false)?;
        Ok(text.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(windows)]
fn win_error(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code as i32)
}

#[cfg(not(windows))]
struct RawStream {
    stdout: bool,
    terminal: bool,
    line: Vec<u8>,
}

#[cfg(not(windows))]
impl RawStream {
    fn new(stdout: bool) -> Self {
        use std::io::IsTerminal;
        Self {
            stdout,
            terminal: stdout && io::stdout().is_terminal(),
            line: Vec::new(),
        }
    }

    fn terminal(&self) -> bool {
        self.terminal
    }

    fn text(&mut self, text: &str, newline: bool) -> io::Result<()> {
        let bytes = if newline {
            self.line.clear();
            self.line.extend_from_slice(text.as_bytes());
            self.line.push(b'\n');
            &self.line
        } else {
            text.as_bytes()
        };
        if self.stdout {
            let mut stream = io::stdout().lock();
            stream.write_all(bytes)?;
            stream.flush()
        } else {
            io::stderr().lock().write_all(bytes)
        }
    }
}

#[cfg(not(windows))]
impl Write for RawStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.stdout {
            let mut stream = io::stdout().lock();
            let written = stream.write(bytes)?;
            if self.terminal {
                stream.flush()?;
            }
            Ok(written)
        } else {
            io::stderr().lock().write(bytes)
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.stdout {
            io::stdout().flush()
        } else {
            io::stderr().flush()
        }
    }
}
