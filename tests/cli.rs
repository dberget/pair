//! Runs the real command in a throwaway HOME, with stand-ins for `codex` and
//! `rex` that record what they were asked to do. Set PAIR_BIN to run the same
//! checks against another build.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

struct World {
    home: PathBuf,
}

#[derive(Debug)]
struct Out {
    code: i32,
    out: String,
    err: String,
}

const CLAUDE: &[(&str, &str)] = &[("CLAUDE_CODE_SESSION_ID", "claude-1"), ("REX_BLOCK", "block:a")];
const CODEX: &[(&str, &str)] = &[("CODEX_THREAD_ID", "thread-1")];

impl World {
    fn new() -> World {
        static N: AtomicU32 = AtomicU32::new(0);
        let name = format!("pair-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        let home = std::env::temp_dir().join(name);
        fs::create_dir_all(home.join("bin")).unwrap();
        let w = World { home };
        w.script("codex", r#"[ -e "$HOME/codex-fails" ] && { echo "no such thread" >&2; exit 1; }
printf '%s\n' "$@" >> "$HOME/codex-calls""#);
        w.script("rex", r#"printf '%s\n' "$@" >> "$HOME/rex-calls"
case "$1" in
  split) echo '{"block_ids":["block:b"]}' ;;
  block) [ -e "$HOME/pane-closed" ] && { echo "block not found" >&2; exit 1; }; echo '{}' ;;
esac"#);
        w
    }

    fn script(&self, name: &str, body: &str) {
        let path = self.home.join("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn command(&self, who: &[(&str, &str)], args: &[&str]) -> Command {
        let bin = std::env::var("PAIR_BIN").unwrap_or(env!("CARGO_BIN_EXE_pair").into());
        let mut c = Command::new(bin);
        c.args(args)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", format!("{}:/opt/homebrew/bin:/usr/bin:/bin", self.home.join("bin").display()))
            .envs(who.iter().copied())
            .current_dir(&self.home)
            .stdin(Stdio::null());
        c
    }

    fn run(&self, who: &[(&str, &str)], args: &[&str]) -> Out {
        let o = self.command(who, args).output().unwrap();
        Out {
            code: o.status.code().unwrap_or(-1),
            out: String::from_utf8(o.stdout).unwrap(),
            err: String::from_utf8(o.stderr).unwrap(),
        }
    }

    fn ok(&self, who: &[(&str, &str)], args: &[&str]) -> String {
        let o = self.run(who, args);
        assert_eq!(o.code, 0, "{args:?}: {o:?}");
        o.out
    }

    fn fails(&self, who: &[(&str, &str)], args: &[&str], message: &str) {
        let o = self.run(who, args);
        assert_eq!(o.code, 1, "{args:?}: {o:?}");
        assert_eq!(o.err.trim(), format!("pair: {message}"));
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.home.join(file)).unwrap_or_default()
    }

    fn state(&self) -> PathBuf {
        self.home.join(".local/state/pair")
    }

    /// A pair that Codex has joined.
    fn joined(&self) -> String {
        let id = started(&self.ok(CLAUDE, &["start", "--no-open", "Fix", "it"]));
        self.ok(CODEX, &["join", &id]);
        id
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.home);
    }
}

fn started(out: &str) -> String {
    out.strip_prefix("Pair ").unwrap().split(' ').next().unwrap().to_string()
}

fn mode(p: &Path) -> u32 {
    fs::metadata(p).unwrap().permissions().mode() & 0o777
}

#[test]
fn start_opens_codex_beside_claude() {
    let w = World::new();
    let out = w.ok(CLAUDE, &["start", "Fix the bug"]);
    let id = started(&out);
    assert!(out.starts_with(&format!("Pair {id} created. Codex is opening beside you.\n")));
    assert!(out.contains(&format!("command `pair listen {id}`, timeout_ms 1800000")));
    assert!(out.contains("You are paired with Codex,"));
    let calls = w.read("rex-calls");
    assert!(calls.starts_with("split\n-b\nblock:a\n--split=right\n--focus=false\n-c\n"), "{calls}");
    assert!(calls.ends_with(&format!("--\ncodex\nYou are being paired with Claude Code, in the pane beside you. Run this command first: pair join {id}\n")));
    assert!(w.read(&format!(".local/state/pair/{id}/meta.json")).contains("\"codex_block\": \"block:b\""));
    assert_eq!((mode(&w.state()), mode(&w.state().join(&id))), (0o700, 0o700));
    w.fails(CLAUDE, &["start", "again"], &format!("this session is already in pair {id}; run `pair end` first"));
}

