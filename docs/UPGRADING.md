# Upgrade and rollback

The installer verifies `SHA256SUMS`, extracts a complete versioned directory, and atomically updates the `current` symlink. Configuration, device trust, VAPID keys, SQLite stores and workflow checkpoints remain outside the release directory.

Before upgrading, back up trusted user state using the filesystem backup procedure. If a release fails validation, point `current` to the previous verified release directory and run `codexpilot start`. Never downgrade database schemas automatically.
