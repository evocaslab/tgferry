//! What a command is doing, on stderr: a terminal gets one count line rewritten in place, a file or a pipe gets plain
//! lines, spaced out. Stdout keeps the result alone.

use std::cell::RefCell;
use std::fmt::Arguments;
use std::io::Write;
use std::time::{Duration, Instant};

/// The shortest gap between two counts on a terminal.
const LIVE_EVERY: Duration = Duration::from_millis(250);
/// The shortest gap between two counts in a file or a pipe.
const PLAIN_EVERY: Duration = Duration::from_secs(5);

/// The progress output. Shared (`&self`): a transfer's waits and its counters write to it in turns.
pub struct Screen<'a> {
    state: RefCell<State<'a>>,
}

struct State<'a> {
    out: &'a mut dyn Write,
    live: bool,
    now: &'a dyn Fn() -> Instant,
    /// When the last line was written.
    shown: Instant,
    /// Characters of the rewritable line that is open on the terminal; 0 when none is.
    open: usize,
}

impl State<'_> {
    /// A lost progress line must not end a transfer.
    fn write(&mut self, text: Arguments<'_>) {
        if let Err(e) = self.out.write_fmt(text).and_then(|()| self.out.flush()) {
            tracing::debug!(error = %e, "the progress line could not be written");
        }
    }

    fn put(&mut self, text: Arguments<'_>, end_line: bool) {
        let text = text.to_string();
        let width = text.chars().count();
        // Spaces over what is left of a longer line.
        let pad = self.open.saturating_sub(width);
        let start = if self.open > 0 || !end_line { "\r" } else { "" };
        if end_line {
            self.write(format_args!("{start}{text}{:pad$}\n", ""));
            self.open = 0;
        } else {
            self.write(format_args!("{start}{text}{:pad$}", ""));
            self.open = width;
        }
        self.shown = (self.now)();
    }
}

impl<'a> Screen<'a> {
    /// `live`: `out` is a terminal. `now` is the clock that spaces the counts.
    pub fn new(out: &'a mut dyn Write, live: bool, now: &'a dyn Fn() -> Instant) -> Self {
        Self {
            state: RefCell::new(State {
                out,
                live,
                now,
                shown: now(),
                open: 0,
            }),
        }
    }

    /// Whether the output is a terminal.
    pub fn live(&self) -> bool {
        self.state.borrow().live
    }

    /// A line that stays (a step that starts or ends, a warning); it takes the place of an open count.
    pub fn line(&self, text: Arguments<'_>) {
        self.state.borrow_mut().put(text, true);
    }

    /// A growing count: dropped when the last line is too fresh. Says whether it was written.
    pub fn count(&self, text: Arguments<'_>) -> bool {
        let due = {
            let state = self.state.borrow();
            let every = if state.live { LIVE_EVERY } else { PLAIN_EVERY };
            (state.now)().saturating_duration_since(state.shown) >= every
        };
        if due {
            self.tick(text);
        }
        due
    }

    /// A count written now: rewritten in place on a terminal, a line of its own elsewhere.
    pub fn tick(&self, text: Arguments<'_>) {
        let mut state = self.state.borrow_mut();
        let end_line = !state.live;
        state.put(text, end_line);
    }

    /// End an open count line, so that what is printed next starts on its own line.
    pub fn close(&self) {
        let mut state = self.state.borrow_mut();
        if state.open > 0 {
            state.write(format_args!("\n"));
            state.open = 0;
        }
    }
}

impl std::fmt::Debug for Screen<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Screen").finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "progress_test.rs"]
mod tests;
