# CodexPilot v1.0.1 maintenance report

Status: candidate validation completed on fix/v1.0.1-linux-portability; release review is pending.

## Verified root cause

The v1.0.0 executable was built on Debian 13 with a newer glibc toolchain. ELF inspection showed a hard GLIBC_2.38 requirement from __isoc23_sscanf and weak GLIBC_2.39 references. Bundled SQLite did not appear as a dynamic library dependency; the executable links only the system loader, libc, libm and libgcc_s.

## Applied fixes

- Pinned portable Linux build environment: Debian 11 slim with Rust 1.89.0.
- Added ELF GLIBC requirement validation with a 2.31 baseline.
- Made package versioning and release metadata derive from Cargo/frontend metadata.
- Added architecture/version/runtime checks before installation replacement.
- Staged upgrades and preserve the previous installed release until the candidate is validated.
- Added a maintained compatibility runner and deterministic mock-daemon backend integration.
- Added transactional installer rollback across fresh installs, same-version reinstalls and genuine v1.0.0-to-v1.0.1 upgrades, including service-unit and active-state restoration.
- Added bounded application-level readiness: the installer derives the configured local `/healthz` endpoint, preserves normal TLS verification, verifies `applicationVersion` and the non-sensitive candidate `releaseId`, and rolls back stale, crashed, delayed or wrong-version processes.

The portable candidate reports a highest required GLIBC symbol of 2.29 and retains the standard /lib64/ld-linux-x86-64.so.2 interpreter. It executed in Debian 11, Debian 12, Debian 13, Ubuntu 20.04, 22.04, 24.04 and 26.04 containers. Final candidate artifact SHA-256: `39c5b77097729a890b49459886f5e57a2d90e16167cfed7ae8a8d29a5daeabdd`; size: 6,114,796 bytes; manifest source commit: `e12664c733ad0730708be8ed855d89ae1b597dd6`.

## Candidate evidence

- Binary matrix: 7/7 PASS, including Debian 11 and Ubuntu 20.04 at GLIBC 2.31.
- Installer: fresh, repeat, invalid checksum, failed service activation preservation and lifecycle checks PASS.
- Upgrade safety: actual published v1.0.0 artifact installed into an isolated release directory, then cross-version activation failure, application readiness failure, false-positive active state, wrong running version, delayed readiness, successful active-service restart, same-version failure, state preservation and custom-path policy checks PASS. Service-manager behavior is fixture-tested; no production systemd unit was changed.
- Packaged backend: PASS against a disposable deterministic Unix-socket mock daemon. Health, unauthenticated rejection, pairing, sessions, history, models, usage, prompt persistence, task submission, authenticated WebSocket upgrade and cross-origin WebSocket rejection were exercised.
- Real native Codex integration: NOT_TESTED in this maintenance run. Existing Debian 13/Codex 0.173.0 evidence remains separate.
- Physical device acceptance: NOT_TESTED.

## Acceptance boundary

Real Codex execution is not represented by the mock daemon. Existing Debian 13/Codex 0.173.0 evidence remains separate. No native daemon, production service, existing device, credential, database or session is used by this maintenance work.
