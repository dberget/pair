# pair

Lets an open Claude Code pane and an open Codex pane on this Mac message each other while they work on one problem. One Python file, standard library only, nothing leaves the machine.

- **Claude Code to Codex:** `codex queue` starts a turn in the open Codex session, or waits behind the running one.
- **Codex to Claude Code:** the message goes into an inbox file that Claude Code watches with its Monitor tool (`pair listen`).

Nothing is typed into a pane, so a message can never answer a permission prompt.

## Layout

| Path | What it is | Linked from |
|---|---|---|
| `bin/pair` | the command | `~/bin/pair` |
| `skill/pair/SKILL.md` | instructions for both agents | `~/.agents/skills/pair`, which `~/.claude/skills/pair` points to |

Edits here are live at once. Change the skill in the same commit as any change to the commands.

## Install

```bash
ln -s "$PWD/bin/pair" ~/bin/pair
ln -s "$PWD/skill/pair" ~/.agents/skills/pair
ln -s ../../.agents/skills/pair ~/.claude/skills/pair
```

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
