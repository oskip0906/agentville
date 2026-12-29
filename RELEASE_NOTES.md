# AgentVille 6.0.0

## What changed

- **Connect AI** adds direct provider sessions, model discovery and a separate browser sign-in for ChatGPT through the bundled OpenAI Codex app-server.
- **Direct AI** lets a resident answer a task after you review the model, destination and role. Steering stops the current task so you can review a revised request.
- **AI teams → Written team** coordinates a Chief, writer and peer reviewer across up to four turns, with a visible assignment, draft, review and final answer.
- **Follow-ups** can include reviewed excerpts from up to three recent resident exchanges and three written team results. History stays in this session and clears on project switch or exit.
- **Coding team** works on an explicit selection of local files. Three residents plan, propose and review edits. You decide whether to export the approved selection to a new directory.
- The Linux portable archive and AppImage include a GTK-free desktop. Windows offers a per-user installer and portable ZIP, using an installed WebView2 runtime when available. The universal macOS app includes separate, unmodified helpers for Apple silicon and Intel.

## Upgrading from 5.x

Keep the previous package and back up your local project data before upgrading. Install or extract the complete new package into a fresh location. Copying the main executable alone leaves out sign-in support and may omit the launcher or loader.

The simulator, scripted demo, T3 supervision and previous Codex team workflows remain available. New direct connections are session-scoped. Use **Connect AI** even if a separate developer tool is already signed in. Older workflows keep their own authentication and host requirements.

## Limits

Provider catalogs depend on the account and endpoint. Being listed does not guarantee a model can complete a turn. Requests may consume quota or incur charges. Cancellation cannot recall data already sent. Failed or interrupted ChatGPT turns discard the sign-in and require reconnection. Coding team checks do not compile or run the proposal. Review and test exports separately.

Local fixture and package checks provide no evidence of live sign-in, billing, model quality or successful startup on every desktop. See [compatibility and verification](COMPATIBILITY.md) and [packaging instructions](packaging/README.md).
