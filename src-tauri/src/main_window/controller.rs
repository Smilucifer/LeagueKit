//! Only user input establishes order. A tray registration result and its
//! deadline may finish an existing request, but cannot create a new intent.
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

const CLOSE_TIMEOUT: Duration = Duration::from_millis(120);

#[derive(Clone, Copy, Debug)]
pub(super) enum Input {
    Startup,
    Close(u64),
    Restore(u64),
    // Windows itself will perform the minimize, maximize or restore operation.
    System(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Effect {
    Ignore,
    Pass,
    Show,
    Probe { ticket: usize, deadline: Instant },
    Hide,
    Minimize,
}

#[derive(Clone, Copy)]
struct Pending {
    ticket: usize,
    deadline: Instant,
}

#[derive(Default)]
pub(super) struct Controller {
    shown: bool,
    last_input: Option<u64>,
    serial: usize,
    pending: Option<Pending>,
}

impl Controller {
    pub(super) fn startup_failed(&mut self) {
        // A user command may have re-entered during show(). Never undo it.
        if self.last_input.is_none() {
            self.shown = false;
        }
    }

    pub(super) fn apply(&mut self, input: Input, now: Instant) -> Effect {
        let tick = match input {
            Input::Startup => {
                if self.shown || self.last_input.is_some() {
                    return Effect::Ignore;
                }
                self.shown = true;
                return Effect::Show;
            }
            Input::Restore(t) | Input::Close(t) | Input::System(t) => t,
        };

        // A delayed Shell click can arrive after a newer close. Equal timestamps
        // keep the main HWND's delivery order (Windows ticks have coarse resolution).
        if self.last_input.is_some_and(|last| tick < last) {
            return Effect::Ignore;
        }
        self.last_input = Some(tick);
        if let Input::Close(_) = input {
            if let Some(pending) = self.pending {
                if now < pending.deadline {
                    return Effect::Ignore;
                }
                self.pending = None;
                return Effect::Minimize;
            }
            self.serial = self.serial.wrapping_add(1).max(1);
            let ticket = self.serial;
            let deadline = now + CLOSE_TIMEOUT;
            self.pending = Some(Pending { ticket, deadline });
            return Effect::Probe { ticket, deadline };
        }

        self.pending = None;
        if matches!(input, Input::Restore(_)) {
            Effect::Show
        } else {
            Effect::Pass
        }
    }

    pub(super) fn finish(&mut self, ticket: usize, registered: bool, now: Instant) -> Effect {
        let Some(pending) = self.pending.filter(|p| p.ticket == ticket) else {
            return Effect::Ignore;
        };
        self.pending = None;
        if registered && now < pending.deadline {
            Effect::Hide
        } else {
            Effect::Minimize
        }
    }
}