#[test]
fn messages_go_both_ways() {
    let w = World::new();
    let out = w.ok(CLAUDE, &["start", "--no-open", "Fix", "it"]);
    let id = started(&out);
    assert!(out.contains(&format!("In the Codex pane, ask it to run: pair join {id}")));
    w.fails(CLAUDE, &["say", "hi"], "Codex has not joined yet; a notification will say when it has");

    let out = w.ok(CODEX, &["join", &id]);
    assert!(out.contains("You are paired with Claude Code,"));
    assert!(out.ends_with("The task, as Claude Code gave it:\nFix it\n"));

    assert_eq!(w.ok(CLAUDE, &["say", "look at", "a.rs"]), "Sent to Codex (1 of 40).\n");
    assert_eq!(w.read("codex-calls"), "queue\n--thread=thread-1\n--message=[pair: from Claude Code] look at a.rs\n");

    let long = format!("naïve “quotes” $HOME `x`\n{}", "wörd ".repeat(100));
    fs::write(w.home.join("msg.txt"), &long).unwrap();
    assert_eq!(
        w.ok(CODEX, &["say", "--file", "msg.txt"]),
        "Sent to Claude Code (2 of 40). Claude Code is not listening right now; it gets this when its watch restarts.\n"
    );
    assert_eq!(w.ok(CODEX, &["log", "2"]).lines().skip(1).collect::<Vec<_>>().join("\n").trim(), long.trim());
    assert_eq!(w.ok(CLAUDE, &["log", "-n", "1"]), w.ok(CLAUDE, &["log", "2"]));
    assert!(w.ok(CLAUDE, &["log"]).contains(" · Claude Code\nlook at a.rs\n"));
    assert_eq!(
        w.ok(CLAUDE, &["status"]).lines().skip(1).collect::<Vec<_>>(),
        ["Codex: joined", "Claude Code: not listening"]
    );

    w.ok(CLAUDE, &["end"]);
    let heard = w.ok(CLAUDE, &["listen", &id]);
    let heard: Vec<&str> = heard.lines().collect();
    assert_eq!(heard.len(), 3, "{heard:?}");
    assert_eq!(heard[0], "[pair] Codex joined the pair and is ready.");
    let cut: String = long.trim().chars().take(380).collect();
    let cut = cut.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(heard[1], format!("[pair: from Codex, message 2] {cut} ... [cut; read it all with: pair log 2 --pair {id}]"));
    assert_eq!(heard[2], "[pair] ended");
    // Read once: a restarted watch does not repeat them.
    assert_eq!(w.ok(CLAUDE, &["listen", &id]), "[pair] ended\n");
    // The log is still there after the end, by ID.
    assert!(w.ok(CLAUDE, &["log", "--pair", &id, "1"]).contains("look at a.rs"));
    w.fails(CODEX, &["join", &id], "that pair has ended");
}

#[test]
fn a_failed_send_is_not_counted() {
    let w = World::new();
    w.joined();
    fs::write(w.home.join("codex-fails"), "").unwrap();
    w.fails(CLAUDE, &["say", "hi"], "codex queue failed, nothing was sent: no such thread");
    fs::remove_file(w.home.join("codex-fails")).unwrap();
    assert_eq!(w.ok(CLAUDE, &["log"]), "");
    assert_eq!(w.ok(CLAUDE, &["say", "hi"]), "Sent to Codex (1 of 40).\n");
}

