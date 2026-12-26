# T3 companion compatibility

AgentVille delegates sign-in, discovery, model selection, approvals and provider execution to the installed T3 Code runtime. It neither embeds upstream source nor implements provider sign-in. The integration uses the local CLI, whose thread commands manage their own transient MCP authorization. No T3 database reads, OAuth callbacks, bearer handling, session exports or runtime plugins are required.

## Reference surface

Reviewed the [driver registry](https://github.com/pingdotgg/t3code/blob/cab04cb3b2979f03277858dfab9d4a8e24a78090/apps/server/src/provider/builtInDrivers.ts), [thread CLI](https://github.com/pingdotgg/t3code/blob/cab04cb3b2979f03277858dfab9d4a8e24a78090/apps/server/src/cli/thread.ts) and [MCP contracts](https://github.com/pingdotgg/t3code/blob/cab04cb3b2979f03277858dfab9d4a8e24a78090/packages/contracts/src/orchestratorMcp.ts) at cab04cb3b2979f03277858dfab9d4a8e24a78090. The source pin describes a later CLI than the installed 0.1.17. Only the shared command subset below is used. No assumption of availability of newer flags such as fresh context is required.

| Native route | Where to configure access in T3 or its provider |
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

All eleven use the same adapter. The routing key comes from the actual native thread's project ID, thread ID, instance ID, model and supervised mode. There is no driver allowlist or conversion between auth methods. Availability depends on the native installation, account, license, host OS and support for approval-required execution. Unavailable or unsupervised configurations cannot be used for live dispatch.

## Checks and limits

- On Linux with installed T3 v0.1.17, read-only native discovery reached the running companion. One registered project was visible. Its four full-access threads were excluded. A zero-message thread inspection returned project, runtime mode, instance, model, run and pending-request metadata. No provider turn, login or account change was attempted.
- `npm run probe -- /path/to/project` checks `t3 thread list --project <folder> --json` and prints counts only. Discovery is explicit. AgentVille does not expose unrelated thread titles or transcripts to the browser.
- At dispatch, `t3 thread show <id> --messages 0 --json` checks identity, settings and pending work. The subsequent `t3 thread send <id> - --json` reads the prompt on stdin. A matching started receipt and run ID are required. Polling checks the same thread and run. The CLI's start command can inherit an unsafe project default, so AgentVille never invokes it.
- `npm test` uses fixtures for eleven instance families, arbitrary custom identifiers, mode/identity drift, consent, pending requests, duplicate delivery, interruption, restart and local HTTP controls. These checks establish adapter behavior. No vendor login, actual inference, paid usage, live permission prompt or live interrupt has been validated. Recheck the CLI contract and run a separately authorized supervised trial before relying on a route.
