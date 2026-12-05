use std::io;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use crossterm_winapi::{Console, ConsoleMode, Handle, InputRecord};
use winapi::um::wincon::{
    ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT, LEFT_ALT_PRESSED,
    LEFT_CTRL_PRESSED, RIGHT_ALT_PRESSED, RIGHT_CTRL_PRESSED,
};
use winapi::um::winuser::{
    VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_TAB,
    VK_UP,
};

pub(super) struct ConsoleInput {
    console: Console,
    mode: ConsoleMode,
    original_mode: u32,
    high_surrogate: Option<u16>,
    repeated: Option<(KeyEvent, u16)>,
}

impl ConsoleInput {
    pub(super) fn enter() -> io::Result<Self> {
        let console = Console::from(Handle::current_in_handle()?);
        let mode = ConsoleMode::from(Handle::current_in_handle()?);
        let original_mode = mode.mode()?;
        mode.set_mode(
            original_mode & !(ENABLE_ECHO_INPUT | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT),
        )?;
        Ok(Self {
            console,
            mode,
            original_mode,
            high_surrogate: None,
            repeated: None,
        })
    }

    pub(super) fn pending(&self) -> io::Result<bool> {
        Ok(self.repeated.is_some() || self.console.number_of_console_input_events()? != 0)
    }

    pub(super) fn read(&mut self) -> io::Result<Option<Event>> {
        if let Some((key, count)) = self.repeated.take() {
            self.repeated = (count > 1).then_some((key, count - 1));
            return Ok(Some(Event::Key(key)));
        }
        let InputRecord::KeyEvent(record) = self.console.read_single_input_event()? else {
            return Ok(None);
        };
        let virtual_key = i32::from(record.virtual_key_code);
        if !record.key_down && !(virtual_key == VK_MENU && record.u_char != 0) {
            return Ok(None);
        }
        let mut modifiers = KeyModifiers::empty();
        modifiers.set(
            KeyModifiers::CONTROL,
            record
                .control_key_state
                .has_state(LEFT_CTRL_PRESSED | RIGHT_CTRL_PRESSED),
        );
        modifiers.set(
            KeyModifiers::ALT,
            record
                .control_key_state
                .has_state(LEFT_ALT_PRESSED | RIGHT_ALT_PRESSED),
        );
        let code = match virtual_key {
            VK_BACK => KeyCode::Backspace,
            VK_TAB => KeyCode::Tab,
            VK_RETURN => KeyCode::Enter,
            VK_HOME => KeyCode::Home,
            VK_END => KeyCode::End,
            VK_LEFT => KeyCode::Left,
            VK_RIGHT => KeyCode::Right,
            VK_UP => KeyCode::Up,
            VK_DOWN => KeyCode::Down,
            VK_DELETE => KeyCode::Delete,
            _ => {
                let ch = match record.u_char {
                    high @ 0xD800..=0xDBFF => {
                        self.high_surrogate = Some(high);
                        return Ok(None);
                    }
                    low @ 0xDC00..=0xDFFF => {
                        let Some(high) = self.high_surrogate.take() else {
                            return Ok(None);
                        };
                        char::decode_utf16([high, low]).next().and_then(Result::ok)
                    }
                    0x00..=0x1F if modifiers.contains(KeyModifiers::CONTROL) => {
                        u8::try_from(virtual_key)
                            .ok()
                            .filter(u8::is_ascii_uppercase)
                            .map(|letter| char::from(letter.to_ascii_lowercase()))
                    }
                    0x00..=0x1F => return Ok(None),
                    unit => char::from_u32(u32::from(unit)),
                };
                let Some(ch) = ch else { return Ok(None) };
                KeyCode::Char(ch)
            }
        };
        self.high_surrogate = None;
        let key = KeyEvent::new(code, modifiers);
        if record.repeat_count > 1 {
            self.repeated = Some((key, record.repeat_count - 1));
        }
        Ok(Some(Event::Key(key)))
    }
}

impl Drop for ConsoleInput {
    fn drop(&mut self) {
        let _ = self.mode.set_mode(self.original_mode);
    }
}
