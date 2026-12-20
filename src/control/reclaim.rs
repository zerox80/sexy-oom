//! Reclaim memory through memory.reclaim.

use std::fs::OpenOptions;
use std::io;
use std::io::Write;
use std::path::Path;

#[derive(Default)]
pub struct Reclaimer {
    plain: bool,
    pub(super) disabled: bool,
}

impl Reclaimer {
    pub fn request(&mut self, path: &Path, bytes: u64) -> bool {
        if self.disabled {
            return false;
        }
        loop {
            let mut msg = bytes.to_string();
            if !self.plain {
                msg.push_str(" swappiness=133");
            }
            let result = OpenOptions::new()
                .write(true)
                .open(path)
                .and_then(|mut f| f.write_all(msg.as_bytes()));
            match result {
                Ok(()) => return true,
                Err(e) if !self.plain && e.kind() == io::ErrorKind::InvalidInput => {
                    self.plain = true;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return false,
                Err(e) => {
                    eprintln!("Extra reclaim disabled: {e}");
                    self.disabled = true;
                    return false;
                }
            }
        }
    }
}
