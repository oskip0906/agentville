# AgentVille 5.0.0

AgentVille is a native Rust desktop workspace for configuring teams around shared projects and objectives. **Town** and **Operations** show the same brief, team, progress, results and controls. Try team collaboration offline, opt into model-backed written work or repository coding teams, run a queue simulation or supervise coding turns through T3. The desktop app starts offline and opens no network listener. Town renders a bundled Three.js village inside the system webview. The rest of the interface and all project controls run in Rust. The optional T3 Code companion runs separately.

## Open the app

- **macOS** — Open the disk image, drag AgentVille into Applications and open the app.
- **Windows** — Run `agentville.exe` from a directory you trust. The 3D view uses the Microsoft Edge WebView2 Runtime.
- **Linux** — Make the downloaded binary executable with `chmod +x agentville` and run `./agentville` from an X11 or Wayland desktop with OpenGL support. The default build links GTK 3 and WebKitGTK 4.1. On Debian or Ubuntu, install the runtime libraries with `sudo apt install libwebkit2gtk-4.1-0 libxkbcommon-x11-0`. For 3D, AgentVille uses X11 or an available XWayland display. A Wayland-only desktop uses 2D.

Choose a build for the correct CPU and OS. Local packaging produces an ad hoc signed macOS bundle and an unsigned Windows executable. Operating systems may restrict unverified downloads. Verify the source and follow your organization's software policy.

## Explore Town

Select a resident, the meeting square, the office or the mailroom to open the native inspector. Use **Find in town** to locate a resident, drag to explore, and use the camera controls to rotate, zoom or reset. Search and status filters apply to Town and Operations. **Pause motion** leaves selections and controls available. Operations, minimized windows and native popups suspend the scene.

If the child view cannot start, WebGL is unavailable or the scene reports a failure, the illustrated 2D view takes over. Set `AGENTVILLE_2D=1` before launching to skip the webview. The default Linux executable still requires its linked libraries. For a binary without webview dependencies, build with `cargo build --release --locked --no-default-features`.

The app embeds `town3d/index.html` at compile time. No server, remote assets, Node.js or npm are needed to build or run AgentVille. The scene receives project and selection IDs, pause state, resident IDs, names, roles, statuses, venues and visibility, plus the latest mail ID and endpoints. Instructions, task text, messages, credentials and project files stay outside the scene. The only supported responses are readiness, failure and selection of a visible resident or venue.

## Build and test

Install stable Rust with Cargo and a native C compiler for bundled SQLite. Use Xcode Command Line Tools on macOS, Visual Studio C++ Build Tools with the Windows SDK on Windows or a C toolchain and pkg-config on Linux. On Debian or Ubuntu, install `libwebkit2gtk-4.1-dev`, `libgtk-3-dev` and `libxkbcommon-x11-0` for the default build. The GUI uses eframe, egui, Glow and Wry. SQLite is embedded. Windows packaging assumes MSVC, which links the WebView2 loader statically. For a Windows GNU build, place the matching architecture’s `WebView2Loader.dll` from the locked `webview2-com-sys` build output beside the executable.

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

## Start a team workflow

Open **Team workflow** in Town or Operations. Write a shared objective and context in your own words. Choose a mode, specify success criteria and select the residents who will do the work. The project’s one Chief is always included. Choose at least two teammates for collaboration or at least one for other modes. Use **Save brief and team** to create a revision. The header shows the saved objective in both views.

