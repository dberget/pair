# pair

Lets an open Claude Code pane and an open Codex pane on this Mac message each other while they work on one problem. A single Rust executable; nothing leaves the machine.

- **Claude Code to Codex:** `codex queue` starts a turn in the open Codex session, or waits behind the running one.
- **Codex to Claude Code:** the message goes into an inbox file that Claude Code watches with its Monitor tool (`pair listen`).

Nothing is typed into a pane, so a message can never answer a permission prompt.

## Install

```bash
./install.sh            # builds, installs ~/bin/pair, links the skill
./install.sh /usr/local/bin   # or another folder on PATH
```

The installed file is standalone: it does not need this folder or Rust. Building needs Rust 1.89 or newer. **Run `./install.sh` again after changing the code.**

The skill is linked, not copied (`~/.agents/skills/pair` for Codex, `~/.claude/skills/pair` for Claude Code), so edits to it are live at once. Change it in the same commit as any change to the commands.

To let Codex run it without asking, add to `~/.codex/rules/default.rules`:

```
prefix_rule(pattern=["pair", "join"], decision="allow")
prefix_rule(pattern=["pair", "say"], decision="allow")
prefix_rule(pattern=["pair", "log"], decision="allow")
prefix_rule(pattern=["pair", "status"], decision="allow")
prefix_rule(pattern=["pair", "end"], decision="allow")
```

Needs `codex` with the `queue` command, and `rex` for opening the Codex pane (`pair start --no-open` works without it).

## Use

Tell Claude Code "pair with Codex on ...". Run `pair` alone for the commands.

Each pair keeps its state in `~/.local/state/pair/<id>/`: `meta.json` (who is in it, message count and limit), `log.jsonl` (the conversation), `inbox` and `cursor` (what Claude Code has yet to read). A pair stops at 40 messages until Neil allows more.

## Code

- `src/main.rs`: the commands and the text each agent is shown
- `src/store.rs`: the files on disk and their locks
- `skill/pair/SKILL.md`: instructions for both agents
- `tests/cli.rs`: runs the real command with stand-ins for `codex` and `rex`

`cargo test` runs the tests; `PAIR_BIN=/path/to/pair cargo test --test cli` runs them against another build. Version 0.1 was a Python script (first commit); 0.2 reads and writes the same files.
