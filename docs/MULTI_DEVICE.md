# Multi-device access

CodexPilot keeps device trust local to each installation. The first existing paired cookie is preserved during the Phase 4H migration; its token is converted to a verifier and the old configuration is backed up once with mode `0600` permissions outside the repository.

Each installation persists a cryptographically random installation identity and derives a stable installation-specific authentication cookie name from it. A legacy `cp_auth` cookie is accepted only when its token matches a device registered by that exact installation; it is never used to transfer trust between installations. Different services that are mutually untrusted still require distinct hostnames as well as distinct ports, because browsers do not isolate cookies by TCP port.

From More → Devices, an authenticated device can create a short-lived one-time pairing code, name the incoming device, list trusted devices, rename devices, revoke one device, revoke other devices, or revoke all devices. Device APIs never return tokens or pairing secrets. Revocation removes HTTP access and closes that device's live session WebSockets shortly afterward; it does not stop native Codex work.

The conservative device limit is eight. Pairing codes expire after ten minutes and are limited to eight attempts in addition to the request rate limit. Pairing codes are displayed only to an authenticated device or printed locally by the service when no device exists.

Physical acceptance still requires the operator to pair a second device and verify that revoking it rejects API and WebSocket reconnects while the existing device remains available.
