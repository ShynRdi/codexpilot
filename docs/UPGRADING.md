# Upgrade and rollback

The installer verifies `SHA256SUMS`, validates the candidate executable and ELF baseline, extracts a complete versioned directory, and atomically updates the `current` symlink. Configuration, device trust, VAPID keys, SQLite stores and workflow checkpoints remain outside the release directory.

For a service-managed installation, an active CodexPilot service is explicitly restarted after the new unit is installed; `enable --now` alone is not used for upgrades. Readiness is bounded and requires the service to be active with its `ExecStart` resolving to the new `current/codexpilot`. The native Codex daemon is never started, stopped or restarted.

The default service layout is supported when using the default user prefix. Custom prefixes and service-unit directories are supported with `--no-service`; the installer rejects custom service paths before changing any state. Install the unit only after adapting and reviewing it for that layout.

Before upgrading, back up trusted user state using the filesystem backup procedure. If a release fails validation, point `current` to the previous verified release directory and run `codexpilot start`. Never downgrade database schemas automatically.