- **Scripted collaboration** runs a deterministic handoff exercise entirely offline. A successful verdict applies only to the exercise.
- **Codex collaboration** uses the selected local residents as identities for separate model turns. The team produces a written result from the supplied evidence. One confirmation authorizes a series of potentially billable turns on the displayed model. Saving a brief alone never starts a turn.
- **Repository team** uses Codex with ChatGPT sign-in to propose changes across a local Git project on macOS, Windows or Linux. You choose the checks and file locks. The team works from a saved commit.
- **Coding team · Python (Linux)** uses Codex with ChatGPT sign-in to propose changes to two programs in a local Git repository. Run explicit checks and review the diff before creating a local branch.
- **Supervised work** accepts free-text criteria for coding, research or other objectives. Select a resident and dispatch tasks directly. The saved brief is included in the live confirmation and prompt. You control each turn and verify the work. A provider reporting a finished turn cannot mark a project complete.
- **Offline queue simulation** uses two numeric criteria. The workflow tests a final backlog limit. To close the simulation project the Chief also requires the peak backlog to stay within a second limit. Only these targets are evaluated. The objective and context describe the scenario. Prose, role instructions and notes do not run as code or change the calculation. A simulation cannot establish that a real-world goal or coding task was accomplished.

### Try a handoff

1. Select **Team demo · scripted offline** with Ada, Kit and Rue. Set the objective to “Prepare a shift handoff”, supply “The orchard opens on Tuesday” as context and use “Name the owner and opening day” as criteria. Save the brief and select **Start offline demo**.
2. The Chief calls a meeting and sends mail. Kit sends Rue a private note, gets a linked reply and reads it. **Saved** means the message is stored locally. **Delivered** means the recipient's input included it in a turn that returned an accepted action. **Answered** means a linked reply was saved. The reply has its own delivery status.
3. Each required teammate contributes before the Chief records a decision. The pod splits the draft and checklist between different owners. With three residents the Chief also takes a task, leaving a separate reviewer. The integrator combines the artifacts. The first scripted check catches a missing owner. The Chief revises the assignments and asks for a fresh check. The sample result names Kit and carries the Tuesday opening day into the checklist handoff. The demo verifies a named owner, a context excerpt of up to 300 characters and a checklist excerpt of up to 600 characters. It does not evaluate arbitrary prose criteria.
4. For real written work, supply the facts needed to evaluate the criteria, select **Codex · ChatGPT sign-in** or **Codex · OpenAI API key** and save. Set **Turn limit** for this run, then use **Review Codex run & cost** to verify the provider, model, team, brief and exact limit before confirming. The Chief chooses the reviewer, tasks, owners and integrator. A failed check allows one replan. Only a passing review of the current result permits the Chief to close the project. A model verdict can be wrong. Inspect the result before using it.

### Try a repository team

