# AgentVille 6.1.0

AgentVille is a desktop workspace for a team of AI residents. Give one resident a task, ask a team to draft and review a document, or propose changes to files you choose. You can explore the town and try a scripted handoff offline.

## Download AgentVille 6.1.0

| Platform | Download and install | Other options |
| --- | --- | --- |
| Windows x64 | **[Windows installer](https://github.com/oskip0906/agentville/releases/download/v6.1.0/AgentVille-6.1.0-windows-x86_64-setup.exe)** — Run Setup, then open AgentVille from Start. | Extract the [portable ZIP](https://github.com/oskip0906/agentville/releases/download/v6.1.0/AgentVille-6.1.0-windows-x86_64.zip) and open `AgentVille.exe`. |
| macOS (Apple silicon or Intel) | **[Universal DMG](https://github.com/oskip0906/agentville/releases/download/v6.1.0/AgentVille-6.1.0-macos-universal.dmg)** — Open the disk image and drag AgentVille to Applications. | — |
| Linux x86-64 | **[AppImage](https://github.com/oskip0906/agentville/releases/download/v6.1.0/AgentVille-6.1.0-linux-x86_64.AppImage)** — Make the file executable and open it. | Install the [Debian or Ubuntu package](https://github.com/oskip0906/agentville/releases/download/v6.1.0/AgentVille-6.1.0-linux-amd64.deb) with your package manager, or extract the [portable archive](https://github.com/oskip0906/agentville/releases/download/v6.1.0/AgentVille-6.1.0-linux-x86_64.tar.gz) and run `./AgentVille/agentville`. |

[Release page](https://github.com/oskip0906/agentville/releases/tag/v6.1.0) · [SHA-256 checksums](https://github.com/oskip0906/agentville/releases/download/v6.1.0/SHA256SUMS) · [Third-party notices](https://github.com/oskip0906/agentville/releases/download/v6.1.0/THIRD-PARTY-NOTICES.txt) · [System requirements](COMPATIBILITY.md#desktop-packages)

**Before installing** — Windows packages are unsigned. The Mac app has an ad hoc signature and is not notarized. System policies may block either app. Both were built and inspected on Linux without launch testing on Windows or macOS. The Linux AppImage and extracted Debian app passed launch tests.

Back up [project data](COMPATIBILITY.md#data-controls-and-checks) before upgrading. Keep all package files together. Uninstalling the Windows setup version leaves project data in place.

![Town in the light Harbor theme with Ada selected in the meeting square and her Direct AI panel open](docs/agentville.png)

## Open the desktop app

Direct AI and both AI teams work without T3 Code, a separate Codex installation, Git, Docker or a language runtime. A live task needs access to the provider you choose.

Town uses an available system WebView for 3D. The native 2D view works without it. Set `AGENTVILLE_2D=1` before launch to start in 2D. See [desktop requirements](COMPATIBILITY.md#desktop-packages) for graphics, system library and signing limits.

[Earlier releases](https://github.com/oskip0906/agentville/releases) · [Provider and platform support](COMPATIBILITY.md) · [Release notes](RELEASE_NOTES.md) · [Build packages](packaging/README.md)

## Find your way around

Choose a project in the top bar, then pick a view.

- **Town** — Select a resident to open their panel. In 3D, use **Find in town** to reach a resident or landmark, even when its label is hidden. Drag to orbit, Shift-drag to pan or scroll to zoom. Use the reset button at the lower right to restore the camera. On Linux, use **Ctrl+K** or **Operations** for keyboard navigation because the 3D map may not receive key presses.
- **Operations** — Scan tasks, recent activity and status. Use **↑** and **↓** to select a row. The same resident stays selected when you return to Town.
- **AI teams** — Set up a written or coding task on the left. Scroll the right pane separately to read the result and review the steps.

In Town or Operations, press **Ctrl+K** (**⌘K** on Mac) to search. Open **Everyone** to filter by status, or select **Needs you** at the bottom to see who needs attention. The bottom bar also opens mail, meetings, office pods, **Activity** and **Team workflow**.

Use **+ Agent** to add a resident. Expand **Edit agent** in a resident’s panel to change their role and instructions. **Settings** holds project memory, **New project** and the optional **T3 connection**.

## Choose a theme

Open **Theme** in the top bar. A check marks the current preview. Click a preview to switch immediately. To use the keyboard, move with **Tab** or the arrow keys and press **Enter**. **Esc** closes the picker without changing the theme.

| Light | Dark |
| --- | --- |
| **Harbor** · white and teal (default) | **Fjord** · slate and sky blue |
| **Parchment** · cream and rust | **Orchard** · deep green and mint |
| **Iris** · lavender and violet | **Ember** · charcoal and peach |

AgentVille saves your choice locally across projects and restarts. If it cannot save the preference, the theme lasts for this session only.

![Operations in the dark Ember theme with Ada selected in the four-resident roster](docs/operations-dark.png)

## Give one resident a task

1. Select **Connect AI** in the top bar. For ChatGPT, choose **Sign in with ChatGPT** and follow **Open ChatGPT sign-in in browser**. For an API provider, verify the endpoint, enter its key and select **Connect & find models**.
2. Choose a resident in **Town** or **Operations** and open **Direct AI**. Pick a provider and model. Try “Write a shift handoff for a café opening at 8. Include one question for the manager.”
3. Select **Review & run**. Check the task, role instructions and destination. **Send & run** authorizes one model turn. The resident receives no project files in this mode.
4. Read the answer in the resident panel. To follow up, edit the task, select **Include recent conversation** and choose **Run again**. Review the exact excerpts before sending.

Once connected, **Accounts** replaces **Connect AI**. Use it to add providers or sign out. Direct API keys stay in memory for the session. Packaged ChatGPT sign-in uses a separate, verified helper with a temporary home. It does not import your Codex login. An interrupted or failed ChatGPT turn discards the sign-in. Choose **Sign in again** before retrying. [Compare connection methods and their limits](COMPATIBILITY.md#direct-connections).

## While work is running

- **View task** or **View team** returns to the active run. **Stop AI** requests cancellation and prevents further turns. For a direct task, choose **Steer** to stop the turn, edit the task and select **Review replacement**. Providers may still process and charge for sent requests.
- In **Team workflow**, **Stop workflow** ends the run. **Take over** stops it and leaves the project open for manual work.
- **Pause motion** (**Pause** in a small window) pauses animation only. **Stop project** asks for confirmation before stopping project work and clearing queues. For T3, verify interruptions and stop CLI turns directly in T3.

## Write with a team

1. Open **AI teams → Written team**. Try “Write a 100-word café opening checklist. Flag any missing decisions.”
2. Choose three different residents. A fresh project has Ada as Chief, Kit as writer and Rue as reviewer. Pick a connected provider and model for each.
3. Choose **Review & run team**. Verify the brief, any selected context, roles and destinations. **Send & run team** allows up to four billable turns. Read **Chief’s final answer** first. Under **How the team worked**, expand the reviewed brief, Chief’s assignment, writer’s draft or peer review.
4. To revise, enter a new brief and expand **Optional context**. Preview and include previous written answers, a resident conversation or both. To discuss the result individually, open **Direct AI** on a resident and choose **Include recent written team results**.

Follow-ups are optional and can share text across providers. Each selected history contributes excerpts from up to three completed exchanges. **Clear conversation** and **Clear written work & history** remove their respective histories. Switching projects or quitting clears both, along with selected files and pending proposals. Provider accounts remain connected across projects until sign-out or exit.

## Try a coding team

Start small, for example with a copy of a JSON file containing `{"opening":"8am"}`. Ask the team to use a 24-hour time while preserving the field name.

1. Open **AI teams → Coding team**. Drop up to 16 local text files with distinct filenames into the panel or paste absolute paths, one per line. Choose **Preview files** and read the exact names and contents.
2. Describe the change. Assign the Chief and two different teammates as Builder and Reviewer. Choose a connected model for each.
3. Select **Review & run team**. If the review scrolls, check the role and file counts. Use **Page Down** and **Page Up** to inspect all files and destinations before **Send & run team**. All three models receive the selected files and objective. The Builder also sees the plan. The Reviewer sees the proposed diff and local checks. A run can use up to three billable turns.
4. Inspect the diff, **Local checks** and **Independent review**. Expand **Reviewed task**, **Chief’s plan** or **Files to share** below the result to revisit the inputs.
5. When the status reads **Reviewer approved**, enter a parent directory under **Export a copy**, confirm **I approve these changes for export** and select **Export to new folder**. **Copy saved** shows the new folder containing the selected files with edits applied. Your originals stay in place.

**Export blocked · source files changed** means a source changed or became unavailable. AgentVille clears approval. Select the files again, preview them and run a fresh team review before approving export. For a destination error, correct the parent folder and retry export without rerunning the team.

Checks cover text and file safety, conflict markers and JSON or TOML syntax where applicable. **No project code or tests run.** Review and test the copy before using it. Keep secrets out of tasks, role instructions and files. Screening can miss them.

## Explore offline or keep an existing setup

- Select a resident in a fresh project and switch from **Direct AI** to **Simulator** to try a task without an account.
- Open **Team workflow**. If there’s a saved brief, expand **Revise brief and team**. Choose **Team demo · scripted offline** with Ada, Kit and Rue. Set the objective to “Prepare a shift handoff”, the context to “The orchard opens on Tuesday” and the success criteria to “Name the owner and opening day”. Select **Save brief and team**, then **Start offline demo**. Expand **Run details** to inspect the result.
- Existing **Supervised work** uses an optional local T3 setup. The older written, Python and repository workflows keep their own Codex, Git and sandbox requirements. See [optional integrations](COMPATIBILITY.md#optional-t3-supervision) before connecting them.

## Run from source

Install stable Rust and the [build prerequisites](packaging/README.md). Run `cargo run --locked` for the default desktop or `cargo run --locked --no-default-features` for 2D. A plain Cargo build omits the ChatGPT helper. The package scripts stage it alongside the app. Run `cargo test --locked` for local tests.

AgentVille is an unofficial project. T3 Tools, Inc. has no affiliation with AgentVille and does not endorse or maintain it.
