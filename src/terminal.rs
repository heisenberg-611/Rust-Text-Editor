use crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal as RatatuiTerminal};
use std::io::{self, Stdout};
use std::sync::Once;

static PANIC_HOOK_INIT: Once = Once::new();

fn restore_terminal_raw_state() {
    let _ = disable_raw_mode();
    let mut stdout = io::stdout();
    let _ = execute!(stdout, DisableMouseCapture, LeaveAlternateScreen);
    let _ = execute!(stdout, crossterm::cursor::Show);
}

pub struct Terminal {
    pub backend: RatatuiTerminal<CrosstermBackend<Stdout>>,
    mouse_enabled: bool,
    stopped: bool,
}

impl Terminal {
    pub fn new(mouse_support: bool) -> io::Result<Self> {
        PANIC_HOOK_INIT.call_once(|| {
            let default_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                restore_terminal_raw_state();
                default_hook(info);
            }));
        });

        enable_raw_mode()?;
        let mut stdout = io::stdout();
        if let Err(err) = execute!(stdout, EnterAlternateScreen) {
            let _ = disable_raw_mode();
            return Err(err);
        }
        if mouse_support
            && let Err(err) = execute!(stdout, EnableMouseCapture)
        {
            let _ = execute!(stdout, LeaveAlternateScreen);
            let _ = disable_raw_mode();
            return Err(err);
        }
        let backend = CrosstermBackend::new(stdout);
        match RatatuiTerminal::new(backend) {
            Ok(terminal) => Ok(Self {
                backend: terminal,
                mouse_enabled: mouse_support,
                stopped: false,
            }),
            Err(err) => {
                restore_terminal_raw_state();
                Err(err)
            }
        }
    }

    pub fn set_mouse_support(&mut self, enabled: bool) -> io::Result<()> {
        if self.mouse_enabled == enabled {
            return Ok(());
        }
        if enabled {
            execute!(self.backend.backend_mut(), EnableMouseCapture)?;
        } else {
            execute!(self.backend.backend_mut(), DisableMouseCapture)?;
        }
        self.mouse_enabled = enabled;
        Ok(())
    }

    pub fn stop(&mut self) -> io::Result<()> {
        if self.stopped {
            return Ok(());
        }
        self.stopped = true;
        let raw_res = disable_raw_mode();
        let exec_res = if self.mouse_enabled {
            execute!(
                self.backend.backend_mut(),
                DisableMouseCapture,
                LeaveAlternateScreen
            )
        } else {
            execute!(self.backend.backend_mut(), LeaveAlternateScreen)
        };
        let cursor_res = self.backend.show_cursor();
        raw_res?;
        exec_res?;
        cursor_res?;
        Ok(())
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