Use a trusted local Git project that fits the [repository and sandbox limits](COMPATIBILITY.md#repository-teams). Set up [Codex with ChatGPT sign-in](#configure-optional-codex-collaboration). The local checks run offline. Model turns use the signed-in account.

**macOS and Windows** need Git, the native Codex CLI and Docker Desktop running Linux containers. On Windows install Git for Windows and use a local drive path such as `C:\Projects\math`. On macOS use a path such as `/Users/me/Projects/math`. Restart AgentVille after installing the tools.

**Linux** uses [bubblewrap and systemd](COMPATIBILITY.md#repository-teams) by default. Select **Use local Docker for checks** to use the same runner as the other desktops.

**Docker setup** — In Docker Desktop, install a trusted Linux image containing Python 3 and the tools and offline packages for your checks. For a standard-library Python project, search for the official Python image, select `3.13-slim` and pull it yourself. Enter `python:3.13-slim` in **Local image** and `python3 -m unittest discover` in **Checks**. Check that the output reports the expected number of tests. For Node or Rust use a prepared [offline check image](COMPATIBILITY.md#local-docker-checks). AgentVille never downloads an image. Saving runs an empty isolation probe and records the installed image ID. Review that ID before authorizing.

1. Open **Team workflow** in Town or Operations. For an existing brief, expand **Revise brief and team**. Choose **Repository team** and describe the objective, context and success criteria. Paste the absolute repository path or use **Choose folder** on Linux with Zenity. Saving selects all tracked files at `HEAD`, including subfolders. Commit any edits you want included first. Binary files and files over 256 KiB are opaque. Agents see their paths and sizes only. Offline checks read the original bytes and the new branch preserves the same Git objects.
2. In **Checks**, enter one to eight commands, one per line. For example, a Rust project with a committed lockfile and its dependencies available offline could use `cargo test --locked --offline`. Commands run directly with arguments. Each must exit with code 0. Shell pipelines, redirects and expected-output suffixes are unsupported.
3. Optionally add **File locks**. Each line can protect one file (`src/api.rs`) or a directory (`docs/`). A line such as `!tests/math.rs` requests permission to edit one default-protected file. Explicit locks win. AgentVille locks scripts named in check commands and protects common inline tests. Explicitly lock nonstandard tests, custom runners, indirect scripts and fixtures. **Locked files may still be shared with Codex.** Keep secrets out of the project, brief and checks.
4. With Docker, use an image that contains the dependencies. Keep all credentials out of the image and repository. With bubblewrap, under **Offline dependencies**, leave the options you want selected. Saving looks for stable Rust, the public crates.io cache, project `node_modules` and a compatible `.venv` or `venv` when relevant. Clear an option to exclude it. Use [advanced mappings](COMPATIBILITY.md#optional-dependency-mounts) for other locations. Install missing packages outside AgentVille first.
5. Choose the Chief and three or four local teammates for two or three owners and an independent reviewer. **Save brief and team** records the revision. Open **Review Codex run & cost** to check the commit, text and opaque file counts, tools, commands, read-only mounts, locks and turn limit (default 30). Only trust dependencies whose contents you are willing to share. Code can read them and send their contents to Codex through check output. AgentVille remembers trust for this project, repository folder and unchanged mappings across restarts. Each run still requires separate approval for Codex usage and charges. **Stop workflow** prevents further turns.
6. Inspect the integrated **Local checks**, exit codes and available output. If the commit includes opaque files, AgentVille withholds command output to prevent a check from exposing their contents. An individual candidate’s checks cover only that proposal. Expand **Review diff** and pay special attention to changed tests and configuration. Checks are only as good as the tests. Look for early exits, skipped tests, weakened assertions or hardcoded answers even when all checks pass. If eligible, choose **Apply to new branch**, review the diff again and confirm **Create local branch**. AgentVille leaves your checkout unchanged and never pushes or merges. To reject the result, confirm **Discard proposal**.

### Try a Python coding team on Linux

Use 64-bit GNU/Linux (x86_64 or aarch64) with a Debian-style layout, Git on PATH, `/usr/bin/python3` and `/usr/bin/bwrap` (bubblewrap). The host must support user and cgroup namespaces, seccomp and `close_range` with `CLOSE_RANGE_CLOEXEC`. Set up [Codex with ChatGPT sign-in](#configure-optional-codex-collaboration) and check the [sandbox and repository requirements](COMPATIBILITY.md#python-coding-teams). For Python on macOS or Windows, use [Repository team](#try-a-repository-team).

1. Choose a trusted, ordinary local Git repository. For this example, start with two committed programs named `double.py` and `triple.py` in its root. Each can initially contain just `print(0)`. AgentVille uses the version at `HEAD`. Each file must be standalone and at most 2,048 bytes.
2. In Town or Operations, open **Team workflow** and select **Coding team · Python (Linux)**. For an existing brief, open **Revise brief and team** first. Use “Fix double.py and triple.py” as the objective, “Each program receives one signed integer argument” as context and “Print twice or three times the input, respectively, with no other output” as the criteria.
3. Enter the absolute path to the repository, then `double.py` and `triple.py` in the filename fields. Paste these lines into **Checks**.

   ```text
   python3 double.py 5 => 10
   python3 triple.py -4 => -12
   ```

   Give at least one check per file and up to eight in total. Separate the command from its exact single line of expected standard output with a space, `=>`, then another space. A final newline is allowed. Checks run without a shell.
4. Select the local Chief and exactly three local teammates for two file owners and an independent reviewer. Choose **Save brief and team**. Expand **Repository, files & checks** to verify the saved commit and inputs. Keep the **30** turn default to allow one replan.
5. Use **Review Codex run & cost**. Authorization sends selected source, checks, outputs and team context to Codex and can consume quota. AgentVille stores work locally. Keep secrets out of the repository inputs and brief. **Stop workflow** ends further turns.
6. Inspect **Local checks**, including expected and actual output, and expand **Review diff**. Passing examples only establish the tested cases. If the proposal is eligible, **Apply to new branch** opens a separate confirmation. **Create local branch** records the proposal on a new local branch and shows its name. Your checkout stays unchanged. AgentVille never pushes or merges the branch. To reject a proposal, choose **Discard proposal** and confirm.

### Configure optional Codex collaboration

**Codex · ChatGPT sign-in** uses an existing ChatGPT session in the native Codex CLI **0.180.0** on your trusted PATH. Use the native `codex.exe` on Windows. A `.cmd` or PowerShell shim alone cannot launch this route. It uses **gpt-6-luna** and your account quota. No API key is needed. AgentVille checks the session only after you authorize a run. It never starts a login, asks for a token or switches providers. Codex manages its own session, including token renewal. A T3 connection alone does not enable this route.

This option requires the default ChatGPT backend and a compatible Codex configuration. Custom providers, MCP servers, hooks, managed settings and other overrides can block startup. AgentVille leaves your settings unchanged. [Check compatibility](COMPATIBILITY.md#collaboration-boundary) before choosing this route. Each authorized turn starts one ephemeral Codex session. Codex can make several internal requests during a turn. AgentVille sets no output token cap for this route. Open **Run details** to see verified input, cached input and output counts where available.

**Codex · OpenAI API key** keeps existing API briefs on the OpenAI Responses API. Use a trusted launcher to supply `OPENAI_API_KEY` and set `AGENTVILLE_CODEX_MODEL` to the exact supported Codex model ID for your account. Relaunch after changing those settings. Each turn makes at most one API request with up to 4,096 output tokens requested. Local configuration cannot verify entitlement or price.

Keep credentials out of commands, briefs, role files and saved notes. Both routes share one live slot across projects. Choose **1 to 30 turns** for each run. The default is **20** for written work and **30** for coding. Each turn has a 90-second deadline and the whole run has a **30-minute** deadline. There is no currency limit. Stop prevents future turns and cannot undo a request or its charges.

A Chief verdict needs at least the number of selected residents plus seven turns (10 for a team of three). Extra tasks, a replan or peer mail can take more. AgentVille warns when a verdict is impossible and keeps your chosen limit. You can authorize a short run to gather partial evidence. Town and Operations show turns used, the limit and turns remaining. Each dispatch counts immediately, even if the request fails or you stop it. At the limit, a final verdict still counts. Without one, the project stays open and you can inspect the saved evidence. Starting again requires fresh authorization.

Oversized packets, unavailable models, mismatched model IDs and invalid responses block the run. Try the offline demo without these settings.

### Review automatic memory

Open **Project settings → Facts and decisions** to inspect, edit, delete or add entries. Workflow turns save project facts and Chief decisions as well as resident-specific notes, with a run and turn reference. Entries marked `demo:` stay in the offline demo, including after an edit. Codex and the demo recall their own automatic entries and can both use relevant manual entries within the selected visibility. Automatic private entries expire after 30 days unless edited. Later turns retrieve relevant project and personal entries within a 600-token allowance, charged conservatively by serialized byte. The separate shared and personal notes used for supervised work stay unchanged. Deleting a memory removes it from future retrieval. Earlier run evidence, transmitted requests and backups can retain copies.

The demo has a separate limit of 500 active records. Manual and Codex entries share 500 slots. If automatic notes will not fit, the turn stops with **Memory full** and saves no partial result. Delete entries from the affected list before starting a new run.

### Try the lunch rush

1. Choose **Load queue example**. The café starts empty and can serve 5 people per ten-minute period. Arrivals are `4, 8, 2, 6, 3, 5`. Set the final backlog limit to **0** and the project peak limit to **3**. Keep Ada, Kit, Rue and Sol on the offline simulator.
2. Choose **Save brief and team**, review the revision and choose **Start queue simulation** once. The Chief divides the periods among the selected teammates. Each computes `max(0, previous backlog + arrivals − capacity)` and hands the remaining line to the next. No further input is needed.
3. Check the trace in **Team workflow**. Kit produces `[0, 3]`, Rue starts with 3 and produces `[0, 1]`, and Sol starts with 1 and produces `[0, 0]`. The Chief independently checks each period using cumulative net arrivals above the running minimum, including the initial zero. Final backlog 0 passes the workflow. Peak 3 also passes, so the simulation project is complete.

Under **Revise brief and team**, lower the peak limit to 2 and save again. The same workflow succeeds while the project stays open. Change capacity to 3 and the final backlog becomes 10, so the workflow fails. Use whole numbers from 0 to 1,000,000 and 1–120 comma-separated arrivals with at least one period per teammate. Blank required fields prevent saving. Malformed numeric data or incomplete handoffs block the workflow without a question.

### Runtime and controls

Unattended workflows require local residents. Return each selected resident to the simulator and remove any T3 thread binding before saving a collaboration brief. Choosing the workflow runtime leaves direct work settings unchanged. The queue simulator runs only its fixed calculation. Collaboration accepts structured actions. Only coding teams run the specified local checks and offer branch creation. Models cannot invoke tools directly or ask the user questions. The opening meeting asks for planning input before work starts. A resident who is blocked must give a short reason. See **Chief & team log** for reasons and validation errors.

A blocked step or invalid team record gets one correction turn within the authorized limit. A second block from a teammate during planning becomes a meeting concern. After assignment, a stalled step can use the same single Chief replan as a failed review. Rejected work is discarded. Permission requests, sandbox failures, questions to the user, timeouts and provider failures stop the run immediately.

The offline demo retains its 48-turn ceiling for teams of up to 32 residents. Both collaboration modes allow up to three optional private peer exchanges when the run has room for the extra turns. The model receives the brief, selected team, current role instructions, relevant memory and the evidence for each turn. Mail goes to its recipient. The user can inspect all run evidence locally. Private mail is excluded from automatic memory. Keep sensitive content out of all inputs, since residents can repeat information in shared output. Stop cancels further work and ignores late replies. Data already sent and charges already incurred cannot be recalled.

Each run pins the saved revision, selected resident IDs, roles, models and Chief. Review and save again after changing a selected role, provider or Chief. One workflow uses one of the two global turn slots. It reserves its team and advances even when you switch projects. Other residents remain available within capacity. **Stop workflow** preserves direct queues. **Take over** stops the workflow or reopens the project for manual work while retaining the original verdict. **Stop project** also stops direct work and clears queues. Stop before revising an active brief. A new revision starts open. Restarting the app stops interrupted workflows without replay. The latest run and five previous runs retain their briefs and evidence locally.

## Direct work

Select Ada, enter an objective and choose **Run now**. Switch to Operations to see the same task. A direct resident simulation lasts eight seconds and produces a local summary. It never runs a model, edits code or executes tools. **Steer** redirects an active simulation. **Queue** saves an item until you select **Start next**. Stop clears the queue. There are two turn slots across projects, at most one live. Unknown outcomes reserve their slot.

- **Project settings** creates additional towns and edits shared notes. Select a resident and expand **Edit agent** for role instructions, private notes, instance and model. Check Chief on a replacement to transfer the role atomically.
- Outside team workflows, **Mail** records local messages with human-selected sender labels and read receipts. **Town center** records invitations, busy participants and a human decision. **Office pods** supports two boards per town, up to three members each, with additional boards waiting in order. These actions never prompt a provider.
- Use Ctrl/Cmd+K to find residents. Use the arrow keys and Enter in Operations. Pause motion in the header. **Needs you** filters for blocked work, native requests and uncertain results. **Activity** shows recent events. Unsaved drafts stay in memory for this session, scoped to each project, resident or meeting. Runs use saved settings.

## Optional supervised T3 connection

For supervised work, choose one transport when starting the app. Both use a running local T3 Code installation. For those turns, provider logins, account settings, approvals, questions, output and billing stay in T3. Use an isolated, trusted checkout and verify the project, account and tool permissions before each live confirmation. A live turn can incur charges.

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
5. Verify the account, thread, tools, cost and context before confirming each live run. The prompt includes the human task, role instructions, saved project brief, shared project notes and that resident's notes. T3 retains its own conversation history. A turn may incur charges. There is no automatic dispatch, retry, provider fallback or enforceable spend cap.
6. Read output, approve or deny tools, answer questions and interrupt live work **in T3**. AgentVille polls metadata. Live Steer puts a local item first for manual start. Stop fences unsent work and clears local queues. After possible delivery it marks the result unknown. Stop the native thread, inspect side effects and background work, then use **Reconcile**. This requires an idle matching thread and explicit human confirmation. Never infer rollback from a stopped turn.

### Boundaries

The CLI checks and subsequent send are separate operations. Concurrent use or changes in T3 can race them. A native send can queue behind a new turn or answer a newly pending question. Do not share the thread, change its mode or start work there during dispatch. A missing or unexpected receipt blocks further live work until reviewed. Approval-required is a native permission setting. It provides no OS sandbox. AgentVille cannot enforce native tool policy, kill descendants, inspect diffs, validate account entitlements or prove absence of side effects. Use the simulator if those guarantees are needed. See [compatibility and verification](COMPATIBILITY.md).

## Local data

Linux uses `~/.local/share/agentville`. macOS uses `~/Library/Application Support/agentville` and recognizes an existing Linux-style directory. Windows uses `%LOCALAPPDATA%\agentville`. Setting `XDG_DATA_HOME` selects its `agentville` subdirectory on any platform. Override with `AGENTVILLE_HOME` pointing to a dedicated owner-only directory outside repositories. Quit AgentVille before copying the entire directory for backup or restore. Only one process can own the SQLite store.

### Using a 0.1 workspace

Quit the previous server and back up the complete owner-only directory, including `town.sqlite`, any SQLite sidecars and `roles/`. AgentVille opens that schema directly. To try a copy, point `AGENTVILLE_HOME` at the copied directory before launch. Keep the original separate and avoid running both versions at once. Use a trusted local folder with private permissions (0700 directories and 0600 database on Unix, private user ACLs on Windows). Existing roles and IDs are preserved. Older projects open without a team brief. Direct controls still work before saving one. Interrupted simulations stop. Possible native deliveries are held for review and never replayed. Browser-only unsaved fields were never stored in SQLite.

Each project has its own stable resident IDs, queues, memory, messages, meetings, boards and thread bindings. Project names are visible in the switcher. The inspector displays the current Markdown filename under `roles/`. Edit there or in the UI. UI edits create a new version. A running turn keeps its original prompt. Never put secrets in briefs, notes, tasks or role files. Basic paste checks cannot catch all credentials. Files and local state are plain text or SQLite, without encryption. Clearing a field changes future context. Older role versions, native history, outputs and backups can retain earlier content.

## Continuous integration

The GitHub Actions definition in [ci/test.yml](ci/test.yml) runs the test suite for pushes and pull requests targeting dev or main. It is inactive until a maintainer with workflow permission moves it to `.github/workflows/test.yml`. Run `cargo test --locked` locally in the meantime.
