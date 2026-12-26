# T3 companion compatibility

AgentVille delegates sign-in, discovery, model selection, approvals and provider execution to the installed T3 Code runtime. It neither embeds upstream source nor implements provider sign-in. The default CLI manages its own transient authorization. The optional MCP adapter uses an existing operator-supplied outside-agent grant in server memory. Neither path reads the T3 database or handles provider credentials.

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

Both transports accept all eleven routes. CLI discovery identifies existing supervised threads. MCP discovery uses native instance and model IDs and can launch a new supervised thread. There is no driver allowlist or conversion between auth methods. Availability depends on the native installation, account, license, host OS and support for approval-required execution. Unavailable or unsupervised configurations cannot be used for live dispatch.

## Checks and limits

- On Linux with installed T3 v0.1.17, read-only native discovery reached the running companion. One registered project was visible. Its four full-access threads were excluded. A zero-message thread inspection returned project, runtime mode, instance, model, run and pending-request metadata. No provider turn, login or account change was attempted.
- `npm run probe -- /path/to/project` checks `t3 thread list --project <folder> --json` and prints counts only. Discovery is explicit. AgentVille does not expose unrelated thread titles or transcripts to the browser.
- At dispatch, `t3 thread show <id> --messages 0 --json` checks identity, settings and pending work. The subsequent `t3 thread send <id> - --json` reads the prompt on stdin. A matching started receipt and run ID are required. Polling checks the same thread and run. The CLI's start command can inherit an unsafe project default, so AgentVille never invokes it.
- `npm test` uses fixtures for eleven instance families, arbitrary custom identifiers, mode/identity drift, consent, pending requests, duplicate delivery, interruption, restart and local HTTP controls. These checks establish adapter behavior. No vendor login, actual inference, paid usage, live permission prompt or live interrupt has been validated. Recheck the CLI contract and run a separately authorized supervised trial before relying on a route.


## Outside-agent MCP contract

Based on the pinned [outside-agent guide](https://github.com/pingdotgg/t3code/blob/cab04cb3b2979f03277858dfab9d4a8e24a78090/docs/user/outside-agents.md), [HTTP bridge](https://github.com/pingdotgg/t3code/blob/cab04cb3b2979f03277858dfab9d4a8e24a78090/apps/server/src/mcp/AcpMcpStdioBridge.ts) and [mode limit](https://github.com/pingdotgg/t3code/blob/cab04cb3b2979f03277858dfab9d4a8e24a78090/apps/server/src/mcp/McpInvocationContext.ts).

- The server reads a supervised outside-agent bearer grant from a private pipe. The grant belongs to the T3 environment. Provider API keys, sign-in codes, generic pairing tokens and grants for other services cannot be substituted.
- Each operation negotiates Streamable HTTP with `initialize` (2025-06-18), `notifications/initialized` and `tools/call`. The client handles JSON and SSE results, sends `T3-Mode-Limit: approval-required/default`, and closes negotiated transport sessions with DELETE. No redirects, remote links or automatic retries. No arbitrary MCP proxy or secret input in the web app.
- `orchestrator_capabilities` lists provider instances and a short catalog. Search supplements it within T3's result limits. `t3_project_list` is filtered to operator-selected roots. `t3_thread_launch` specifies the project, instance, model and approval-required mode. `t3_thread_read` validates identity, mode and run state. The server discards transcript items.
- `t3_thread_send` uses queue mode for a confirmed follow-up on an idle thread, or steer mode for confirmed active steering. A steer receipt must match the original run. T3 accepts no run ID as a precondition for sending. `t3_thread_interrupt` supplies the exact run ID and omits the broader thread-wide stop flag. An interrupted or cancelled matching terminal state is required before reporting a confirmed native stop.
- Fake transport tests cover the handshake, headers, session cleanup, local address restrictions, grant redaction, model search, launch, steering races, delayed receipts, interruption and read-only recovery through `t3_thread_list`. These are contract tests only. No real MCP grant or billable turn was used.
