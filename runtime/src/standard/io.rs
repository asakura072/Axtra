use super::*;
use std::io;

fn is_stdout(name: &str) -> FaultResult<bool> {
    match name {
        "stdout" => Ok(true),
        "stderr" => Ok(false),
        _ => Err(value_error("expected stdout or stderr")),
    }
}

impl State {
    #[inline(always)]
    pub(super) fn std_stream<const OP: u32>(
        &mut self,
        a: Handle,
        b: Handle,
    ) -> FaultResult<Handle> {
        let stream = self.word(a)?;
        match OP {
            IO_READ_LINE | IO_READ => {
                if stream != "stdin" {
                    return Err(value_error("expected stdin"));
                }
                output::flush_pending().map_err(os_error("IoError"))?;
                if OP == IO_READ {
                    let bytes = limited_read(io::stdin().lock(), self.std_uint(b)?)
                        .map_err(os_error("IoError"))?;
                    return Ok(self.std_box_bytes(&bytes));
                }
                let mut text = String::new();
                let size = io::stdin()
                    .read_line(&mut text)
                    .map_err(os_error("IoError"))?;
                if size == 0 {
                    return Ok(0);
                }
                if text.ends_with('\n') {
                    text.pop();
                    if text.ends_with('\r') {
                        text.pop();
                    }
                }
                Ok(self.std_box_text(text))
            }
            IO_WRITE => {
                let bytes = self.std_bytes(b)?;
                let written = output::bytes(is_stdout(&stream)?, &bytes).map_err(os_error("IoError"))?;
                Ok(self.std_box_uint(written as u64))
            }
            IO_WRITE_LINE => {
                let text = self.word(b)?;
                output::text(is_stdout(&stream)?, &text, true).map_err(os_error("IoError"))?;
                Ok(0)
            }
            IO_FLUSH => {
                output::flush(is_stdout(&stream)?).map_err(os_error("IoError"))?;
                Ok(0)
            }
            _ => unreachable!(),
        }
    }
}
