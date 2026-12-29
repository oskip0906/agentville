# AgentVille 6.0.0

AgentVille is a desktop workspace for a team of AI residents. Give one resident a task, ask a team to draft and review a document, or propose changes to files you choose. You can explore the town and try a scripted handoff offline.

[Earlier releases](https://github.com/oskip0906/agentville/releases) · [Provider and platform support](COMPATIBILITY.md) · [Release notes](RELEASE_NOTES.md) · [Build packages](packaging/README.md)

![AgentVille’s 3D town with Ada, Rue, Kit and Sol in the meeting square and Kit’s task panel open](docs/agentville.png)

## Open the desktop app

Choose the package for your system and **keep its files together**. Direct AI and both AI teams work without T3 Code, a separate Codex installation, Git, Docker or a language runtime. A live task needs access to the provider you choose.

- **Windows x64** — Run the per-user setup EXE and open AgentVille from Start, or extract the ZIP and open `AgentVille.exe`. Uninstalling the setup version leaves your project data in place.
- **macOS, Apple silicon or Intel** — Open the DMG and drag AgentVille to Applications.
- **Linux x86-64** — Make the AppImage executable and open it, or extract the portable tarball and run `./AgentVille/agentville`. On compatible Debian-based systems, install the `.deb` with your package manager.

Town uses an available system WebView for 3D. The native 2D view works without it. Set `AGENTVILLE_2D=1` before launch to start in 2D. See [desktop requirements](COMPATIBILITY.md#desktop-packages) for graphics, system library and signing limits.

## Give one resident a task

1. Select **Connect AI** in the top bar or a resident’s panel. For ChatGPT, choose **Sign in with ChatGPT** and follow **Open ChatGPT sign-in in browser**. For an API provider, verify the endpoint, enter its key and select **Connect & find models**.
2. Choose a resident in **Town** and open **Direct AI**. Pick a provider and model. Try “Write a shift handoff for a café opening at 8. Include one question for the manager.”
3. Select **Review & run**. Check the task, role instructions and destination. **Send & run** authorizes one model turn. The resident receives no project files in this mode.
4. Read the answer in the resident panel. To follow up, edit the task, select **Include recent conversation** and choose **Run again**. Review the exact excerpts before sending. Use **Stop AI** to cancel, or **Steer** to stop, edit and review a new turn. A provider may still finish and charge for a request it received.

Use **Accounts** to add providers or sign out. Direct API keys stay in memory for the session. Packaged ChatGPT sign-in uses a separate, verified helper with a temporary home. It does not import your Codex login. An interrupted or failed ChatGPT turn discards the sign-in. Choose **Sign in again** before retrying. [Compare connection methods and their limits](COMPATIBILITY.md#direct-connections).

## Write with a team

1. Open **AI teams → Written team**. Try “Write a 100-word café opening checklist. Flag any missing decisions.”
2. Choose three different residents. A fresh project has Ada as Chief, Kit as writer and Rue as reviewer. Pick a connected provider and model for each.
3. Choose **Review & run team**. Verify the brief, any selected context, roles and destinations. **Send & run team** allows up to four billable turns. The Chief assigns the brief, the writer drafts, a peer reviews and the Chief produces the final answer. You can read each step.
4. To revise, enter a new brief and choose **Include previous written team answers**. You can also include a resident conversation. To discuss the result individually, open **Direct AI** on a resident and choose **Include recent written team results**.

Follow-ups are optional and can share text across providers. Each selected history contributes excerpts from up to three completed exchanges. **Clear conversation** and **Clear written work & history** remove their respective histories. Switching projects or quitting clears both, along with selected files and pending proposals. Provider accounts remain connected across projects until sign-out or exit.

## Try a coding team

Start small, for example with a copy of a JSON file containing `{"opening":"8am"}`. Ask the team to use a 24-hour time while preserving the field name.

1. Open **AI teams → Coding team**. Drop local text files into the panel or paste absolute paths, one per line. Choose **Preview files** and read the exact names and contents.
2. Describe the change. Assign the Chief and two different teammates as Builder and Reviewer. Choose a connected model for each.
3. Select **Review & run team**. Check every destination before **Send & run team**. All three models receive the selected files and objective. The Builder also sees the plan. The Reviewer sees the proposed diff and local checks. A run can use up to three billable turns.
4. Inspect the plan, diff, checks and verdict. If the reviewer approves, choose a parent directory, confirm **I approve these changes for export** and select **Export to new folder**. The copy includes the selected files, with proposed edits applied. Your originals stay in place.

Checks cover text and file safety, conflict markers and JSON or TOML syntax where applicable. **No project code or tests run.** Review and test the copy before using it. Keep secrets out of tasks, role instructions and files. Screening can miss them.

## Explore offline or keep an existing setup

- **Town** lets you visit residents, the meeting square, office and mailroom. Press **Ctrl+K** or **⌘K** to jump to a teammate. **Operations** shows assignments, messages and blocked work.
- In **Team workflow**, choose **Team demo · scripted offline** with Ada, Kit and Rue. Set the objective to “Prepare a shift handoff”, the context to “The orchard opens on Tuesday” and the success criteria to “Name the owner and opening day”. Select **Save brief and team**, then **Start offline demo**.
- Existing **Supervised work** uses an optional local T3 setup. The older written, Python and repository workflows keep their own Codex, Git and sandbox requirements. See [optional integrations](COMPATIBILITY.md#optional-t3-supervision) before connecting them.

## Run from source

Install stable Rust and the [build prerequisites](packaging/README.md). Run `cargo run --locked` for the default desktop or `cargo run --locked --no-default-features` for 2D. A plain Cargo build omits the ChatGPT helper. The package scripts stage it alongside the app. Run `cargo test --locked` for local tests.

AgentVille is an unofficial project. T3 Tools, Inc. has no affiliation with AgentVille and does not endorse or maintain it.
