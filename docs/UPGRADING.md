# Upgrade and rollback

The installer verifies `SHA256SUMS`, validates the candidate executable and ELF baseline, extracts a complete versioned directory, and atomically updates the `current` symlink. Configuration, device trust, VAPID keys, SQLite stores and workflow checkpoints remain outside the release directory.

For a service-managed installation, an active CodexPilot service is explicitly restarted after the new unit is installed; `enable --now` alone is not used for upgrades. Readiness is bounded and requires the service to be active, its `ExecStart` to resolve to the new `current/codexpilot`, and the configured local `/healthz` endpoint to report the candidate application version and release identity. HTTP and HTTPS bind/TLS settings are read from the existing CodexPilot environment without disabling certificate validation. The native Codex daemon is never started, stopped or restarted.

The release package carries a non-sensitive source identity. The service loads it from the versioned release directory, and `/healthz` reports it as `releaseId`; this prevents a stale process or wrong-version process from being accepted as a ready upgrade. If candidate readiness fails, the installer restores the previous release links, service unit, enabled/active state and—when the previous service was active—the previous health identity. An incomplete recovery is reported explicitly.

The default service layout is supported when using the default user prefix. Custom prefixes and service-unit directories are supported with `--no-service`; the installer rejects custom service paths before changing any state. Install the unit only after adapting and reviewing it for that layout.

Before upgrading, back up trusted user state using the filesystem backup procedure. If a release fails validation, point `current` to the previous verified release directory and run `codexpilot start`. Never downgrade database schemas automatically.
