# v1.0.0 dependency and license audit

The release uses locked Rust and npm dependency resolution. The final release
workflow runs:

- `cargo audit --locked` with current RustSec data.
- `cargo-deny-action` for advisories, bans, sources and allowed licenses.
- `npm audit --audit-level=high`.

The local npm advisory query completed with zero vulnerabilities. Local
`cargo-audit` and `cargo-deny` binaries were not installed, so their results
are not claimed locally; the required CI jobs are the authoritative final
gate. No blind dependency upgrade was performed.

The direct Rust dependency inventory is recorded by `Cargo.lock`; the direct
frontend inventory is recorded by `web/package-lock.json`. The checked-in
Codex 0.173.0 schemas are sanitized generated artifacts attributed in
`NOTICE` to the official Apache-2.0 `rust-v0.173.0` source release.
