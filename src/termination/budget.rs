//! How closely actions may follow each other.

use super::limits::{GAP, GAP_CRITICAL, MAX_ACTIONS, WINDOW};
use std::collections::VecDeque;
use std::time::Duration;

#[derive(Default)]
pub struct Budget {
    last: Option<Duration>,
    /// The last action taken before the line.
    led: Option<Duration>,
    /// Actions without a visible culprit. Only these are capped per minute.
    guesses: VecDeque<Duration>,
}

impl Budget {
    /// Has the gap since the last action passed?
    pub(super) fn rested(&self, now: Duration, critical: bool) -> bool {
        let gap = if critical { GAP_CRITICAL } else { GAP };
        !self.last.is_some_and(|t| now.saturating_sub(t) < gap)
    }

    /// Just before the line: only with a gap to every action before it.
    pub(super) fn may_lead(&self, now: Duration) -> bool {
        self.rested(now, false) && !self.led.is_some_and(|t| now.saturating_sub(t) < GAP)
    }

    /// An action before the line. It does not delay an action at the line:
    /// if RAM keeps falling afterwards, it was not enough.
    pub(super) fn lead(&mut self, now: Duration, guess: bool) {
        self.led = Some(now);
        if guess {
            self.guesses.push_back(now);
        }
    }

    /// Without a visible culprit an action can hit a bystander. So there are only
    /// a few of those per minute. Against a known culprit there is no such cap,
    /// otherwise RAM would fill up in the middle of acting.
    pub(super) fn may_guess(&mut self, now: Duration) -> bool {
        while self
            .guesses
            .front()
            .is_some_and(|t| now.saturating_sub(*t) >= WINDOW)
        {
            self.guesses.pop_front();
        }
        self.guesses.len() < MAX_ACTIONS
    }

    pub(super) fn sent(&mut self, now: Duration, guess: bool) {
        self.last = Some(now);
        if guess {
            self.guesses.push_back(now);
        }
    }

    #[cfg(test)]
    pub(super) const fn unused(&self) -> bool {
        self.last.is_none() && self.led.is_none()
    }
}
