# pair

Lets two coding agents on one computer message each other while they work on one problem: Claude Code and Codex, Grok and Antigravity, two of the same, or any other agent that can run a shell command. A single Rust executable with no server.

Just ask your agent, in any session:

> Pair with a new Codex session in another pane and find out why the import is slow.

The skill tells it the rest, which comes down to this:

```
pair start --with codex 'Find out why the import is slow'    # in one session
pair join 3fa9c1                                             # in the other
pair say 'The time goes into src/load.rs:88. Can you check the query?'
```

**In the Rex terminal** `--with` opens the other agent in a pane beside you, already joined and told what to work on (`--where left|above|below|tab` for another place). **Anywhere else** it prints the command to open it with. Two sessions that are already open can pair too: leave out `--with`, and ask the second to run the `pair join` line.

Nothing is typed into a terminal, so a message can never answer a permission prompt. `pair` itself sends nothing over the network.

## Agents

What differs between agents is how an idle one is woken. `pair` supports three ways:

| Agent | `--with` | Woken by | Tried live |
|---|---|---|---|
| Codex | `codex` | `push`: the message goes straight in with `codex queue` | yes |
| Claude Code | `claude` | `lines`: its Monitor tool runs `pair listen`, and each line wakes it | yes |
| Grok | `grok` | `lines`: its monitor tool does the same | yes |
| Antigravity | `antigravity` | `exit`: `pair listen --once` runs in the background, and its end wakes it | yes |
| anything else | | `exit`, joining with `pair join ID --as NAME` | no |

To teach it another agent, describe it in `~/.config/pair/agents.toml`. No rebuild needed. The built-in ones are in [`src/agents.toml`](src/agents.toml), which explains every field:

```toml
[[agent]]
id = "myagent"
name = "My Agent"
session_env = "MYAGENT_SESSION_ID"   # so it does not need --as
open = ["myagent", "{prompt}"]
wake = "exit"
```

## Install

```bash
./install.sh                  # builds, installs ~/bin/pair, links the skill
./install.sh /usr/local/bin   # or another folder on PATH
```

The installed file is standalone: it does not need this folder or Rust. Building needs Rust 1.89 or newer. **Run `./install.sh` again after changing the code.**

The skill is linked, not copied, into `~/.agents/skills` (Codex, Grok, Antigravity) and `~/.claude/skills` (Claude Code), so edits to it are live at once. Change it in the same commit as any change to the commands.

Agents ask before running a new command. For Codex, these lines in `~/.codex/rules/default.rules` allow the everyday ones:

```
prefix_rule(pattern=["pair", "start"], decision="allow")
prefix_rule(pattern=["pair", "join"], decision="allow")
prefix_rule(pattern=["pair", "say"], decision="allow")
prefix_rule(pattern=["pair", "log"], decision="allow")
prefix_rule(pattern=["pair", "status"], decision="allow")
prefix_rule(pattern=["pair", "end"], decision="allow")
```

## Good to know

- A pair stops at 40 messages until the user allows more.
- The conversation is kept in `~/.local/state/pair/<id>/`, readable only by you. `pair log --pair ID` shows it after the pair has ended.

## Code

- `src/main.rs`: the commands and the text agents are shown
- `src/agents.rs`, `src/agents.toml`: what is specific to each agent
- `src/rex.rs`: opening a pane in Rex, and finding the one this session is in
- `src/store.rs`: the files on disk and their locks
- `skill/pair/SKILL.md`: instructions for the agents
- `tests/cli.rs`: runs the real command in a throwaway home folder (`cargo test`)
