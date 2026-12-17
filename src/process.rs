//! The running programs, to find out where this command was started from.

use std::process::Command;

pub struct Process {
    pub pid: String,
    parent: String,
    /// It runs in a terminal, not in the background.
    pub terminal: bool,
    pub program: String,
}

/// Every process, or none if they may not be listed (as in a sandbox).
pub fn all() -> Vec<Process> {
    let Ok(o) = Command::new("ps").args(["-axo", "pid=,ppid=,tty=,comm="]).output() else {
        return vec![];
    };
    let parse = |line: &str| {
        let mut words = line.split_whitespace().map(String::from);
        let (pid, parent, tty) = (words.next()?, words.next()?, words.next()?);
        let path = words.collect::<Vec<_>>().join(" ");
        let program = path.rsplit('/').next().unwrap_or_default().to_string();
        Some(Process { pid, parent, terminal: !tty.starts_with(['?', '-']), program })
    };
    String::from_utf8_lossy(&o.stdout).lines().filter_map(parse).collect()
}

/// This process, the one that started it, and so on.
pub fn ancestry(all: &[Process]) -> Vec<&Process> {
    let find = |pid: &str| all.iter().find(|p| p.pid == pid && p.pid != "1");
    let first = find(&std::process::id().to_string());
    std::iter::successors(first, |p| find(&p.parent)).take(64).collect()
}
