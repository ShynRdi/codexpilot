# v1.0.0 dependency and license audit

The release uses locked Rust and npm dependency resolution. The final release
workflow runs:

- `cargo audit` with current RustSec data (the installed cargo-audit CLI does
  not accept Cargo's `--locked` flag; the repository build itself remains
  locked).
- `cargo-deny-action` for advisories, bans, sources and allowed licenses.
- `npm audit --audit-level=high`.

The local npm advisory query completed with zero vulnerabilities. The first
current CI audit identified two actionable RustSec advisories and one license
policy gap. They were remediated narrowly: `rusqlite` moved to 0.41.1,
bundling `libsqlite3-sys` 0.39.1 with SQLite 3.54.1, and the Web Push sender
moved from the unmaintained `web-push`/`jwt-simple` chain to the maintained
`sad-web-push` 0.12.0 chain using `crypto-bigint` 0.7.11. The policy now
explicitly records the transitive `CDLA-Permissive-2.0` license used by
`webpki-roots`.

The final CI run is authoritative for the current RustSec and cargo-deny
database snapshots. No advisory is ignored and no blind dependency upgrade
was performed.

The direct Rust dependency inventory is recorded by `Cargo.lock`; the direct
frontend inventory is recorded by `web/package-lock.json`. The checked-in
Codex 0.173.0 schemas are sanitized generated artifacts attributed in
`NOTICE` to the official Apache-2.0 `rust-v0.173.0` source release.
