# Backup and restore

Back up CodexPilot state with an OS-level protected backup. Include configuration, VAPID key material, telemetry and productivity databases, and workflow checkpoints only if the destination is trusted and encrypted. Treat authentication configuration and VAPID private keys as secrets.

Restore with restrictive ownership and permissions before starting CodexPilot. Do not copy native Codex credentials between hosts. Test restores in an isolated account first.
