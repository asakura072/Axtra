use std::cell::LazyCell;
use std::collections::VecDeque;
use std::io::{self, IsTerminal, Write};
#[cfg(unix)]
use std::time::Duration;

use crossterm::cursor::MoveToColumn;
#[cfg(unix)]
use crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste};
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::queue;
use crossterm::terminal::{self, Clear, ClearType};
use unicode_width::UnicodeWidthChar;

use super::{CONTINUATION_PROMPT, INPUT_PROMPT, strip_prompts, syntax};

#[cfg(windows)]
mod windows;

#[derive(Default)]
pub(super) struct Input {
    queued: VecDeque<String>,
    history: Vec<String>,
}

impl Input {
    pub(super) fn open() -> Option<Self> {
        (io::stdin().is_terminal() && io::stdout().is_terminal() && terminal::size().is_ok())
            .then(Self::default)
    }

    pub(super) fn read_line(
        &mut self,
        prompt: &str,
        strip_prefix: impl FnOnce() -> bool,
    ) -> io::Result<Option<String>> {
        let mut stdout = io::stdout();
        let initial = self.queued.pop_front().unwrap_or_default();
        let strip_prefix = LazyCell::new(strip_prefix);
        let strip = |line: &str| line.starts_with(['.', '>']) && *strip_prefix;
        if initial.ends_with('\n') {
            let visible = if strip(&initial) {
                strip_prompts(&initial)
            } else {
                &initial
            };
            let mut column = 0;
            writeln!(
                stdout,
                "{prompt}{}",
                printable(visible.trim_end_matches('\n'), &mut column)
            )?;
            stdout.flush()?;
            return Ok(Some(initial));
        }

        #[cfg(unix)]
        let _mode = InputMode::enter()?;
        #[cfg(windows)]
        let mut console = windows::ConsoleInput::enter()?;
        let mut line = Line {
            cursor: initial.len(),
            text: initial,
        };
        let mut previous = self.history.len();
        let mut draft = String::new();
        repaint(&mut stdout, prompt, &line, strip(&line.text))?;
        loop {
            #[cfg(unix)]
            let event = Some(event::read()?);
            #[cfg(windows)]
            let event = console.read()?;
            let submit = match event {
                Some(Event::Paste(text)) => line.paste(&text, &mut self.queued),
                Some(Event::Key(key)) if key.kind != KeyEventKind::Release => {
                    let control = key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT);
                    match (key.code, control) {
                        (KeyCode::Enter, _) => true,
                        (KeyCode::Char('c'), true) => {
                            queue!(stdout, MoveToColumn(0), Clear(ClearType::CurrentLine))?;
                            stdout.write_all(b"^C\r\n")?;
                            stdout.flush()?;
                            return Err(io::ErrorKind::Interrupted.into());
                        }
                        (KeyCode::Char('d'), true) if line.text.is_empty() => return Ok(None),
                        #[cfg(windows)]
                        (KeyCode::Char('z'), true) if line.text.is_empty() => return Ok(None),
                        #[cfg(windows)]
                        (KeyCode::Char('v'), true) => {
                            match axrt::interpreter::read_console_clipboard() {
                                Ok(Some(text)) => line.paste(&text, &mut self.queued),
                                _ => false,
                            }
                        }
                        (key, control) => {
                            match (key, control) {
                                (KeyCode::Left, _) => line.cursor = line.left(),
                                (KeyCode::Right, _) => line.cursor = line.right(),
                                (KeyCode::Home, _) | (KeyCode::Char('a'), true) => line.cursor = 0,
                                (KeyCode::End, _) | (KeyCode::Char('e'), true) => {
                                    line.cursor = line.text.len()
                                }
                                (KeyCode::Backspace, _) => {
                                    let left = line.left();
                                    line.text.drain(left..line.cursor);
                                    line.cursor = left;
                                }
                                (KeyCode::Delete, _) | (KeyCode::Char('d'), true) => {
                                    line.text.drain(line.cursor..line.right());
                                }
                                (KeyCode::Char('u'), true) => {
                                    line.text.drain(..line.cursor);
                                    line.cursor = 0;
                                }
                                (KeyCode::Char('k'), true) => line.text.truncate(line.cursor),
                                (KeyCode::Up, _) if previous > 0 => {
                                    if previous == self.history.len() {
                                        draft.clone_from(&line.text);
                                    }
                                    previous -= 1;
                                    line.replace(&self.history[previous]);
                                }
                                (KeyCode::Down, _) if previous < self.history.len() => {
                                    previous += 1;
                                    line.replace(self.history.get(previous).unwrap_or(&draft));
                                }
                                (KeyCode::Char(ch), false) if !ch.is_control() => {
                                    line.text.insert(line.cursor, ch);
                                    line.cursor += ch.len_utf8();
                                }
                                (KeyCode::Tab, false) => {
                                    line.text.insert(line.cursor, '\t');
                                    line.cursor += 1;
                                }
                                _ => {}
                            }
                            false
                        }
                    }
                }
                _ => false,
            };
            if submit {
                let visible = if strip(&line.text) {
                    strip_prompts(&line.text)
                } else {
                    &line.text
                };
                let mut column = 0;
                queue!(stdout, MoveToColumn(0), Clear(ClearType::CurrentLine))?;
                write!(stdout, "{prompt}{}\r\n", printable(visible, &mut column))?;
                stdout.flush()?;
                if !line.text.trim().is_empty() {
                    self.history.push(line.text.clone());
                }
                line.text.push('\n');
                return Ok(Some(line.text));
            }
            // On consoles that send a paste as key events, paint once the burst drains.
            #[cfg(unix)]
            let ready = event::poll(Duration::ZERO)?;
            #[cfg(windows)]
            let ready = console.pending()?;
            if !ready {
                repaint(&mut stdout, prompt, &line, strip(&line.text))?;
            }
        }
    }
}