#[test]
fn a_closed_pane_is_noticed() {
    let w = World::new();
    let id = started(&w.ok(CLAUDE, &["start"]));
    assert!(w.ok(CODEX, &["join", &id]).ends_with("No task yet: Claude Code will send it. End your turn now.\n"));
    fs::write(w.home.join("pane-closed"), "").unwrap();
    w.fails(CLAUDE, &["say", "hi"], "the Codex pane is closed. Nothing was sent");
    assert!(w.ok(CLAUDE, &["status"]).contains("Codex: joined, pane closed\n"));
}

#[test]
fn the_limit_holds_until_claude_raises_it() {
    let w = World::new();
    w.joined();
    assert_eq!(w.ok(CLAUDE, &["more", "1"]), "limit is now 1\n");
    w.ok(CODEX, &["say", "one"]);
    let stop = "1 messages reached. Stop, sum up for Neil and ask whether to go on (then: pair more)";
    w.fails(CODEX, &["say", "two"], stop);
    w.fails(CODEX, &["more"], "ask Neil; Claude Code or Neil raises the limit");
    assert_eq!(w.ok(CLAUDE, &["more"]), "limit is now 41\n");
}

#[test]
fn sessions_are_matched_to_their_pair() {
    let w = World::new();
    let id = w.joined();
    // After /clear the session ID changes but the pane does not.
    let cleared = &[("CLAUDE_CODE_SESSION_ID", "claude-2"), ("REX_BLOCK", "block:a")];
    assert!(w.ok(cleared, &["status"]).starts_with(&format!("pair {id} in ")));
    let stranger = &[("CLAUDE_CODE_SESSION_ID", "claude-3"), ("REX_BLOCK", "block:z")];
    w.fails(stranger, &["say", "hi"], "this session is not in a pair (Claude: pair start; Codex: pair join ID)");
    w.fails(&[("CODEX_THREAD_ID", "thread-2")], &["join", &id], "another Codex session already joined that pair");
    let other = started(&w.ok(stranger, &["start", "--no-open"]));
    w.fails(CODEX, &["join", &other], &format!("this session is already in pair {id}; run `pair end` first"));
    // Codex wins when a shell has both IDs.
    let both = &[("CODEX_THREAD_ID", "thread-1"), ("CLAUDE_CODE_SESSION_ID", "claude-1")];
    w.fails(both, &["start"], "start is run by Claude Code");
    w.fails(&[], &["say", "hi"], "run this from a Claude Code or Codex session");
    w.fails(CODEX, &["join"], "which pair? pair join ID");
    w.fails(CODEX, &["join", "../../x"], "bad pair id");
    w.fails(CODEX, &["join", "abc123"], "no pair abc123");
    w.fails(CODEX, &["say", "  "], "nothing to send");
}

#[test]
fn nothing_is_lost_when_many_arrive_at_once() {
    let w = World::new();
    let id = w.joined();
    let listener = w.command(CLAUDE, &["listen", &id]).stdout(Stdio::piped()).spawn().unwrap();
    while !w.ok(CLAUDE, &["status"]).contains("Claude Code: listening") {}
    w.fails(CLAUDE, &["listen", &id], "already listening to this pair");
    thread::scope(|s| {
        for i in 0..20 {
            let w = &w;
            s.spawn(move || {
                let out = w.ok(CODEX, &["say", &format!("msg-{i}-")]);
                assert!(out.ends_with("of 40).\n"), "{out}");
            });
        }
    });
    w.ok(CLAUDE, &["end"]);
    let heard = String::from_utf8(listener.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!(heard.lines().count(), 22, "{heard}");
    for i in 0..20 {
        assert_eq!(heard.matches(&format!("msg-{i}-")).count(), 1);
        assert!(heard.contains(&format!("message {}]", i + 1)));
    }
}

#[test]
fn help() {
    let w = World::new();
    let (bare, bad) = (w.run(&[], &[]), w.run(&[], &["nope"]));
    assert_eq!((bare.code, bad.code), (0, 2));
    assert!(bare.out.starts_with("pair: let a Claude Code pane"));
    assert_eq!(bare.out, bad.out);
}
