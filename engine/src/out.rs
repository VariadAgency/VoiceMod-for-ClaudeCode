//! Output: protocol lines for the plugin (--machine) or sentences for people.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};

static MACHINE: AtomicBool = AtomicBool::new(false);

pub fn set_machine(on: bool) {
    MACHINE.store(on, Ordering::Relaxed);
}

/// Prints the protocol line in machine mode (always one line), else the sentence.
pub fn say(machine: &str, human: &str) {
    let line = if MACHINE.load(Ordering::Relaxed) {
        machine.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        human.to_string()
    };
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{line}");
    let _ = stdout.flush();
}
