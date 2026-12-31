# AgentDig

Every Claude Code and Codex session on your computer in one window: browse, search, read and resume
them, and keep the ones Claude Code would delete.

![A conversation open in AgentDig, next to the list of sessions](docs/conversation.png)

**Windows only for now.** AgentDig is an independent project. It is not affiliated with, endorsed by or
supported by Anthropic or OpenAI; Claude and Codex are named only to say what it works with.

## What it does

- **One list** of all sessions, newest first, with title, time and folder. Group them by project, tag
  or date.
- **Search** in everything that was said, and filter by date, git branch or changed file.
- **Read** conversations with formatted replies, highlighted code and collapsible tool calls. File edits
  are shown as diffs, and the conversations of Claude Code's subagents open from where they were started.
- **Keyboard shortcuts** for all of that; press `?` to see them.
- **Files:** for any file an agent edited, see which conversation each line came from, what you had asked
  for, and every recorded edit. Recover earlier versions as separate copies. You can add this to
  Explorer's right-click menu.
- **Resume** a session in a new terminal window.
- **Hand over** to a new session of either tool, with a note on what was done and what comes next.
- **Agent access.** If you turn it on, Claude Code and Codex can search the earlier sessions you choose
  while they work: ask "how did we fix this before?".
- **Archive.** Claude Code deletes old conversations, after 30 days by default. AgentDig keeps
  compressed copies, which you can read, search and restore.
- **Favourites, tags, notes** and your own titles.
- **Export** one conversation or all of them as HTML or Markdown.
- **Usage:** prompts and tokens per day, project and model.

![Usage per day, tool and project](docs/usage.png)

## Install

Download the installer from the [latest release](../../releases/latest) and run it. It isn't signed
yet, so Windows SmartScreen may warn you: choose **More info**, then **Run anyway**. You can also
[build it yourself](CONTRIBUTING.md). If Microsoft's WebView2 runtime is missing, which is rare, the
installer downloads it.

## Your data

- **Everything stays on your computer.** AgentDig has no account, telemetry or update check, and makes
  no network requests. Remote images in conversations are not loaded.
- **Session files are only read.** The one exception is restoring an archived session, which puts its
  files back when you ask for it and never replaces an existing file.
- **AgentDig's own files** are in `~/.agentdig`: the archive, your labels, handover notes and
  settings. They are kept when you uninstall. Delete that folder to remove them.
- **Agent access is off** until you choose what agents may see and connect them. They can only read. What
  they look up goes to the provider of the tool they run in. The choice limits what AgentDig gives them,
  not which files they can open themselves. Disconnect the tools before you uninstall AgentDig.
- **Nothing is encrypted.** The archive contains whatever is in your conversations, which can include code
  and passwords. Keep it out of shared folders.
- **Likely passwords and keys are left out** of handovers, of what agents look up and, unless you choose
  otherwise, of exports. They are recognized by format and by names such as `password`, so some can be
  missed. Check an export before you share it.
- **An entry in Explorer's right-click menu**, only if you turn it on under **Files**. It is one registry
  key for your user account, and uninstalling removes it.
- **A daily scheduled task** updates the archive in the background, only if you say yes when AgentDig
  first asks. You can change that under **Archive**.

## Limits

- Conversations Claude Code deleted before AgentDig saw them can't be recovered. Only their prompts are
  shown.
- "Changed files" and "Files" cover edits made with the tools' own edit commands, not by hand or by shell
  commands. Lines that no recorded edit wrote are left unmarked, and ≈ marks a likely match.
- Earlier versions marked "Exact" were written or saved as a whole. "Rebuilt" ones are worked out from
  recorded edits and can miss changes made in between.
- Search, agent access, changed files and exports don't cover what subagents did. Files and usage do.
- The session files are not a documented format, so an update of either tool can break parts of AgentDig.
  Please report it if you see that.

## Settings

| Variable | Meaning | Default |
|---|---|---|
| `CLAUDE_CONFIG_DIR` | Claude Code's folder | `~/.claude` |
| `CODEX_HOME` | Codex's folder | `~/.codex` |
| `AGENTDIG_HOME` | AgentDig's folder | `~/.agentdig` |

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). To report a security problem, see [SECURITY.md](SECURITY.md).

## Licence

[MIT](LICENSE). The installer includes [third-party software](THIRD-PARTY-NOTICES.txt) under its own
licences.
