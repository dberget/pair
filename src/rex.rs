//! Opening the partner in a pane of the Rex terminal, when this session is in
//! one. Everything here is optional: `pair` works the same without Rex.

use std::process::{Command, Output};

use serde_json::Value;

use crate::{Result, env, process};

pub const PLACES: [&str; 5] = ["right", "left", "above", "below", "tab"];

fn run(program: &str, args: &[&str]) -> Result<Output> {
    Command::new(program).args(args).output().map_err(|e| format!("could not run {program}: {e}"))
}

/// True only when Rex says the pane is gone; an unreachable Rex is not proof.
pub fn gone(block: &str) -> bool {
    run("rex", &["block", "inspect", block, "--json"]).is_ok_and(|o| {
        !o.status.success() && String::from_utf8_lossy(&o.stderr).contains("not found")
    })
}

/// Open a command next to a pane without taking the focus. Returns the new pane.
pub fn open(command: &[String], beside: &str, place: &str, cwd: &str, label: &str) -> Result<String> {
    // A pane's ID also names the session it is in, which is what a tab needs.
    let mut args = match place {
        "tab" => vec!["run", "-s", beside],
        _ => vec!["split", "-b", beside, "--split", place],
    };
    args.extend(["--focus=false", "-c", cwd, "--label", label, "--json", "--"]);
    args.extend(command.iter().map(String::as_str));
    let o = run("rex", &args)?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
    }
    let made: Value = serde_json::from_slice(&o.stdout).unwrap_or_default();
    made["block_ids"][0].as_str().map(String::from).ok_or_else(|| "Rex did not say which pane it opened".into())
}

/// The pane this session is in, or None outside Rex.
///
/// Usually `REX_BLOCK` says. But an agent may run its commands from a background
/// process shared by all its panes (Codex does), which has the variable of
/// whichever pane started it. The agent's program in the pane itself has the
/// right one, so then look for that: same program, with a terminal, same folder.
/// `taken` are panes known to hold some other session.
pub fn own_pane(cwd: &str, taken: &[String]) -> Result<Option<String>> {
    let all = process::all();
    let ancestry = process::ancestry(&all);
    let background = match ancestry.last() {
        Some(p) if !ancestry.iter().any(|p| p.terminal) => p,
        _ => return Ok(env("REX_BLOCK")),
    };
    let mut panes: Vec<(String, String)> = all
        .iter()
        .filter(|p| p.terminal && p.program == background.program)
        .filter_map(|p| Some((block_of(&p.pid)?, folder_of(&p.pid).unwrap_or_default())))
        .filter(|(block, _)| !taken.contains(block))
        .collect();
    if panes.iter().any(|(_, folder)| folder == cwd) {
        panes.retain(|(_, folder)| folder == cwd);
    }
    panes.sort();
    panes.dedup_by(|a, b| a.0 == b.0);
    if panes.len() > 1 {
        let list: Vec<_> = panes.iter().map(|(b, f)| format!("  {b}  {f}")).collect();
        return Err(format!(
            "more than one Rex pane could be this session. Add --beside BLOCK with the right one; \
             ask the user if you cannot tell:\n{}",
            list.join("\n")
        ));
    }
    Ok(panes.pop().map(|(block, _)| block))
}

/// `REX_BLOCK` as another of the user's processes has it.
fn block_of(pid: &str) -> Option<String> {
    let o = run("ps", &["eww", "-o", "command=", "-p", pid]).ok()?;
    let text = String::from_utf8_lossy(&o.stdout);
    text.split_whitespace().rev().find_map(|w| w.strip_prefix("REX_BLOCK=")).map(String::from)
}

fn folder_of(pid: &str) -> Option<String> {
    let o = run("lsof", &["-a", "-p", pid, "-d", "cwd", "-Fn"]).ok()?;
    let text = String::from_utf8_lossy(&o.stdout);
    text.lines().find_map(|l| l.strip_prefix('n')).map(String::from)
}
