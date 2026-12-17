//! Runs the real command in a throwaway HOME, with stand-ins for `codex` and
//! `rex` that record what they were asked to do, and for `ps` and `lsof`. Set PAIR_BIN to check another build.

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
const CODEX: &[(&str, &str)] = &[("CODEX_THREAD_ID", "thread-1"), ("REX_BLOCK", "block:stale")];
const GROK: &[(&str, &str)] = &[("GROK_SESSION_ID", "grok-1"), ("REX_BLOCK", "block:g")];
const AGY: &[(&str, &str)] = &[("ANTIGRAVITY_CONVERSATION_ID", "agy-1"), ("REX_BLOCK", "block:v")];
const PLAIN: &[(&str, &str)] = &[];

impl World {
    fn new() -> World {
        static N: AtomicU32 = AtomicU32::new(0);
        let name = format!("pair-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        let home = std::env::temp_dir().join(name);
        fs::create_dir_all(home.join("bin")).unwrap();
        let w = World { home };
        w.script("codex", r#"[ -e "$HOME/codex-fails" ] && { echo "no such thread" >&2; exit 1; }
printf '%s\n' "$@" >> "$HOME/codex-calls""#);
        w.script("rex", r#"if [ "$1" = block ]; then
  [ -e "$HOME/pane-closed" ] && { echo "Error: block target not found" >&2; exit 3; }
  [ -e "$HOME/rex-down" ] && { echo "Error: cannot connect" >&2; exit 1; }
  echo '{}'; exit 0
fi
[ -e "$HOME/rex-down" ] && { echo "Error: cannot connect" >&2; exit 1; }
printf '<%s>' "$@" >> "$HOME/rex-calls"
echo '{"block_ids":["block:new"]}'"#);
        // This process has a terminal, as in an ordinary pane.
        w.script("ps", r#"echo "$PPID 1 ttys001 /x/pair""#);
        w
    }

    /// An agent whose commands come from a background process, with these
    /// panes of its own: block and folder.
    fn background(&self, panes: &[(&str, &str)]) {
        let (mut list, mut env, mut cwd) = (String::new(), String::new(), String::new());
        for (i, (block, folder)) in panes.iter().enumerate() {
            let pid = 90000010 + i;
            list += &format!("echo '{pid} 1 ttys00{i} /y/codex'\n");
            env += &format!("[ \"$5\" = {pid} ] && echo 'codex --x REX_BLOCK={block} HOME=/h'\n");
            cwd += &format!("[ \"$3\" = {pid} ] && printf 'p{pid}\\nfcwd\\nn%s\\n' '{folder}'\n");
        }
        self.script("ps", &format!(
            "if [ \"$1\" = eww ]; then\n{env}exit 0\nfi\necho \"$PPID 90000001 ?? /x/pair\"\necho '90000001 1 ?? /x/codex'\necho '90000002 1 ttys009 /x/other'\n{list}"
        ));
        self.script("lsof", &format!("{cwd}exit 0"));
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

    /// A pair `a` started and `b` joined.
    fn pair(&self, a: &[(&str, &str)], b: &[(&str, &str)]) -> String {
        let id = started(&self.ok(a, &["start", "Fix", "it"]));
        self.ok(b, &["join", &id]);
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
fn messages_go_both_ways() {
    let w = World::new();
    let out = w.ok(CLAUDE, &["start", "Fix", "it"]);
    let id = started(&out);
    assert!(out.contains(&format!("ask the agent to run: pair join {id}\n")));
    assert!(out.contains(&format!("Start the Monitor tool: command `pair listen --pair {id}`, timeout_ms 1800000")));
    assert!(out.contains("finished, sum up for the user."));
    assert_eq!((mode(&w.state()), mode(&w.state().join(&id))), (0o700, 0o700));
    w.fails(CLAUDE, &["start", "again"], &format!("this session is already in pair {id}; run `pair end` first"));
    w.fails(CLAUDE, &["join", &id], "you started that pair; the other session joins it");
    w.fails(CLAUDE, &["say", "hi"], "nobody has joined yet; you will be told when someone has. Nothing was sent");

    let out = w.ok(CODEX, &["join", &id]);
    assert!(out.contains("You are paired with Claude Code,"));
    assert!(out.contains("finished, Claude Code sums up for the user."));
    assert!(out.ends_with("The task, as Claude Code gave it:\nFix it\n"));

    assert_eq!(w.ok(CLAUDE, &["say", "look at", "a.rs"]), "Sent to Codex (1 of 40).\n");
    assert_eq!(w.read("codex-calls"), "queue\n--thread=thread-1\n--message=[pair: from Claude Code] look at a.rs\n");

    let long = format!("naïve “quotes” $HOME `x` {{session}}\n{}", "wörd ".repeat(100));
    fs::write(w.home.join("msg.txt"), &long).unwrap();
    assert_eq!(
        w.ok(CODEX, &["say", "--file", "msg.txt"]),
        "Sent to Claude Code (2 of 40). Claude Code is not listening right now; it gets this when it next listens.\n"
    );
    assert_eq!(w.ok(CODEX, &["log", "2"]).lines().skip(1).collect::<Vec<_>>().join("\n").trim(), long.trim());
    assert_eq!(w.ok(CLAUDE, &["log", "-n", "1"]), w.ok(CLAUDE, &["log", "2"]));
    assert!(w.ok(CLAUDE, &["log"]).contains(" · Claude Code\nlook at a.rs\n"));
    assert_eq!(
        w.ok(CLAUDE, &["status"]).lines().skip(1).collect::<Vec<_>>(),
        ["Claude Code (you): joined, not listening", "Codex: joined, messages go straight in"]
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
    assert_eq!(w.ok(CLAUDE, &["listen", "--pair", &id]), "[pair] ended\n");
    // The log is still there after the end, by ID, from anywhere.
    assert!(w.ok(PLAIN, &["log", "--pair", &id, "1"]).contains("look at a.rs"));
    w.fails(CODEX, &["join", &id], "that pair has ended");
}

#[test]
fn start_opens_the_partner_beside_this_rex_pane() {
    let w = World::new();
    let out = w.ok(CLAUDE, &["start", "--with", "grok", "Fix it"]);
    let id = started(&out);
    assert!(out.starts_with(&format!("Pair {id} created. Grok is opening in a new pane.\n\nStart the Monitor tool")));
    let calls = w.read("rex-calls");
    assert!(calls.starts_with("<split><-b><block:a><--split><right><--focus=false><-c><"), "{calls}");
    assert!(calls.ends_with(&format!("<--label><Grok (pair)><--json><--><grok><You are being paired with Claude Code, in another session on this computer. Run this command first: pair join {id}>")), "{calls}");
    w.ok(GROK, &["join", &id]);
    w.ok(CLAUDE, &["say", "hi"]);
    w.ok(CLAUDE, &["end"]);
    let out = w.ok(CLAUDE, &["start", "--where", "below", "--beside", "block:x", "--with", "codex"]);
    assert!(out.contains("Codex is opening in a new pane."));
    assert!(w.read("rex-calls").contains("<split><-b><block:x><--split><below>"));
    w.ok(CLAUDE, &["end"]);
    assert!(w.ok(CLAUDE, &["start", "--with", "codex", "--where", "tab"]).contains("in a new tab."));
    assert!(w.read("rex-calls").contains("<run><-s><block:a><--focus=false>"));
}

#[test]
fn start_says_how_to_open_the_partner_without_rex() {
    let w = World::new();
    let shown = |out: &str| {
        let id = started(out);
        assert!(out.contains(&format!("\n  grok 'You are being paired with Claude Code, in another session on this computer. Run this command first: pair join {id}'\n")), "{out}");
    };
    let outside = &[("CLAUDE_CODE_SESSION_ID", "claude-1")];
    let out = w.ok(outside, &["start", "--with", "grok", "Fix it"]);
    assert!(out.contains("created. To open Grok in it, the user can run this in another terminal"), "{out}");
    shown(&out);
    w.ok(outside, &["end"]);
    shown(&w.ok(CLAUDE, &["start", "--with", "grok", "--where", "none"]));
    w.ok(CLAUDE, &["end"]);
    assert_eq!(w.read("rex-calls"), "");
    fs::write(w.home.join("rex-down"), "").unwrap();
    let out = w.ok(CLAUDE, &["start", "--with", "grok"]);
    assert!(out.contains("No pane could be opened (Error: cannot connect). To open Grok"), "{out}");
    shown(&out);

    w.fails(CODEX, &["start", "--with", "nope"], "no agent `nope`. Known: codex, antigravity, grok, claude. Add others in ~/.config/pair/agents.toml");
    w.fails(CODEX, &["start", "--wat", "x"], "unknown option --wat");
    w.fails(CODEX, &["start", "--with", "grok", "--where", "up"], "--where is right, left, above, below, tab or none, not up");
}

#[test]
fn finds_the_pane_of_an_agent_that_runs_in_the_background() {
    let w = World::new();
    let here = fs::canonicalize(&w.home).unwrap();
    let here = here.to_str().unwrap();
    w.background(&[("block:other", "/elsewhere"), ("block:mine", here)]);
    w.ok(CODEX, &["start", "--with", "claude"]);
    assert!(w.read("rex-calls").starts_with("<split><-b><block:mine>"));
    w.ok(CODEX, &["end"]);

    // The only one will do, wherever the command was run from.
    w.background(&[("block:only", "/elsewhere")]);
    w.ok(CODEX, &["start", "--with", "claude"]);
    assert!(w.read("rex-calls").contains("<split><-b><block:only>"));
    w.ok(CODEX, &["end"]);

    w.background(&[("block:a", here), ("block:b", here), ("block:c", "/elsewhere")]);
    w.fails(CODEX, &["start", "--with", "claude"], &format!("more than one Rex pane could be this session. Add --beside BLOCK with the right one; ask the user if you cannot tell:\n  block:a  {here}\n  block:b  {here}"));
    w.fails(CODEX, &["status"], "this session is not in a pair (pair start, or pair join ID)");

    // A partner opened for someone else is not the one asking.
    w.background(&[("block:new", here), ("block:last", here)]);
    w.ok(GROK, &["start", "--with", "codex", "--beside", "block:g"]);
    w.ok(CODEX, &["start", "--with", "claude"]);
    assert!(w.read("rex-calls").contains("<split><-b><block:last>"));
    w.ok(CODEX, &["end"]);

    w.background(&[]);
    assert!(w.ok(CODEX, &["start", "--with", "claude"]).contains("the user can run this in another terminal"));
}

#[test]
fn a_partner_messages_are_pushed_to_can_start() {
    let w = World::new();
    let out = w.ok(CODEX, &["start", "Fix it"]);
    assert!(out.contains("Its messages arrive here as new messages"));
    let id = started(&out);
    w.fails(CODEX, &["say", "hi"], "nobody has joined yet; you will be told when someone has. Nothing was sent");
    w.ok(CLAUDE, &["join", &id]);
    assert_eq!(w.read("codex-calls"), "queue\n--thread=thread-1\n--message=[pair] Claude Code joined the pair and is ready.\n");
    w.ok(CLAUDE, &["say", "hi"]);
    assert!(w.read("codex-calls").ends_with("--message=[pair: from Claude Code] hi\n"));
    w.fails(CODEX, &["listen"], "nothing to listen for: Claude Code's messages start a new turn here by themselves, once this one has ended. End your turn to get them");

    // A turn is not spent on the news when the partner already has a task.
    w.ok(CODEX, &["end"]);
    fs::remove_file(w.home.join("codex-calls")).unwrap();
    w.pair(CODEX, CLAUDE);
    assert_eq!(w.read("codex-calls"), "");
}

#[test]
fn an_agent_woken_when_a_command_ends() {
    let w = World::new();
    let id = started(&w.ok(GROK, &["start"]));
    let out = w.ok(AGY, &["join", &id]);
    assert!(out.contains(&format!("Start `pair listen --once --pair {id}` in the background with run_command")));
    assert!(out.ends_with("No task yet: Grok will send it. Once you are set up, end your turn.\n"));

    assert_eq!(w.ok(AGY, &["listen", "--once", "--timeout", "1"]), "[pair] nothing yet\n");
    let waiting = w.command(AGY, &["listen", "--once"]).stdout(Stdio::piped()).spawn().unwrap();
    while !w.ok(GROK, &["status"]).contains("Antigravity: joined, listening") {}
    assert_eq!(w.ok(GROK, &["say", "two\nlines"]), "Sent to Antigravity (1 of 40).\n");
    assert_eq!(
        String::from_utf8(waiting.wait_with_output().unwrap().stdout).unwrap(),
        "[pair: from Grok, message 1]\ntwo\nlines\n\n[pair] To hear from Grok again, run: pair listen --once\n"
    );
    assert!(w.ok(GROK, &["status"]).contains("Antigravity: joined, not listening"));
}

#[test]
fn two_of_the_same_agent() {
    let w = World::new();
    let other = &[("CLAUDE_CODE_SESSION_ID", "claude-9"), ("REX_BLOCK", "block:z")];
    let id = w.pair(CLAUDE, other);
    assert!(w.ok(other, &["say", "from two"]).starts_with("Sent to Claude Code (1 of 40)."));
    assert!(w.ok(CLAUDE, &["say", "from one"]).starts_with("Sent to Claude Code 2 (2 of 40)."));
    w.ok(CLAUDE, &["end"]);
    let heard = w.ok(CLAUDE, &["listen", &id]);
    assert!(heard.contains("[pair: from Claude Code 2, message 1] from two\n") && !heard.contains("from one"));
    let heard = w.ok(other, &["listen", &id]);
    assert!(heard.contains("[pair: from Claude Code, message 2] from one\n") && !heard.contains("from two"));
}

#[test]
fn an_agent_pair_has_never_heard_of() {
    let w = World::new();
    let id = started(&w.ok(CLAUDE, &["start"]));
    let out = w.ok(PLAIN, &["join", &id, "--as", "kimi"]);
    assert!(out.contains(&format!("Run `pair listen --once --pair {id} --as kimi`")), "{out}");
    assert!(out.contains(&format!("Send with: pair say --pair {id} --as kimi 'TEXT'")), "{out}");
    w.ok(PLAIN, &["say", "--pair", &id, "--as", "kimi", "use", "--as", "here"]);
    assert!(w.ok(CLAUDE, &["log"]).contains(" · kimi\nuse --as here\n"));
    w.ok(CLAUDE, &["say", "hello"]);
    let heard = w.ok(PLAIN, &["listen", "--once", "--pair", &id, "--as", "kimi"]);
    assert!(heard.starts_with("[pair: from Claude Code, message 2]\nhello\n"));
    assert!(heard.ends_with(&format!("run: pair listen --once --pair {id} --as kimi\n")));
    w.fails(PLAIN, &["say", "hi"], "run this from an agent's session. If you are an agent pair does not recognise, add --as NAME to every command");
    w.fails(PLAIN, &["status", "--as", "a/b"], "agent `a/b`: the id may only have letters, digits, - and _");
    w.fails(PLAIN, &["status", "--as", "codex"], "this is not a Codex session: it has no session ID");
}

#[test]
fn agents_can_be_added_and_replaced() {
    let w = World::new();
    let config = w.home.join(".config/pair");
    fs::create_dir_all(&config).unwrap();
    fs::write(config.join("agents.toml"), r#"
[[agent]]
id = "pi"
name = "Pi"
session_env = "PI_SESSION"
open = ["pi", "--say", "{prompt}"]
wake = "push"
push = ["codex", "{session}", "{message}"]

[[agent]]
id = "grok"
name = "My Grok"
session_env = "GROK_SESSION_ID"
wake = "lines"
"#).unwrap();
    w.pair(CLAUDE, &[("PI_SESSION", "pi-1")]);
    assert_eq!(w.ok(CLAUDE, &["say", "hi"]), "Sent to Pi (1 of 40).\n");
    assert_eq!(w.read("codex-calls"), "pi-1\n[pair: from Claude Code] hi\n");
    let list = w.ok(GROK, &["agents"]);
    assert!(list.contains("My Grok") && list.contains("(you)") && list.contains("Antigravity"), "{list}");
    fs::write(config.join("agents.toml"), "[[agent]]\nid = \"x\"\nname = \"X\"\nwake = \"push\"\n").unwrap();
    w.fails(GROK, &["agents"], "agent `x`: wake = \"push\" also needs push and session_env");
}

#[test]
fn a_failed_send_is_not_counted() {
    let w = World::new();
    w.pair(CLAUDE, CODEX);
    fs::write(w.home.join("codex-fails"), "").unwrap();
    w.fails(CLAUDE, &["say", "hi"], "Codex could not be reached, nothing was sent: no such thread");
    fs::remove_file(w.home.join("codex-fails")).unwrap();
    assert_eq!(w.ok(CLAUDE, &["log"]), "");
    assert_eq!(w.ok(CLAUDE, &["say", "hi"]), "Sent to Codex (1 of 40).\n");
}

#[test]
fn a_closed_pane_is_noticed() {
    let w = World::new();
    let id = started(&w.ok(CLAUDE, &["start", "--with", "codex"]));
    w.ok(CODEX, &["join", &id]);
    fs::write(w.home.join("rex-down"), "").unwrap(); // proves nothing
    w.ok(CLAUDE, &["say", "hi"]);
    fs::write(w.home.join("pane-closed"), "").unwrap();
    w.fails(CLAUDE, &["say", "hi"], "Codex's session is closed. Nothing was sent");
    assert!(w.ok(CLAUDE, &["status"]).contains("Codex: session closed\n"));
    w.ok(CODEX, &["say", "hi"]);
}

#[test]
fn the_limit_holds_until_the_starter_raises_it() {
    let w = World::new();
    w.pair(CLAUDE, CODEX);
    assert_eq!(w.ok(CLAUDE, &["more", "1"]), "limit is now 1\n");
    w.ok(CODEX, &["say", "one"]);
    let stop = "1 messages reached. Stop, sum up for the user and ask whether to go on (then: pair more)";
    w.fails(CODEX, &["say", "two"], stop);
    w.fails(CODEX, &["more"], "ask the user; Claude Code or the user raises the limit");
    assert_eq!(w.ok(CLAUDE, &["more"]), "limit is now 41\n");
}

#[test]
fn sessions_are_matched_to_their_pair() {
    let w = World::new();
    let id = w.pair(CLAUDE, GROK);
    // After /clear the session ID changes but the pane does not.
    let cleared = &[("CLAUDE_CODE_SESSION_ID", "claude-2"), ("REX_BLOCK", "block:a")];
    assert!(w.ok(cleared, &["status"]).starts_with(&format!("pair {id} in ")));
    w.ok(&[("GROK_SESSION_ID", "grok-2"), ("REX_BLOCK", "block:g")], &["join", &id]);
    // Another agent in the same pane is not the same session.
    let later = &[("ANTIGRAVITY_CONVERSATION_ID", "agy-2"), ("REX_BLOCK", "block:a")];
    w.fails(later, &["status"], "this session is not in a pair (pair start, or pair join ID)");
    let stranger = &[("CLAUDE_CODE_SESSION_ID", "claude-3"), ("REX_BLOCK", "block:z")];
    w.fails(stranger, &["say", "--pair", &id, "hi"], &format!("this session is not in pair {id}"));
    w.fails(CODEX, &["join", &id], "another session already joined that pair");
    let other = started(&w.ok(stranger, &["start"]));
    w.fails(CLAUDE, &["join", &other], &format!("this session is already in pair {id}; run `pair end` first"));
    // Codex's shells can carry another pane's ID, so it never counts for Codex.
    w.ok(CODEX, &["join", &other]);
    let same_block = &[("CODEX_THREAD_ID", "thread-2"), ("REX_BLOCK", "block:stale")];
    w.fails(same_block, &["status"], "this session is not in a pair (pair start, or pair join ID)");
    w.fails(AGY, &["join"], "which pair? pair join ID");
    w.fails(AGY, &["join", "../../x"], "bad pair id");
    w.fails(AGY, &["join", "abc123"], "no pair abc123");
    w.fails(CODEX, &["say", "  "], "nothing to send");
}

#[test]
fn the_innermost_agent_wins() {
    let w = World::new();
    // Claude Code started from Codex's shell has both variables.
    let both = &[("CODEX_THREAD_ID", "thread-1"), ("CLAUDE_CODE_SESSION_ID", "claude-1")];
    let me = std::process::id();
    let ps = |nearest: &str| {
        w.script("ps", &format!(
            "echo \"$PPID 90000000 ?? /x/pair\"; echo \"90000000 90000001 ?? /bin/{nearest}\"; echo \"90000001 {me} ?? /bin/other\""
        ));
        w.ok(both, &["agents"])
    };
    assert!(ps("claude").lines().any(|l| l.starts_with("claude") && l.ends_with("(you)")));
    assert!(ps("codex").lines().any(|l| l.starts_with("codex") && l.ends_with("(you)")));
}

#[test]
fn logs_from_before_0_3_still_open() {
    let w = World::new();
    let dir = w.state().join("2520e9");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("meta.json"), r#"{"id":"2520e9","created":1.5,"cwd":"/x","task":"","claude_session":"claude-1","claude_block":null,"codex_thread":null,"codex_block":null,"sent":1,"limit":40,"ended":false}"#).unwrap();
    fs::write(dir.join("log.jsonl"), "{\"n\": 1, \"t\": \"10:00:00\", \"from\": \"claude\", \"text\": \"caf\\u00e9\"}\n").unwrap();
    assert_eq!(w.ok(PLAIN, &["log", "--pair", "2520e9"]), "--- 1 · 10:00:00 · Claude Code\ncafé\n\n");
    w.pair(CLAUDE, CODEX);
}

#[test]
fn nothing_is_lost_when_many_arrive_at_once() {
    let w = World::new();
    let id = w.pair(CLAUDE, CODEX);
    let listener = w.command(CLAUDE, &["listen", &id]).stdout(Stdio::piped()).spawn().unwrap();
    while !w.ok(CLAUDE, &["status"]).contains("(you): joined, listening") {}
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
    let (bare, bad) = (w.run(PLAIN, &[]), w.run(PLAIN, &["nope"]));
    assert_eq!((bare.code, bad.code), (0, 2));
    assert!(bare.out.starts_with("pair: let two coding agents"));
    assert_eq!(bare.out, bad.out);
}
