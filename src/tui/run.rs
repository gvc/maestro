//! The loop that runs a [`Model`] on a terminal: it reads input, runs the commands of `update` on
//! threads, keeps the timers, and draws.

use std::io::{self, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::cursor::{SetCursorStyle, Show};
use crossterm::event::{
    self, DisableBracketedPaste, DisableFocusChange, EnableBracketedPaste, EnableFocusChange,
    Event, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen, SetTitle};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::Rect;
use ratatui::{Terminal, TerminalOptions, Viewport};

use super::model::{DEFAULT_HEIGHT, DEFAULT_WIDTH};
use super::{Cmd, Input, Key, Model, Msg, key};
use crate::error::{Error, Result};
use crate::exec;

/// How long the terminal reader waits for input before it looks for a request.
const POLL: Duration = Duration::from_millis(50);

/// A request to the thread that reads the terminal.
enum Request {
    Background,
    /// Stop reading while another program has the terminal: say so on `stopped`, then wait for
    /// `resume`.
    Pause {
        stopped: Sender<()>,
        resume: Receiver<()>,
    },
    Stop,
}

/// Starts the TUI on `input` and `output` and blocks until the user quits.
pub fn run(mut model: Model, input: impl Input, output: &mut dyn Write) -> Result<()> {
    let tty = input.is_terminal();
    let (tx, rx) = mpsc::channel();
    if tty {
        terminal::enable_raw_mode().map_err(screen_error)?;
    }
    let restore = Restore { tty };
    let reader = if tty {
        let (requests, inbox) = mpsc::channel();
        let tx = tx.clone();
        let thread = thread::spawn(move || read_terminal(&tx, &inbox));
        Some((requests, thread))
    } else {
        let tx = tx.clone();
        thread::spawn(move || key::read_stream(input, |k| tx.send(Msg::Key(k)).is_ok()));
        None
    };

    let ran = enter(&mut *output).and_then(|()| {
        let requests = reader.as_ref().map(|(requests, _)| requests);
        let ran = event_loop(&mut model, tty, &mut *output, &tx, &rx, requests);
        ran.and(leave(&mut *output))
    });

    // The reader must not be in the middle of a query when the terminal's mode is restored.
    if let Some((requests, thread)) = reader {
        let _ = requests.send(Request::Stop);
        let _ = thread.join();
    }
    drop(restore);
    ran.map_err(screen_error)
}

fn screen_error(err: io::Error) -> Error {
    Error::other(format!("terminal: {err}"))
}

/// Leaves raw mode when the TUI ends, and the alternate screen too when it panics.
struct Restore {
    tty: bool,
}

impl Drop for Restore {
    fn drop(&mut self) {
        if thread::panicking() {
            let _ = leave(&mut io::stdout());
        }
        if self.tty {
            let _ = terminal::disable_raw_mode();
        }
    }
}

fn enter(mut out: impl Write) -> io::Result<()> {
    crossterm::execute!(
        out,
        EnterAlternateScreen,
        SetTitle("maestro"),
        SetCursorStyle::SteadyBlock,
        EnableBracketedPaste,
        EnableFocusChange,
        PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES),
    )
}

fn leave(mut out: impl Write) -> io::Result<()> {
    crossterm::execute!(
        out,
        PopKeyboardEnhancementFlags,
        DisableFocusChange,
        DisableBracketedPaste,
        SetCursorStyle::DefaultUserShape,
        LeaveAlternateScreen,
        Show,
    )
}

