# Contributing

Bug reports and pull requests are welcome. For a larger change, please open an issue first.

**Never include real session files, or screenshots of real conversations.** They can contain code,
paths and passwords. Use the demo data below instead.

## Set up

You need Windows, [Node.js](https://nodejs.org) 24, [Rust](https://rustup.rs) and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/).

    npm install
    npm run tauri dev      # run in development
    npm run tauri build    # build the app and installer

## Try it with demo data

    node scripts/demo-data.mjs C:\agentdig-demo

This creates invented sessions and prints three environment variables. Set them before starting
AgentDig and it uses only the demo sessions.

The daily task is the exception: Windows has one for all copies of AgentDig. Changing it under
**Archive** in the demo also changes it for your installed copy. The same goes for the entry in
Explorer's right-click menu.

## Check your change

    npx tsc                # types
    npm test               # interface tests
    npm run notices        # after changing dependencies

And from `src-tauri`:

    cargo test
    cargo run --example list          # print the sessions the app would show
    cargo run --example transcripts   # check that every conversation can be read
    cargo run --release --example export -- <folder> [html]   # export everything

The examples read your own sessions, so don't paste their output into an issue.

## Layout

- `src-tauri/src/session.rs`: the `Session` shape shared with the UI (mirrored in `src/api.ts`)
- `src-tauri/src/transcript.rs`: the shape of a conversation, also mirrored there
- `src-tauri/src/diff.rs`: what an edit changed
- `src-tauri/src/file_story.rs`, `blame.rs`: every edit to a file, and which one each line came from
- `src-tauri/src/versions.rs`: earlier versions of a file
- `src-tauri/src/explorer.rs`: the entry in Explorer's right-click menu
- `src-tauri/src/settings.rs`: what the user chose
- `src-tauri/src/sources/`: one module per tool, each implementing `SessionSource`
- `src-tauri/src/archive.rs`, `schedule.rs`: the archive and its daily task
- `src-tauri/src/launch.rs`: opens a terminal to resume or start a session
- `src-tauri/src/handover.rs`: notes for a new session that continues an old one
- `src-tauri/src/mcp.rs`, `recall.rs`, `access.rs`: the server agents use (`agentdig --mcp`), its tools and
  what the user lets them see
- `src-tauri/src/redact.rs`: leaves likely passwords and keys out of what leaves AgentDig
- `src-tauri/src/search.rs`: full-text search, in memory
- `src-tauri/src/labels.rs`: favourites, titles, tags and notes
- `src-tauri/src/usage.rs`: prompts and tokens per session, day and model
- `src-tauri/src/export.rs`: Markdown and HTML files
- `src/`: React UI; `filters.ts` and `grouping.ts` hold the filters and "Group by" choices

The app icon is drawn in `src-tauri/icons/icon.svg`; `npx tauri icon` makes the other sizes from it.

## Rules to keep

- Never write to a tool's own files, except to restore a session the user chose.
- Never change a file that agents edited. Earlier versions are saved as copies.
- Treat conversations as untrusted: they must not be able to run code or load anything.
- Make no network requests.
- Give agents only what `access.rs` allows, checked on every call, and nothing that changes anything.

## Support another tool

Add a module in `src-tauri/src/sources/` and register it in `Registry::default`. The UI picks up its
filter button and label automatically; give it a label and chart colour in `src/styles.css`
(`.source-<id>` and `.fill-<id>`).

## Release

1. Set the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`.
2. Push a tag such as `v0.10.0`. GitHub builds the installer and creates a draft release.
3. Try the installer, write the release notes and publish the draft.
