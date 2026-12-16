//! How long each step of a slow recording action took (Stop, a mute), written to the log
//! when the action ends: `recording timing: stop 812 ms (finish 140, join 610, ...)`.

use std::time::Instant;

/// The steps of one action, timed one after the other; logged when dropped.
pub struct Timing {
    what: &'static str,
    start: Instant,
    last: Instant,
    steps: Vec<(&'static str, u128)>,
}

impl Timing {
    pub fn new(what: &'static str) -> Self {
        let now = Instant::now();
        Self {
            what,
            start: now,
            last: now,
            steps: Vec::new(),
        }
    }

    /// The step that just ended: the time since the last one.
    pub fn step(&mut self, name: &'static str) {
        let now = Instant::now();
        self.steps.push((name, now.duration_since(self.last).as_millis()));
        self.last = now;
    }

    /// The line it logs.
    pub fn line(&self) -> String {
        let steps: Vec<String> = self.steps.iter().map(|(n, ms)| format!("{n} {ms}")).collect();
        format!(
            "recording timing: {} {} ms ({})",
            self.what,
            self.start.elapsed().as_millis(),
            steps.join(", ")
        )
    }
}

impl Drop for Timing {
    fn drop(&mut self) {
        eprintln!("{}", self.line());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_names_the_action_and_each_step() {
        let mut t = Timing::new("stop");
        t.step("finish");
        t.step("join");
        let line = t.line();
        assert!(line.starts_with("recording timing: stop "), "{line}");
        assert!(line.contains("(finish 0, join 0)"), "{line}");
    }
}
