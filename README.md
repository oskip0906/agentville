# AgentVille

AgentVille is a desktop app for managing a team of AI agents in a 3D village. Give each resident a role, set a shared goal, and follow the work from the first meeting to the final review.

[Download AgentVille for macOS, Windows or Linux](https://github.com/oskip0906/agentville/releases) · [Check provider and platform support](COMPATIBILITY.md)

![AgentVille’s 3D town with Ada, Rue, Kit and Sol in the meeting square and Kit’s task panel open](docs/agentville.png)

## Two views of the same project

- **Town** — Find a resident, open their task list, or visit the meeting square, office and mailroom. Press **Ctrl+K** or **⌘K** to jump to a teammate.
- **Operations** — Review assignments, messages and results. Filter by **Needs you** to find blocked tasks and requests for approval.

Each project keeps its own team, task queues, notes and decisions. You can edit what agents remember in **Project settings → Facts and decisions**.

## Try a handoff offline

No account or API key required.

1. Open **Team workflow** and choose **Team demo · scripted offline** with Ada, Kit and Rue.
2. Set the objective to “Prepare a shift handoff”, the context to “The orchard opens on Tuesday” and the success criteria to “Name the owner and opening day”.
3. Select **Save brief and team**, then **Start offline demo**.

Watch the reviewer catch a missing owner and the team revise the handoff. For another offline exercise, choose **Load queue example** and see how changing the café’s service capacity affects the lunch rush.

## Connect your agents

For **Supervised work**, AgentVille uses your local T3 Code installation. Sign in through T3 or your provider, then connect residents to approval-required threads. You can use Claude Code, GitHub Copilot, OpenCode, Codex and other [supported agents](COMPATIBILITY.md#reference-surface) available in your T3 setup.

To connect Ada using the T3 CLI, make sure `t3` is on your PATH.

1. In T3, create a top-level thread named `AgentVille Ada` with approvals required. Leave it idle.
2. Launch AgentVille with the registered project folder, for example `agentville /path/to/project`.
3. Open **Project settings → Connect / discover** and bind the project. Under **Edit agent**, select the thread’s provider instance and model for Ada.

The built-in writing and repository workflows use Codex separately. Review proposed code changes and local checks before exporting to a new Git branch.

Keep secrets out of briefs and repositories. Local data is unencrypted, and file locks prevent edits but still allow sharing with the model.

## Run from source

Install stable Rust and the tools for your platform.

- **macOS** — Xcode Command Line Tools
- **Windows** — Visual Studio C++ Build Tools, Windows SDK and WebView2 Runtime
- **Debian or Ubuntu** — `sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libxkbcommon-x11-0`

Run `cargo run --locked` from the repository root. Add `--no-default-features` for the 2D build. Run tests with `cargo test --locked`.
