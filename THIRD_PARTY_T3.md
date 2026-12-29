# T3 Code attribution

AgentVille is an unofficial project. It is not affiliated with, endorsed by or maintained by T3 Tools, Inc.

AgentVille adapts authentication, model selection and ordering from [T3 Code](https://github.com/pingdotgg/t3code/tree/30c6726ad899e56a364b8400b7b3e0aa8f7cb8da) at commit `30c6726ad899e56a364b8400b7b3e0aa8f7cb8da` under the MIT license.

In [src/providers/models.rs](src/providers/models.rs), the Rust functions `family` and `order` combine two upstream algorithms.

- [ModelCatalog.ts](https://github.com/pingdotgg/t3code/blob/30c6726ad899e56a364b8400b7b3e0aa8f7cb8da/packages/provider-core/src/server/ModelCatalog.ts) supplies the exact match and model family fallback from `familyOf` and `applyCatalogDefault`. AgentVille recognizes dated snapshots and moves the selected ID to the front of the list. It leaves the provider's model IDs intact.
- [modelOrdering.ts](https://github.com/pingdotgg/t3code/blob/30c6726ad899e56a364b8400b7b3e0aa8f7cb8da/packages/client-runtime/src/modelOrdering.ts) supplies `rankByValue`, `byOptionalRank`, `byTrueFirst` and `sortModelsForProviderInstance`. AgentVille groups the resolved default first, then ranks available IDs by provider preference. A stable sort preserves the original discovery order for ties after deduplication.

## Authentication and account discovery

- [providerAuthFlow.ts](https://github.com/pingdotgg/t3code/blob/30c6726ad899e56a364b8400b7b3e0aa8f7cb8da/packages/provider-core/src/server/providerAuthFlow.ts) supplies the active sign-in identity check and cancellation of owned sessions on logout. In [src/providers.rs](src/providers.rs) and [transport.rs](src/providers/transport.rs), Rust uses per-provider pending and active sessions, checks identity before publishing a result, and closes outstanding requests when a session is revoked.
- [CodexCliAuth.ts](https://github.com/pingdotgg/t3code/blob/30c6726ad899e56a364b8400b7b3e0aa8f7cb8da/apps/server/src/provider/CodexCliAuth.ts) supplies the account login sequence in `src/runtime/account/protocol.rs`. The Rust adaptation handles completion before the start reply, matches login IDs and verifies the account without requesting a token.
- [CodexProvider.ts](https://github.com/pingdotgg/t3code/blob/30c6726ad899e56a364b8400b7b3e0aa8f7cb8da/apps/server/src/provider/CodexProvider.ts) supplies `requestAllCodexModels` and `parseCodexModelListResponse` for that account flow. The Rust version follows bounded cursors, uses the wire model ID, and filters hidden and non-text models.

AgentVille implements its own native HTTP transport and direct provider protocols. The application requires no T3 Code installation.

## Upstream license

MIT License

Copyright (c) 2026 T3 Tools Inc.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
