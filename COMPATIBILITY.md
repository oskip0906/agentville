# Runtime compatibility

## Desktop packages

| Package | Desktop requirements and fallback |
| --- | --- |
| Linux x86-64 | A compatible glibc desktop, X11 or Wayland, keyboard libraries and working graphics drivers. The Debian package declares GTK and WebKit dependencies. The AppImage and portable tarball include both desktop builds. The portable launcher probes the WebKitGTK 4.1 and GTK 3 build, then uses the bundled GTK-free executable if the probe fails. The 3D child view uses X11 or XWayland. |
| Windows x64 | Use the per-user installer or extract the entire ZIP. Local installers are unsigned and may be blocked by system policy. An installed WebView2 runtime enables 3D. The GNU build ships its loader DLL and the MSVC build links the loader. The app can render in 2D when creating the WebView fails. |
| macOS Intel and Apple silicon | The DMG contains a universal app using the system WebView. Local builds use an ad hoc signature. System policy may block an unsigned or unnotarized distribution. |

All builds need a graphical desktop and OpenGL support. The 3D view also needs WebGL. Set `AGENTVILLE_2D=1` before launch to skip it. No WebView installer runs. A portable package still depends on the system graphics stack and OS libraries compatible with its build host.

## Direct connections

**Connect AI** lists the following adapters. A connection retrieves a catalog. Select an available text model for the resident and review the endpoint before authorizing a task. Provider access, supported models, quotas and prices vary. A successful catalog request is insufficient to establish inference access or structured output quality.

| Selection | Connection and turn format |
| --- | --- |
| ChatGPT · browser sign-in | The packaged OpenAI Codex app-server handles browser login and lists account models. No separately installed CLI required. |
| OpenAI, xAI | Provider API key and Responses requests |
| Anthropic | API key and Messages requests |
| Google Gemini | API key and generateContent requests |
| OpenRouter, Mistral, Groq | Provider key and Chat Completions requests |
| OpenCode Zen (Console) | Console catalog and OpenAI-format inference |
| OpenAI-compatible | Supply a trusted base URL with model discovery and Chat Completions support. HTTPS is required outside loopback. A key is optional only on loopback. |

Direct API connections use one in-memory session per provider. Connecting sends the entered key to the selected endpoint to discover models. **Accounts → Sign out** clears that connection without revoking the key at its issuer. The direct adapters do not import environment credentials. AgentVille adapts authentication, model discovery and ordering logic from T3 Code and makes its own requests. AgentVille is unofficial and is neither affiliated with nor endorsed or maintained by T3 Tools, Inc.

