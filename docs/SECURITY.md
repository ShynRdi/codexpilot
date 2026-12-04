# Security and safety posture

## Trust boundary

The Unix socket and Codex daemon are local, user-owned resources. CodexPilot now has one optional HTTP(S) listener for the authenticated PWA, but it binds loopback by default, never exposes the raw daemon, and never executes shell commands on behalf of a session. A private-interface bind is an explicit operator configuration choice.

## Approval and sandbox policy

CodexPilot can answer only recognized command-execution and file-change approval requests received on the same authenticated native connection that owns the Pilot-managed turn. It preserves the native request ID and exact thread/turn identity, accepts one offered `accept`, `decline` or `cancel` decision, removes the request before writing the response, and never retries after uncertain transport. Permission requests and approvals owned by another client are display-only and remain with that client. Approval policy, sandbox mode and daemon configuration are never changed.

## Mutation safety

The client never retries mutations automatically. A timeout or disconnect is reported as an uncertain outcome. New-session creation and turn operations are explicit CLI actions. Existing loaded sessions are attached only by exact thread ID. Steering and interruption require the exact active turn ID observed for that thread, preventing stale controls from targeting a later turn.

Resume is explicit and exact-thread bound. A local in-flight lock, exact returned thread ID and loaded-list reconciliation prevent duplicate local resumes, but the protocol does not provide a daemon-wide ownership lock. The real disposable harness verified loaded-thread attachment through `thread/resume`; the installed daemon kept that thread globally loaded after `thread/unsubscribe`, so unloaded-session ownership remains unproven and is not represented as a PASS.

## Data handling

Session output can include prompts, responses, file paths, and approval details. Do not upload or commit unredacted CLI output, daemon logs, session IDs, credentials, `auth.json`, or private workspace paths. Repository acceptance reports contain only aggregate or redacted results.

## Remaining risks

The local Unix socket is still a privileged control surface for the owning user. A malicious same-user process could impersonate or observe a client. The PWA uses a mode-0600 pairing configuration, an HttpOnly SameSite cookie or explicit bearer token, pairing rate limiting, same-origin checks for browser mutations, security response headers, no-store API responses, exact thread/turn validation and device-token revocation. When TLS terminates at the configured Caddy reverse proxy, `CODEXPILOT_SECURE_COOKIES=true` makes the backend emit Secure cookies even though its daemon-facing listener remains HTTP loopback. Service-worker caching is restricted to static shell assets; API responses and conversations are never cached. Direct HTTP on a private address is authenticated but is not trusted HTTPS and must not be represented as complete iPhone PWA acceptance.

Phase 4C adds a read-only approval inbox, bounded session/command Quick Find, and a local per-session task queue. The inbox never presents an actionable response for another native connection. Quick Find performs bounded live API queries and does not build a persistent transcript index. Queue prompts and drafts remain browser-local, are not credentials, are never automatically executed, and stop rather than retry after an uncertain mutation result. Status-change notices are foreground-only and contain no prompt, output, command or file contents.

Caddy uses a persistent user-scoped storage directory for its locally managed CA and leaf keys. Only the public root certificate may be exported. The CA private key, leaf private key, pairing config and device token remain local and outside Git. Caddy's admin API is disabled, the proxy binds to one configured private interface, and no port-80 redirect listener is intentionally configured.

Phase 4F telemetry is a separate local application store, never a native Codex store. It is created with mode `0600` beside the configured CodexPilot state, uses parameterized SQLite statements and bounded date ranges, and records only derived metadata: token counters, native rate-limit snapshots, daily usage buckets, sanitized workspace basenames, model labels and lifecycle outcomes. Prompts, assistant text, tool output, uploaded files, absolute workspace paths, credentials and raw daemon messages are excluded. Duplicate `(thread, turn)` token events are upserted by source identity; cached-input and reasoning-output fields remain subsets and are not added to total tokens. Native account limits are read-only and no action can change models, spend credits, reset limits or retry an uncertain mutation.

Temporary image inputs are restricted to validated JPEG/PNG/GIF/WebP bytes, three files and 6 MiB each; selected UTF-8 text formats are bounded to 512 KiB and are sent as explicitly labeled untrusted text, never executed. Workspace browsing derives its root from native thread metadata and rejects traversal, symlink escapes, sensitive names, non-regular oversized files and arbitrary absolute paths. The read-only Git panel uses a fixed executable, fixed arguments, isolated Git configuration and bounded output/time. The pairing code is printed only by the local service process. Do not put it in shell history, screenshots, issue comments or repository files. Cloud relay, Tailscale, public exposure, multi-host authorization and background push remain out of scope.

Phase 4G productivity data is isolated in a separate `productivity.sqlite3` store with mode `0600`, parameterized statements, bounded prompt/workflow sizes and transactional writes. Built-in templates are immutable. Prompt variable values are resolved explicitly in the browser and inserted into the composer without automatic submission. Workflow execution is deliberately manual-only; an execution snapshot is not an exactly-once guarantee across an uncertain native RPC boundary. Favorites and pins are local metadata and never mutate native history.

The GitHub Center accepts no arbitrary command or repository identifier. It derives a remote from the verified session workspace, accepts only GitHub owner/repository URL forms, runs fixed read-only Git arguments with isolated configuration, and exposes no tokens or environment. Pull requests and CI remain unavailable unless a separately authenticated local GitHub CLI is present. Agent Monitor is fail-closed when the installed protocol does not expose stable agent identity.
