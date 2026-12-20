//! Bring notices of the system service to the own desktop.

use super::guard::Guard;
use crate::metrics::Kernel;
use std::fs;

/// Shows notices of the system service on the own desktop. Whatever was already
/// there at start counts as read.
pub struct Relay {
    seen: Option<String>,
}

impl Relay {
    pub fn new(k: &Kernel) -> Self {
        Self {
            seen: fs::read_to_string(Guard::dir(k).join("notice")).ok(),
        }
    }
    pub fn poll(&mut self, k: &Kernel) -> Option<String> {
        let now = fs::read_to_string(Guard::dir(k).join("notice")).ok()?;
        if self.seen.as_deref() == Some(now.as_str()) {
            return None;
        }
        let text = now.split_once(' ').map(|(_, text)| {
            text.trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(300)
                .collect::<String>()
        });
        self.seen = Some(now);
        text.filter(|t| !t.is_empty())
    }
}