**Packaged ChatGPT** uses the matching unmodified [Codex app-server 0.180.0](https://github.com/openai/codex/releases/tag/rust-v0.180.0) beside the executable. AgentVille checks its SHA-256 before launch and uses a temporary home and ephemeral authentication. Follow the sign-in link in a browser. Keep that URL private. No pre-existing Codex session or API key is needed. An interrupted or failed ChatGPT turn discards the helper session. Sign in again after exit, failure or interruption. Sign-out runs in the background. Managed system configuration can prevent isolation. If the helper is missing or damaged, reinstall the complete package. A plain Cargo build can still use direct API connections.

## Data, controls and checks

- **Direct AI** sends one task, the resident’s saved role instructions and any explicitly selected follow-up text for one reply. It does not attach project memory or files. **Steer** stops the current request so you can edit and authorize a replacement.
- **AI teams → Written team** runs up to four turns with three different residents. Everyone receives the brief, team names, selected context and their own instructions. The Chief assigns the work, the writer sees that assignment, the reviewer also sees the draft, and the Chief sees all three steps before synthesizing the answer. Intermediate replies are limited to 6 KiB each. A written turn must fit within 64 KiB including instructions.
- **Follow-ups** are opt-in. Select recent resident exchanges, written team results or both. Review the exact text and destinations, especially after switching accounts or models. Each history contains up to three completed exchanges, with the first 1 KiB of each task and 4 KiB of each answer, marked when shortened. Selected context is capped at 32 KiB. Partial or stopped turns, intermediate drafts and source files are excluded. Clear the relevant history in its panel. Switching projects or quitting clears direct and team drafts, histories and file selections. This does not delete provider-side records.
- **Run limits** allow one direct or AI team run at a time. Tasks and briefs accept up to 8,000 UTF-16 code units. The desktop requests cancellation after 150 seconds for a resident or 450 seconds for a team. Provider limits may be lower. **Stop AI** requests cancellation and prevents subsequent turns. Already transmitted work may still use quota. There is no spending cap.
- **Coding team** accepts 1–16 selected UTF-8 source or text files, up to 64 KiB each and 192 KiB combined. Choose simple, distinct basenames, including across folders and letter case. Hidden files, unsupported extensions, links and suspected credentials can block selection. Provider limits may be lower. The ChatGPT helper limits combined instructions and input to 64 KiB, including context and review material.
- Each of the three roles receives its own instructions, the objective, filenames and full selected text. Absolute source paths are omitted from the generated file list. Different roles can use different providers. Plans pass to the Builder and proposed diffs and check results pass to the Reviewer. Review every destination and remove private material yourself.
- Only edits to selected files are accepted. Checks cover source changes, credential patterns, text limits, conflict markers and JSON or TOML syntax. Other formats receive text checks only. A Reviewer verdict is a model judgment. No command, compiler or test suite runs. Export requires approval, rechecks the source and writes a new folder with the selected basenames. Inspect and test the result independently.
- Local project records and role files are unencrypted. The data directory defaults to `~/.local/share/agentville` on Linux, `%LOCALAPPDATA%\agentville` on Windows or `~/Library/Application Support/agentville` on macOS. Existing macOS data under `~/.local/share` takes precedence. `XDG_DATA_HOME` changes the base directory and `AGENTVILLE_HOME` overrides the full path. Protect this directory and exported copies.

Local tests use synthetic responses and fixtures. They cannot establish live provider login, billing, availability, retention behavior or output quality. Package checks verify layout and launch behavior separately from provider operation.

## Optional T3 supervision

**Supervised work** delegates provider access to an installed T3 Code runtime. For the CLI path, put `t3` on PATH and create an idle top-level approval-required thread named `AgentVille Ada` in a registered T3 project. Launch `agentville /path/to/project`, then use **Settings → T3 connection → Connect / discover** and **Edit agent** to bind the project and select the matching instance and model. The optional MCP adapter uses an operator-supplied outside-agent grant in memory. Neither path reads the T3 database.

### Reference surface

Reviewed the [driver registry](https://github.com/pingdotgg/t3code/blob/cab04cb3b2979f03277858dfab9d4a8e24a78090/apps/server/src/provider/builtInDrivers.ts), [thread CLI](https://github.com/pingdotgg/t3code/blob/cab04cb3b2979f03277858dfab9d4a8e24a78090/apps/server/src/cli/thread.ts) and [MCP contracts](https://github.com/pingdotgg/t3code/blob/cab04cb3b2979f03277858dfab9d4a8e24a78090/packages/contracts/src/orchestratorMcp.ts) at cab04cb3b2979f03277858dfab9d4a8e24a78090. The source pin describes a later CLI than the installed 0.1.17. Only the shared command subset below is used. No assumption of availability of newer flags such as fresh context is required.

| Optional T3 route | Where to configure access in T3 or its provider |
| --- | --- |
| Codex | CLI browser/device, existing account environment or API key |
| Claude Code | CLI login, config directory, supported key or cloud provider |
| ACP registry | Agent-advertised browser, terminal or environment methods |
| OpenCode | Authenticated installation or configured endpoint |
| GitHub Copilot | Browser/device, eligible GitHub CLI session, token or configured backend |
| Grok Build (Cursor driver) | Instance account or key |
| Antigravity | Managed runtime login and configured Google account methods |
| Kiro | CLI login or eligible plan key |
| Pi | Pi login or provider key |
| Muse Code | Host sign-in or instance key |
| fx | Machine login and configured backend |

Both transports accept all eleven routes. CLI discovery identifies existing supervised threads. MCP discovery uses native instance and model IDs and can launch a new supervised thread. There is no driver allowlist or conversion between auth methods. Availability depends on the native installation, account, license, host OS and support for approval-required execution. Unavailable or unsupervised T3 configurations cannot be used for T3 dispatch.

### Checks and limits

- During the 0.1 JavaScript implementation check on Linux with T3 v0.1.17, read-only native discovery reached the running companion. One registered project was visible. Its four full-access threads were excluded. A zero-message thread inspection returned project, runtime mode, instance, model, run and pending-request metadata. No provider turn, login or account change was attempted.
- `./agentville --probe /path/to/project` checks `t3 thread list --project <folder> --json` and prints counts only. Discovery is explicit. AgentVille does not expose unrelated thread titles or transcripts in the GUI.
- At dispatch, `t3 thread show <id> --messages 0 --json` checks identity, settings and pending work. The subsequent `t3 thread send <id> - --json` reads the prompt on stdin. A matching started receipt and run ID are required. Polling checks the same thread and run. The CLI's start command can inherit an unsafe project default, so AgentVille never invokes it.
- `cargo test --locked` uses local fixtures for supervision, consent, pending requests, duplicate delivery, interruption, restart and reconciliation. No vendor login, actual inference, paid usage, live permission prompt or live interrupt has been validated in the Rust port. Recheck the CLI contract and run a separately authorized supervised trial before relying on a route.

### Outside-agent MCP contract

Based on the pinned [outside-agent guide](https://github.com/pingdotgg/t3code/blob/cab04cb3b2979f03277858dfab9d4a8e24a78090/docs/user/outside-agents.md), [HTTP bridge](https://github.com/pingdotgg/t3code/blob/cab04cb3b2979f03277858dfab9d4a8e24a78090/apps/server/src/mcp/AcpMcpStdioBridge.ts) and [mode limit](https://github.com/pingdotgg/t3code/blob/cab04cb3b2979f03277858dfab9d4a8e24a78090/apps/server/src/mcp/McpInvocationContext.ts).

- The desktop app reads a supervised outside-agent bearer grant from a private pipe. The grant belongs to the T3 environment. Provider API keys, sign-in codes, generic pairing tokens and grants for other services cannot be substituted.
- Each operation negotiates Streamable HTTP with `initialize` (2025-06-18), `notifications/initialized` and `tools/call`. The client handles JSON and SSE results, sends `T3-Mode-Limit: approval-required/default`, and closes negotiated transport sessions with DELETE. No redirects, remote links or automatic retries. No arbitrary MCP proxy or secret input in the GUI.
- `orchestrator_capabilities` lists provider instances and a short catalog. Search supplements it within T3's result limits. `t3_project_list` is filtered to operator-selected roots. `t3_thread_launch` specifies the project, instance, model and approval-required mode. `t3_thread_read` validates identity, mode and run state. The app discards transcript items.
- `t3_thread_send` uses queue mode for a confirmed follow-up on an idle thread, or steer mode for confirmed active steering. A steer receipt must match the original run. T3 accepts no run ID as a precondition for sending. `t3_thread_interrupt` supplies the exact run ID and omits the broader thread-wide stop flag. An interrupted or cancelled matching terminal state is required before reporting a confirmed native stop.
- A loopback fixture exercises negotiation, mode headers, session cleanup and redaction. Engine tests inject native replies for launch, steering races, delayed receipts, interruption and recovery. These are contract tests only. No real MCP grant or billable turn was used.

## Optional 5.x team workflows

Open **Team workflow** from the bottom bar in Town or Operations. This panel keeps its own configuration and authorization. The following requirements apply only to these older workflows. The ChatGPT route here is distinct from the browser connection under **Connect AI**.

Scripted and Codex workflows use the same coordinator and accept a single structured response per turn. These modes require a saved local roster with one Chief and at least two teammates. They never dispatch through T3 or reuse a T3 session. Scripted mode supplies fixture responses locally. Each live run requires explicit confirmation of the route, model, saved brief, team and turn ceiling (1–30, default 20 for written work and 30 for coding). Both live routes share a single slot across projects. The resident’s direct provider configuration stays unchanged.

**ChatGPT sign-in** (`chatgpt`) requires native Codex CLI 0.180.0 on PATH, a file-backed ChatGPT session in the default Codex home or absolute `CODEX_HOME`, and access to `gpt-6-luna`. AgentVille starts a separate stdio app-server with a private temporary working directory, isolated logs and SQLite state, a cleared environment and explicit provider options. It checks the CLI version, effective settings, ChatGPT auth method and default workspace origin before submitting a brief. Codex owns its credentials and may refresh them. AgentVille requests neither tokens nor refreshes. This legacy route never initiates a login, retries a failed provider request or switches providers. A correction after a completed team reply uses a new counted turn.

On Linux, install **bubblewrap** for the Codex sandbox. AgentVille sets the Codex process’s `PATH` to `/usr/bin:/bin`, so install `bwrap` in one of those directories. A missing sandbox dependency can trigger a Codex configuration warning. AgentVille stops the run on any `configWarning`.

The launcher rejects a Codex home containing `.env`, `hooks.json`, `managed_config.toml` or `requirements.toml`. It checks the keys of a regular, non-symlinked `config.toml` up to 256 KiB without editing it. Supported top-level settings are `model`, `model_reasoning_effort`, `model_reasoning_summary`, `model_verbosity`, `personality`, `approval_policy`, `sandbox_mode`, `web_search`, `check_for_update_on_startup`, `hide_agent_reasoning`, `tui`, `notice`, `projects` and file-only `cli_auth_credentials_store`. System configuration files and managed requirements are unsupported. The CLI must accept strict configuration. Use the offline demo if your environment requires other settings.

Each turn requires a new ephemeral thread with explicit instructions, no environments or dynamic tools, confirmed `isolatedDynamicTools`, read-only sandboxing and approvals disabled. AgentVille submits one `turn/start` with a strict action-specific schema including a blocked result. It rejects server requests, tool attempts, wrong thread or turn IDs, mismatched messages and unverifiable token counts. The packet limit is 64 KiB, the stdio read limit is 2 MiB per turn and the final text limit is 32 KiB. Verified counts in **Run details** include cached tokens in input. An interrupted or rejected turn may have no counts. Codex can make internal requests including authentication recovery and follow-ups. The turn limit does not bound HTTP request count or output tokens.

**OpenAI API key** (legacy `codex`) uses `OPENAI_API_KEY` and an exact `AGENTVILLE_CODEX_MODEL` selection for the OpenAI Responses API. The application accepts model names of the form `gpt-N[.N]-codex` with optional `-mini` or `-max` and an optional date suffix. Local configuration does not establish provider availability. Requests specify JSON output, no tools, `store: false` and up to 4,096 output tokens. The runtime limits each request to 64 KiB and each response to 256 KiB, including up to 32 KiB of answer text. It rejects mismatched model IDs, incomplete responses and tool calls.

Every dispatched turn counts, including failed or interrupted turns. The run stops after at most 30 minutes. Neither the 90-second turn deadline nor Stop can undo a transmitted request or its charges. There is no spending cap.

Older saved briefs can start a new run with fresh authorization. Previous runs without a recorded ceiling still show accepted turns. Interrupted work never resumes automatically. The scripted demo keeps its separate 48-turn limit.

Workflow records live inside the existing project JSON. No database migration is required. Startup stops interrupted runs and never resends an uncertain turn. Runtime availability is computed locally and excluded from saved projects. A change to a selected Markdown role after saving the brief requires review and a new revision.

Automatic demo memory uses separate project records and deletion fingerprints. The settings view combines the two lists for management. Runtime retrieval selects the appropriate store before ranking and includes relevant manual entries within the same project and owner scope. Credential checks cover collaboration briefs, role instructions, structured responses and memory. They are heuristic and cannot recognize every secret.

The coordinator accepts only the next actor’s allowed action and validates its exact fields. Mail recipients, required contributions, task owners, integrator and reviewer are checked against the run. A replacement board invalidates the previous check. The Chief cannot approve an unchecked or changed result. The reviewer uses a separate resident and turn but shares the workflow model. For written work this is a model assessment, with no independent execution of tests or external verification.

Locked Rust tests drive the offline exercise and inject synthetic model responses, including denied operations, late replies and stale approvals. No real inference, credentials or paid quota are needed for these checks.

## Python coding teams

The optional two-program workflow uses the ChatGPT sign-in route above, with one Chief, two file owners and a separate reviewer. Saving records the Git base commit. The authorization covers that saved revision and the chosen turn limit. Creating a local branch requires a separate decision after reviewing the result.

- **Host.** Use a 64-bit GNU/Linux installation (x86_64 or aarch64) with a Debian-style layout, Git on PATH, `/usr/bin/python3` and `/usr/bin/bwrap`. Bubblewrap must support `--disable-userns` and `--assert-userns-disabled`. The host must permit user and cgroup namespaces, seccomp and `close_range` with `CLOSE_RANGE_CLOEXEC`. The sandbox was tested on x86_64 with bubblewrap 0.11.1 and Python 3.14.
- **Project.** Use an absolute path to an ordinary, trusted local Git repository. Linked worktrees, alternate object stores, configuration includes, filters and extra Git configuration can prevent use. Keep credential-like content and filenames associated with secrets or tests out of the selected inputs.
- **Files.** Select two distinct, tracked, standalone command-line programs at the root of the saved commit. Each must fit in 2,048 bytes. Use names matching `[a-zA-Z_][a-zA-Z0-9_]{0,47}\.py`. Only the standard CPython runtime is available for checks. Some extension modules are unavailable.
- **Checks.** Supply two to eight lines with at least one for each program, such as `python3 double.py 5 => 10`. Use the exact delimiter ` => ` with a space on each side of the arrow. The local runner compares a single line of standard output, allowing a final newline. No shell expansion, pipelines or redirection. Inspect the diff even when every example passes.

## Repository teams

The optional Repository team workflow uses the same signed-in Codex route and separate branch confirmation as Python teams. Choose the Chief, two or three owners and a separate reviewer from the local residents.

On macOS and Windows use [local Docker checks](#local-docker-checks). Linux can use either runner. Both require Git and native Codex CLI 0.180.0 with ChatGPT sign-in. Use trusted absolute PATH entries. The desktop also checks `~/.local/bin`, `~/.codex/bin` for Codex and `~/.docker/bin` for Docker. macOS checks Homebrew and Docker Desktop application paths. Windows checks the standard Program Files locations for Git and Docker Desktop.

- **Linux default.** Use 64-bit GNU/Linux (x86_64 or aarch64), Git on PATH, Debian-style multiarch libraries and the system Python 3 interpreter at `/usr/bin/python3` for the supervisor, even for non-Python projects. Install `/usr/bin/bwrap` with support for `--disable-userns`, `--assert-userns-disabled` and `--ro-bind-fd`. The kernel must support user and cgroup namespaces, seccomp, `openat2` and `close_range`.
- **Linux default limits.** Run inside a systemd user session with `/usr/bin/systemd-run --user --scope` and delegated cgroup v2 memory, swap and task controls. The runner requests 1 GiB memory, zero swap, 128 tasks and a two-CPU quota. It checks the memory, swap and task limits before launching the command. Saving probes isolation. A missing controller or unsupported sandbox blocks the workflow.
- **Source.** Supply the absolute path to an ordinary local Git repository. AgentVille uses the complete tree at the saved commit, including nested files. The complete tree can contain up to 2,000 files and 256 MiB. UTF-8 text is limited to 256 KiB per file and 8 MiB combined. Symlinks, submodules, case collisions, unsafe control characters, credential-like content, sensitive filenames and unsafe paths block the whole snapshot. Paths must fit in 1,024 bytes, with at most 255 bytes per component. Linked worktrees, configuration includes, filters and alternate object stores are unsupported. Locks control text edits only. Treat all tracked text as eligible to share.
- **Opaque files.** Binary files (invalid UTF-8 or a NUL byte) and files over 256 KiB stay unchanged. Agents can list their paths and byte counts but cannot read, search, edit, delete or unlock them. Offline checks receive the original Git blobs in the isolated tree. For these projects AgentVille retains check exit codes and withholds command output. Branch creation reuses the original object IDs and file modes.
- **Locks.** Default protections include dotfiles, common tests, fixtures, configuration and manifests. Inline detections include Rust test attributes, Python unittest TestCase subclasses and Node test imports. A tracked script named directly in a command receives an automatic lock. Explicitly lock nonstandard tests, custom runners, fixtures and indirect inputs. List exact relative paths or directory prefixes ending in `/`, one per line. Use `!path` to unlock one default-protected file. A matching user lock always wins. Secrets, unsafe paths and Git metadata cannot be unlocked. Review the effective list after saving.
- **Checks.** Each command runs offline against a fresh read-only source tree with separate writable scratch and build output. Enter one to eight commands, one executable and its arguments per line. Quotes and backslash escapes group arguments. Unquoted shell operators are rejected. No host shell runs the line. Bubblewrap checks can use system tools from `/usr/bin` and authorized dependencies. Docker checks use only the image and the approved snapshot. They have no network access, personal home directory or host account settings. Exit 0 counts as passing even if the command skipped tests. A check has 120 seconds, 768 MiB of scratch space and a 256 KiB cap on combined output. Diagnostics over 16 KiB retain the beginning and end. A missing tool, unavailable dependency, isolation failure, timeout or cancellation can stop a check before it returns an exit code.
- **Changes.** A proposal can change up to 64 files and 128 KiB of changed content, counting the larger of the old and new sizes for each path. The diff must fit in 256 KiB. Divergent changes to the same path require resolution. Inspect any test or configuration changes before accepting the result. Creating a branch revalidates the Git base.

Secret screening can reject harmless token references. Some missing local modules can resemble absent dependencies. Inspect the failing import and the saved tree before mounting more files.

### Local Docker checks

1. Start Docker Desktop in Linux container mode or the local Linux engine. Use its local Unix socket or the Docker Desktop Linux engine named pipe on Windows. Clear a custom `DOCKER_HOST` before launching AgentVille. Remote endpoints, custom contexts, credentials and proxy configuration are never forwarded.
2. Install a trusted local Linux image with `python3` on PATH for the isolated importer and supervisor. The host needs no Python installation for this runner. Keep the image free of secrets, project copies and declared volumes. The image must support numeric non-root users and include your actual test tools. Use system-wide Python packages, Node packages available under `/node_modules`, or a system Cargo toolchain with vendored sources and a committed lockfile. Checks receive a fresh home and a restricted environment. Tools installed only in root’s home and packages requiring a network download will fail.
3. Enter the image tag and save. AgentVille inspects the local image and exercises isolation and an empty import before any paid turn. No project files enter this probe. It checks the names of tools on PATH. Project scripts, their interpreters and package availability can still fail at check time. If the tag changes, save and review the new ID. A missing tool or dependency requires a different or rebuilt image. AgentVille never pulls, builds or changes images and never falls back to running checks on the host.
4. Review the image ID, Git commit, commands and locks. Every candidate and integration command gets a new Linux container pinned to that ID. Rust passes the screened snapshot and original opaque bytes over stdin. An unprivileged importer owns the files. A different unprivileged user runs the command in `/work`, preserving Git execute bits and exact file bytes. There are no host mounts, Docker socket, personal settings or external network. Before startup AgentVille verifies Docker network mode `none`. Before import, the supervisor requires loopback and checks kernel flags and IPv4 and IPv6 routes. Extra interfaces such as `tunl0` must be down and have no routes. Missing or malformed network data blocks the check. Checks can read the image. Keep secrets out of image layers, environment variables, tracked content and arguments.
5. Docker checks require cgroup v2, seccomp and no new privileges. The root filesystem is read-only, all capabilities are dropped and the limits are two CPUs, 1 GiB of memory, no swap, 128 tasks, 768 MiB scratch, 120 seconds and 256 KiB of combined output per command. Use Linux paths and write build output under `/tmp`. A missing isolation control, interrupted client, out-of-memory kill, timeout or unconfirmed cleanup blocks verification. The client exit must match the stopped container’s exit. Stop cancels active work and requests forced removal. After an app crash or lost daemon connection, inspect leftover `agentville-` containers in Docker Desktop and remove them before retrying.

### Optional dependency mounts

The following mappings apply only to the default Linux bubblewrap runner.

**Choose folder** uses `/usr/bin/zenity`. You can always paste a local path. Saving checks fixed locations based on the committed project files and check commands. Discovery runs no project scripts or package managers. Review detected paths alongside custom mappings and protected files before authorizing. To change the list, revise the brief, clear any unwanted options and save again.

- **Rust** uses the native GNU/Linux stable distribution under `~/.rustup/toolchains` when available. The detected `@rustup` mapping passes selected binaries and native libraries read-only. The separate `@cargo` mapping uses only the crates.io sparse index and compressed crates in `~/.cargo/registry`. The runner supplies its own public registry settings. It excludes user configuration, credentials, other registries and Git checkouts. Run `cargo fetch` outside AgentVille to fill a missing cache.
- **Node** uses system Node.js and npm with the repository’s `node_modules`. Run `npm ci` or `npm install` outside AgentVille if packages are missing. Links outside the package tree are unsupported.
- **Python** uses the first compatible `.venv` or `venv` in the repository root. Create it with `/usr/bin/python3` and install the required packages there. Only matching site-packages are copied. The runner rebuilds Python and pytest launchers and environment settings.
- **Trust** applies to one AgentVille project, Git root and ordered list of mappings. It covers folders, so only select installations you continue to trust as their contents change. Changing or clearing the mappings invalidates the previous grant. Every Codex run still requires a fresh cost and turn review. Old briefs keep their explicit entries. Save them again to detect additional tools and packages.

For custom entries, use one `ABSOLUTE_SOURCE => DEST` per line. The limit is 32 mappings including detections. Custom entries take precedence for the same destination. A custom `@tools` entry replaces automatic Rust detection. Use dedicated directories with absolute paths and non-overlapping destinations. A dependency snapshot allows 60,000 entries, 48 levels, 256 MiB per file and 1 GiB total. The runner rejects home and system roots, symlinked sources, escaping links, hard-linked files, credential-like names or contents and most hidden entries. It skips bytecode caches and direct installation URLs. Replace the example sources with trusted local directories. Only grant access to files you are willing to share. Proposed code and build scripts can read dependencies and output their contents to Codex. If staging runs out of space or exceeds the temporary storage quota, free space in `/tmp` and retry.

| Example | Available to checks |
| --- | --- |
| `/opt/app/node_modules => node_modules` | Offline packages at a project-relative path |
| `/opt/app/.venv => .venv` | Matching system Python site-packages with rebuilt Python and pytest launchers |
| `/opt/sdk => @tools` | The toolchain’s `bin` directory on the executable search path |
| `/home/me/.cargo => @cargo` | Public crates.io sparse index and compressed crates only, excluding credentials |
