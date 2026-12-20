//! Stall times caused by memory pressure (PSI).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Psi {
    pub some: f64,
    pub full: f64,
}

impl Psi {
    pub fn parse(raw: &str) -> Option<Self> {
        let value = |key: &str| {
            let line = raw
                .lines()
                .find(|line| line.split_whitespace().next() == Some(key))?;
            let n = line
                .split_whitespace()
                .find_map(|s| s.strip_prefix("avg10="))?
                .parse::<f64>()
                .ok()?;
            (0.0..=100.0).contains(&n).then_some(n)
        };
        Some(Self {
            some: value("some")?,
            full: value("full")?,
        })
    }
    pub fn busy(self) -> bool {
        self.some >= 10.0 || self.full >= 2.0
    }
}
