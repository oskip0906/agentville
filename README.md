# AgentVille 0.2.0

AgentVille is a native Rust desktop workspace for coordinating a small coding team. **Town** and **Operations** share residents, mail, work queues and controls. The desktop app starts offline, opens no network listener and uses no browser, webview, JavaScript or Node.js. The optional T3 Code companion runs separately.

## Open the app

- **macOS** — Open the disk image, drag AgentVille into Applications and open the app.
- **Windows** — Run `agentville.exe` from a directory you trust.
- **Linux** — Make the downloaded binary executable with `chmod +x agentville` and run `./agentville` from an X11 or Wayland desktop with OpenGL support. X11 also needs `libxkbcommon-x11.so.0`. On Debian or Ubuntu, install it with `sudo apt install libxkbcommon-x11-0`.

Choose a build for the correct CPU and OS. Local packaging produces an ad hoc signed macOS bundle and an unsigned Windows executable. Operating systems may restrict unverified downloads. Verify the source and follow your organization's software policy.

## Build and test

Install stable Rust with Cargo and a native C compiler for bundled SQLite. Use Xcode Command Line Tools on macOS, Visual Studio C++ Build Tools with the Windows SDK on Windows or a C toolchain and pkg-config on Linux. The GUI uses eframe, egui and Glow. SQLite is embedded.

```sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo run --locked
```

To build a local release, run the script for your OS from the repository root. All scripts use the locked dependencies and write to `dist/`.

| Host | Command | Output |
| --- | --- | --- |
| macOS | `./packaging/macos.sh` | `AgentVille.app`, `AgentVille.dmg` via hdiutil |
| Windows PowerShell | `.\packaging\windows.ps1` | `agentville.exe` |
| Linux | `./packaging/linux.sh` | `agentville` |

The macOS script builds for the host architecture. It does not notarize or publish anything. The scripts require no sign-in or paid services.

## First session

Select Ada's house, enter an objective and choose **Run now**. Switch to Operations to see the same task. A simulation lasts eight seconds and produces a local summary. It never runs a model, edits code or executes tools. **Steer** redirects an active simulation. **Queue** saves an item until you select **Start next**. Stop clears the queue. There are two turn slots across projects, at most one live. Unknown outcomes reserve their slot.

- **Project settings** creates additional towns and edits shared notes. Select a resident and expand **Edit agent** for role instructions, private notes, instance and model. Check Chief on a replacement to transfer the role atomically.
- **Mail** records local messages with human-selected sender labels and read receipts. **Town center** records invitations, busy participants and a human decision. **Office pods** supports two boards per town, up to three members each, with additional boards waiting in order. These actions never prompt a provider.
- Use Ctrl/Cmd+K to find residents. Use the arrow keys and Enter in Operations. Pause motion in the header. **Needs you** filters for blocked work, native requests and uncertain results. **Activity** shows recent events. Unsaved drafts stay in memory for this session, scoped to each project, resident or meeting. Runs use saved settings.

## Optional supervised T3 connection

Choose one transport when starting the app. Both use a running local T3 Code installation. All provider logins, account settings, approvals, questions, output and billing stay in T3. Use an isolated, trusted checkout and verify the project, account and tool permissions before each live confirmation. A live turn can incur charges.

The examples use a Unix shell from the binary directory. On macOS substitute the executable inside the app at `/Applications/AgentVille.app/Contents/MacOS/agentville`. On Windows use `agentville.exe` and a trusted native launcher for any private pipe. The optional `--probe` command explicitly requests discovery and prints project counts on console builds. Normal startup makes no T3 calls.

### Native MCP with model discovery, launch, Steer and Stop

This option requires an **existing, supervised T3 outside-agent grant** for the local environment. Use a trusted credential manager or launcher to pipe just the grant to the app's standard input and close the pipe. The example assumes the parent process has already opened that private pipe on descriptor 3. Substitute the verified local T3 port and exact registered workspace path. No shell variable, argument, browser form, application file or log should contain the grant.

```sh
AGENTVILLE_MCP_URL=http://127.0.0.1:3773/mcp ./agentville /path/to/registered/project <&3
```

Only a literal loopback HTTP endpoint ending in `/mcp` is supported. Confirm the local server and port belong to T3 before connecting. Use a dedicated machine or trusted single-user session. Avoid HTTP debug logging and process dumps. AgentVille never requests or refreshes a grant. Quit the app to discard its in-memory client. If access expires, review outstanding runs in T3. Restart with a valid grant, then reconnect using the same project roots. Without an existing grant, use the CLI or offline simulator.

