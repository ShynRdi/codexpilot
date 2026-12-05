# CodexPilot

## Your Codex. Your machine. Anywhere.

CodexPilot is an independent, self-hosted mobile and desktop control center for existing Codex CLI app-server sessions. It keeps the native daemon, conversations, sandbox and approval policy on your machine while providing a polished authenticated PWA over a local or private network connection.

CodexPilot is not affiliated with, endorsed by, or sponsored by OpenAI. You install and operate Codex CLI separately, and remain responsible for its access, usage limits and applicable terms.

## What it provides

- Discover and group real Codex sessions by exact workspace.
- Read history, stream turns, submit tasks, steer and interrupt exact turns.
- Model and reasoning selection, plan mode, compaction, status and context usage.
- Same-connection approval cards that fail closed for unsupported ownership cases.
- Usage intelligence with native account history kept separate from local observations.
- Local Prompt Library, manual durable workflows, favorites and bounded Quick Find.
- Read-only workspace changes and optional read-only GitHub pull-request/CI metadata.
- Independent device authentication, direct host switching and opt-in generic Web Push.
- Mobile-first PWA with dark/light themes and private HTTPS support.

## Requirements and support

The verified native production target is Debian 13 Linux x86_64 with Codex CLI 0.173.0 and its app-server socket available to the same user. v1.0.1 also validates Linux x86_64 ELF startup across selected Debian and Ubuntu images; that binary evidence is not a native Codex or service-manager support claim. Linux aarch64 is experimental. macOS source builds may be possible, but native runtime and launchd support are not claimed. Windows and WSL are unsupported. See [platform support](docs/PLATFORM_SUPPORT.md) and [the compatibility matrix](docs/COMPATIBILITY_MATRIX.md).

CodexPilot does not include a Codex subscription or require a second model API key when the native Codex setup does not require one.

## Quick start

1. Install and authenticate Codex CLI separately, then verify its native app-server environment.
2. Download a release archive and its `SHA256SUMS` file from the eventual GitHub Release.
3. Inspect both files, then install locally:

```sh
./scripts/install.sh --artifact codexpilot-v1.0.1-linux-x86_64.tar.gz --checksums SHA256SUMS
```

The installer verifies the checksum, installs under `~/.local/opt/codexpilot`, preserves configuration under `~/.config/codexpilot`, and enables a user-level service unless `--no-service` is supplied. It does not execute a remote script.

Run the diagnostic before pairing:

```sh
codexpilot doctor
codexpilot start
codexpilot pair
```

`codexpilot pair` prints a one-time code only to the local operator. It never prints a long-lived credential. Keep the native Codex daemon and existing TUI sessions running.

## Private HTTPS and iPhone

The backend binds to loopback by default. For an iPhone, place a trusted local reverse proxy in front of it on a deliberately selected private interface, or use an existing private VPN. Tracked examples use documentation-only addresses; do not copy a private deployment address into source or public documentation. See [installation](docs/INSTALLATION.md), [configuration](docs/CONFIGURATION.md) and [connection guidance](docs/CONNECTION.md).

Use a trusted HTTPS origin for PWA installation and Web Push. Export only a public root certificate when a private CA is used, verify its fingerprint out of band, and never export a CA key, server key, device credential or pairing code. Authenticated API responses and conversations are not cached.

## Security and local ownership

Device tokens are held in secure HttpOnly cookies and stored server-side as verifiers. Pairing is short-lived, single-use and rate-limited. Origin checks protect browser mutations and WebSockets. Native approvals are bound to the exact request, thread, turn and owning connection. CodexPilot does not expose raw JSON-RPC, arbitrary shell execution, arbitrary host files, or the native daemon.

Telemetry and productivity data use separate local SQLite stores with restrictive permissions. Raw prompts, responses, credentials, uploaded files and tool output are excluded from analytics. Read the [security model](docs/SECURITY.md), [known limitations](docs/KNOWN_LIMITATIONS.md) and [operator acceptance](docs/OPERATOR_ACCEPTANCE.md).

## Honest limitations

Codex 0.173.0 does not provide enough guarantees for daemon-wide unloaded-session ownership or other-client approval responses, so those paths remain explicitly restricted. Native account history and local event observations have different coverage. A push-service acceptance means submitted, not that a physical device displayed it. Multi-host support is direct-origin navigation, not a unified relay or proxy. Agent Monitor is read-only where native ownership is unavailable.

## Documentation

- [Installation and onboarding](docs/INSTALLATION.md)
- [Quick Start](docs/QUICKSTART.md)
- [Configuration](docs/CONFIGURATION.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Native protocol](docs/PROTOCOL.md)
- [Notifications](docs/NOTIFICATIONS.md)
- [Troubleshooting](docs/TROUBLESHOOTING.md)
- [Upgrade and rollback](docs/UPGRADING.md)
- [Uninstall](docs/UNINSTALL.md)
- [Backup and restore](docs/BACKUP_RESTORE.md)
- [Development and testing](docs/DEVELOPMENT.md)
- [Platform support](docs/PLATFORM_SUPPORT.md)
- [Release notes](docs/RELEASE_NOTES_v1.0.1.md)
- [Compatibility matrix](docs/COMPATIBILITY_MATRIX.md)
- [Testing framework](docs/TESTING_FRAMEWORK.md)

## Contributing and support

See [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md), [SUPPORT.md](SUPPORT.md), and the issue templates. Do not include pairing codes, cookies, private paths, raw transcripts, credentials, private certificates or unredacted logs in an issue.

CodexPilot is licensed under Apache-2.0. Third-party dependencies and generated protocol artifacts retain their upstream terms; see [LICENSE](LICENSE), [NOTICE](NOTICE) and the [license and compatibility record](docs/LICENSE_PROPOSAL.md).

CodexPilot uses no mandatory hosted service and adds zero hosting cost. Cloud relays, public tunnels, Mission Control 2.0, orchestration, plugins, release centers and other next-generation ideas are deferred; they are not part of the v1.0.x maintenance line.