fn event_loop(
    model: &mut Model,
    tty: bool,
    output: &mut dyn Write,
    tx: &Sender<Msg>,
    rx: &Receiver<Msg>,
    requests: Option<&Sender<Request>>,
) -> io::Result<()> {
    // Output that is not a terminal has no size to ask for.
    let viewport = if tty {
        Viewport::Fullscreen
    } else {
        Viewport::Fixed(Rect::new(0, 0, DEFAULT_WIDTH, DEFAULT_HEIGHT))
    };
    let backend = CrosstermBackend::new(output);
    let mut screen = Terminal::with_options(backend, TerminalOptions { viewport })?;

    let mut cmds = Vec::new();
    if tty && let Ok((width, height)) = terminal::size() {
        cmds.extend(model.update(Msg::Size(width, height)));
    }
    cmds.extend(model.init());
    let mut timers: Vec<(Instant, Msg)> = Vec::new();
    loop {
        for cmd in cmds.drain(..) {
            match cmd {
                Cmd::Quit => return Ok(()),
                Cmd::Exec(mut program, done) => {
                    let paused = pause(requests);
                    if tty {
                        leave(screen.backend_mut())?;
                        terminal::disable_raw_mode()?;
                    }
                    let err = match program.status() {
                        Ok(status) if status.success() => None,
                        Ok(status) => Some(exec::exit_text(status)),
                        Err(err) => Some(err.to_string()),
                    };
                    if tty {
                        terminal::enable_raw_mode()?;
                        enter(screen.backend_mut())?;
                        screen.clear()?;
                    }
                    drop(paused);
                    let _ = tx.send(done(err));
                }
                Cmd::Run(work) => {
                    let tx = tx.clone();
                    thread::spawn(move || tx.send(work()));
                }
                Cmd::After(wait, msg) => timers.push((Instant::now() + wait, msg)),
                Cmd::Frame => {
                    timers.push((Instant::now() + super::anim::until_next_frame(), Msg::Frame))
                }
                Cmd::QueryBackground => {
                    if let Some(requests) = requests {
                        let _ = requests.send(Request::Background);
                    }
                }
            }
        }

        screen.draw(|frame| {
            let area = frame.area();
            if let Some(cursor) = model.draw(area, frame.buffer_mut()) {
                frame.set_cursor_position(cursor);
            }
        })?;

        let next = timers.iter().map(|(at, _)| *at).min();
        let wait = next.map_or(Duration::from_secs(3600), |at| {
            at.saturating_duration_since(Instant::now())
        });
        let mut msg = match rx.recv_timeout(wait) {
            Ok(msg) => Some(msg),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        // Handle what has arrived before drawing again, but nothing after a quit.
        while let Some(m) = msg.take() {
            cmds.extend(model.update(m));
            if !cmds.iter().any(|c| matches!(c, Cmd::Quit)) {
                msg = rx.try_recv().ok();
            }
        }
        let now = Instant::now();
        let (due, later): (Vec<_>, Vec<_>) = timers.into_iter().partition(|(at, _)| *at <= now);
        timers = later;
        for (_, msg) in due {
            cmds.extend(model.update(msg));
        }
    }
}

/// Stops the reader until the returned sender is dropped.
fn pause(requests: Option<&Sender<Request>>) -> Option<Sender<()>> {
    let requests = requests?;
    let (stopped, has_stopped) = mpsc::channel();
    let (resume, resumed) = mpsc::channel();
    let request = Request::Pause {
        stopped,
        resume: resumed,
    };
    requests.send(request).ok()?;
    has_stopped.recv().ok()?;
    Some(resume)
}

/// Reads the terminal's events until asked to stop. It also asks for the background color: the
/// terminal answers on its input, so only the thread that reads the input can ask.
fn read_terminal(tx: &Sender<Msg>, requests: &Receiver<Request>) {
    loop {
        match requests.try_recv() {
            Ok(Request::Background) => {
                if let Ok(c) = terminal_colorsaurus::background_color(Default::default()) {
                    let dark = is_dark(c.r, c.g, c.b);
                    let _ = tx.send(Msg::Background { dark });
                }
                continue;
            }
            Ok(Request::Pause { stopped, resume }) => {
                let _ = stopped.send(());
                // Ends when the sender is dropped.
                let _ = resume.recv();
                continue;
            }
            Ok(Request::Stop) | Err(mpsc::TryRecvError::Disconnected) => return,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        match event::poll(POLL) {
            Ok(false) => continue,
            Ok(true) => {}
            Err(_) => return,
        }
        let msg = match event::read() {
            Ok(Event::Key(e)) => Key::from_event(e).map(Msg::Key),
            Ok(Event::Paste(s)) => Some(Msg::Paste(s)),
            Ok(Event::FocusGained) => Some(Msg::Focus),
            Ok(Event::FocusLost) => Some(Msg::Blur),
            Ok(Event::Resize(width, height)) => Some(Msg::Size(width, height)),
            Ok(_) => None,
            Err(_) => return,
        };
        if let Some(msg) = msg
            && tx.send(msg).is_err()
        {
            return;
        }
    }
}

/// Whether a background color of 16-bit parts is dark: its HSL lightness is under one half.
pub(crate) fn is_dark(r: u16, g: u16, b: u16) -> bool {
    let max = u32::from(r.max(g).max(b));
    let min = u32::from(r.min(g).min(b));
    max + min < u32::from(u16::MAX)
}