1. Select **Project settings → Connect / discover**. Bind a native project matching one of the exact paths passed at startup. Search for models omitted from T3's short list. Expand the catalog to inspect instances, then choose an eligible instance and model under **Edit agent**.
2. Confirm **Run now** to launch a dedicated approval-required thread. Later runs use that resident's verified idle thread. Changing transport requires explicitly saving the resident again. AgentVille never silently switches transports or copies history between threads.
3. **Queue** stays local. **Steer** on an active run asks for confirmation and sends a native steer. T3 targets the thread, so a racing completion can start or queue another billable turn. A mismatched receipt is flagged for review. When idle, Steer prioritizes a local item.
4. **Stop run** and **Stop project** request interruption of known run IDs. A pending launch is interrupted once its receipt identifies the run. Acknowledgement alone does not prove completion. AgentVille checks the final state. If the result is unknown, inspect and stop any remaining work in T3 before reconciliation. A lost launch is looked up by its original request ID, never replayed. When no matching thread can be verified, the hold remains.

### Native CLI without an operator-supplied grant

1. Run T3 Code locally. Its CLI must be available as `t3` on a trusted PATH, using the same local T3 home. This transport uses T3’s own local authorization. It requires no supplied grant or custom command.
2. In a trusted, separately registered T3 project, dedicate a **top-level, approval-required** thread to a resident. Name it exactly `AgentVille Ada` for Ada, or substitute the resident's current name. Use a unique thread with appropriate history for each resident. Leave the thread idle, unsettled and free of pending work. Keep its settings and contents under your exclusive control. Use an isolated checkout for writes.
3. Launch with the registered project folder(s) you want to inspect. If omitted, discovery uses the current directory. Empty native projects have no thread metadata to bind.

   ```sh
   ./agentville --probe /path/to/registered/project
   ./agentville /path/to/registered/project /path/to/another/project
   ```

4. In **Project settings**, select **Connect / discover**, choose the native project and bind it. Edit the resident to select the dedicated thread's exact provider instance and model. Reconnect after restarting AgentVille or changing native settings. The list reflects configured supervised threads. T3 owns the full model catalog and determines actual entitlement.
5. Verify the account, thread, tools, cost and context before confirming each live run. The prompt includes the human task, role instructions, shared project notes and that resident's notes. T3 retains its own conversation history. A turn may incur charges. There is no automatic dispatch, retry, provider fallback or enforceable spend cap.
6. Read output, approve or deny tools, answer questions and interrupt live work **in T3**. AgentVille polls metadata. Live Steer puts a local item first for manual start. Stop fences unsent work and clears local queues. After possible delivery it marks the result unknown. Stop the native thread, inspect side effects and background work, then use **Reconcile**. This requires an idle matching thread and explicit human confirmation. Never infer rollback from a stopped turn.

### Boundaries

The CLI checks and subsequent send are separate operations. Concurrent use or changes in T3 can race them. A native send can queue behind a new turn or answer a newly pending question. Do not share the thread, change its mode or start work there during dispatch. A missing or unexpected receipt blocks further live work until reviewed. Approval-required is a native permission setting. It provides no OS sandbox. AgentVille cannot enforce native tool policy, kill descendants, inspect diffs, validate account entitlements or prove absence of side effects. Use the simulator if those guarantees are needed. See [compatibility and verification](COMPATIBILITY.md).

## Local data

Linux uses `~/.local/share/agentville`. macOS uses `~/Library/Application Support/agentville` and recognizes an existing Linux-style directory. Windows uses `%LOCALAPPDATA%\agentville`. Setting `XDG_DATA_HOME` selects its `agentville` subdirectory on any platform. Override with `AGENTVILLE_HOME` pointing to a dedicated owner-only directory outside repositories. Quit AgentVille before copying the entire directory for backup or restore. Only one process can own the SQLite store.

### Using a 0.1 workspace

Quit the previous server and back up the complete owner-only directory, including `town.sqlite`, any SQLite sidecars and `roles/`. AgentVille opens that schema directly. To try a copy, point `AGENTVILLE_HOME` at the copied directory before launch. Keep the original separate and avoid running both versions at once. Use a trusted local folder with private permissions (0700 directories and 0600 database on Unix, private user ACLs on Windows). Existing roles and IDs are preserved. Interrupted simulations stop. Possible native deliveries are held for review and never replayed. Browser-only unsaved fields were never stored in SQLite.

Each project has its own stable resident IDs, queues, memory, messages, meetings, boards and thread bindings. Project names are visible in the switcher. The inspector displays the current Markdown filename under `roles/`. Edit there or in the UI. UI edits create a new version. A running turn keeps its original prompt. Never put secrets in notes, tasks or role files. Basic paste checks cannot catch all credentials. Files and local state are plain text or SQLite, without encryption. Clearing a field changes future context. Older role versions, native history, outputs and backups can retain earlier content.

## Continuous integration

The GitHub Actions definition in [ci/test.yml](ci/test.yml) runs the test suite for pushes and pull requests targeting dev or main. It is inactive until a maintainer with workflow permission moves it to `.github/workflows/test.yml`. Run `cargo test --locked` locally in the meantime.
