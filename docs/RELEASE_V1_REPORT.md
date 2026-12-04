# CodexPilot v1.0.0 release-preparation report

Status: release candidate preparation on `release/v1.0.0`. No tag, GitHub Release or visibility change has been performed.

## Evidence completed

- Package version: `1.0.0` in Cargo, Cargo.lock, npm metadata and the release manifest.
- Rust: 44 tests passed (16 library, 21 server, 7 mock Unix-socket integration); `cargo fmt`, locked Clippy and locked release build passed.
- Frontend: TypeScript, Vite production build, public JavaScript syntax, built JavaScript syntax, 11/11 push scenarios, real Chromium Service Worker lifecycle and 11/11 responsive Chromium states passed.
- Npm advisory query: `0 vulnerabilities` at validation time.
- Release artifact: `codexpilot-v1.0.0-linux-x86_64.tar.gz`, 5,832,919 bytes, SHA-256 `fb8b408e03bb57288515218a366a0dafece588e56ca69897795490e77580bc1c`.
- Archive verification, clean isolated install, repeat install, version output and invalid-checksum rejection passed.
- `codexpilot --version`, `doctor`, lifecycle command surface, checksum installer and portable user service template are implemented. The live deployment was not replaced or restarted.

## Privacy gate

The current tracked tree contains no credentials, pairing codes, VAPID private keys, CA keys, databases, raw transcripts or debug dumps found by manual inspection and conservative secret-pattern checks. Gitleaks, TruffleHog, `cargo-audit` and `cargo-deny` were not installed in the validation environment; the npm advisory query was available and returned zero vulnerabilities.

The reachable Git history is 49 commits with no tags. The workstation private address is present in reachable historical commits `21cf12c`, `65b56f8` and `913ff56`. This is a public-release privacy blocker. No history rewrite or credential rotation was attempted. The owner must either authorize a carefully reviewed history-remediation plan or explicitly accept the exposure before publication.

## License and supply chain

The proposed project license is Apache-2.0, but no `LICENSE` was added because explicit operator approval is required. Generated native protocol schemas and dependency notices need a final compatibility review. No blind dependency upgrade was performed. No signing identity, signature or provenance claim was invented.

## Platform and installation boundary

Debian 13/Linux x86_64 is the verified target. Ubuntu x86_64 is a supported target requiring operator verification. Linux aarch64 is experimental. macOS native runtime, launchd installation, Windows and WSL are not claimed. The installer is local-artifact driven, user-owned, checksum-verified, repeatable and preserves state outside the release directory.

## Runtime and deployment

The existing private HTTPS deployment and device trust were preserved. A read-only benchmark attempt could not connect to `127.0.0.1:8787` because the release-preparation environment did not have the service active; no service was started merely to manufacture a number. Prior Phase 4I build measurements remain in `docs/PERFORMANCE_BENCHMARKS.md` and are not presented as runtime performance.

## Publication decision

**NO-GO — PUBLICATION BLOCKERS REMAIN.**

The release engineering work is substantially prepared, but public publication must wait for: (1) operator decision and remediation for the three reachable historical private-address disclosures, (2) approved project license and final third-party notice review, and (3) a current Rust advisory/license audit using available tooling. The v1.0.0 tag, public release and repository visibility change remain explicitly blocked.