#[cfg(unix)]
struct InputMode;

#[cfg(unix)]
impl InputMode {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let guard = Self;
        crossterm::execute!(io::stdout(), EnableBracketedPaste)?;
        Ok(guard)
    }
}

#[cfg(unix)]
impl Drop for InputMode {
    fn drop(&mut self) {
        let _ = crossterm::execute!(io::stdout(), DisableBracketedPaste);
        let _ = terminal::disable_raw_mode();
    }
}

struct Line {
    text: String,
    cursor: usize,
}

impl Line {
    fn left(&self) -> usize {
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(offset, _)| offset)
    }

    fn right(&self) -> usize {
        self.cursor
            + self.text[self.cursor..]
                .chars()
                .next()
                .map_or(0, char::len_utf8)
    }

    fn replace(&mut self, text: &str) {
        self.text.clear();
        self.text.push_str(text);
        self.cursor = self.text.len();
    }

    fn paste(&mut self, text: &str, queued: &mut VecDeque<String>) -> bool {
        let text = syntax::normalize(text);
        self.text.insert_str(self.cursor, &text);
        self.cursor += text.len();
        let Some(newline) = self.text.find('\n') else {
            return false;
        };
        let remainder = self.text.split_off(newline + 1);
        queued.extend(remainder.split_inclusive('\n').map(str::to_owned));
        self.text.pop();
        true
    }
}

fn printable(text: &str, column: &mut usize) -> String {
    let mut rendered = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch == '\t' {
            let spaces = 4 - *column % 4;
            rendered.extend(std::iter::repeat_n(' ', spaces));
            *column += spaces;
        } else {
            let ch = if ch.is_control() { '\u{fffd}' } else { ch };
            rendered.push(ch);
            *column += ch.width().unwrap_or(0);
        }
    }
    rendered
}

fn repaint(out: &mut impl Write, prompt: &str, line: &Line, strip: bool) -> io::Result<()> {
    let mut visible = if strip {
        strip_prompts(&line.text)
    } else {
        &line.text
    };
    if strip && (INPUT_PROMPT.starts_with(visible) || CONTINUATION_PROMPT.starts_with(visible)) {
        // A marker may still be arriving one key at a time.
        visible = "";
    }
    let hidden = line.text.len() - visible.len();
    let cursor = line.cursor.saturating_sub(hidden);
    let mut column = 0;
    let left = printable(&visible[..cursor], &mut column);
    let right = printable(&visible[cursor..], &mut column);
    let columns = usize::from(terminal::size()?.0);
    let available = columns.saturating_sub(prompt.len() + 1);
    let mut width = 0;
    let mut start = left.len();
    for (offset, ch) in left.char_indices().rev() {
        width += ch.width().unwrap_or(0);
        if width > available {
            width -= ch.width().unwrap_or(0);
            break;
        }
        start = offset;
    }
    let cursor_column = (prompt.len() + width).min(columns.saturating_sub(1));
    let mut end = 0;
    for (offset, ch) in right.char_indices() {
        width += ch.width().unwrap_or(0);
        if width > available {
            break;
        }
        end = offset + ch.len_utf8();
    }
    queue!(out, MoveToColumn(0), Clear(ClearType::CurrentLine))?;
    write!(out, "{prompt}{}{}", &left[start..], &right[..end])?;
    queue!(out, MoveToColumn(cursor_column as u16))?;
    out.flush()
}
