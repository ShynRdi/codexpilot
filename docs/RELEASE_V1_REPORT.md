# CodexPilot v1.0.0 release-preparation report

Status: final publication-gate preparation on a follow-up branch from merged PR #12. No tag, GitHub Release or visibility change has been performed.

## Evidence completed

- Package version: `1.0.0` in Cargo, Cargo.lock, npm metadata and the release manifest.
- Rust: 44 tests passed (16 library, 21 server, 7 mock Unix-socket integration); `cargo fmt`, locked Clippy and locked release build passed.
- Frontend: TypeScript, Vite production build, public JavaScript syntax, built JavaScript syntax, 11/11 push scenarios, real Chromium Service Worker lifecycle and 11/11 responsive Chromium states passed.
- Npm advisory query: `0 vulnerabilities` at validation time.
- Final release artifact: `codexpilot-v1.0.0-linux-x86_64.tar.gz`, 5,841,154 bytes, SHA-256 `39458c336b3aac0e487f84c58d3e41359f540d059078a59608a9d6c4cc6ffd04`.
- `release-manifest.json`, `LICENSE`, `NOTICE`, release notes and third-party metadata are included. Archive verification, extraction-safety checks, clean isolated install, repeat install, version output, invalid-checksum rejection, synthetic service lifecycle, state preservation and purge refusal passed.
- `codexpilot --version`, `doctor`, lifecycle command surface, checksum installer and portable user service template are implemented. The live deployment was not replaced or restarted.

## Privacy gate

The current tracked tree contains no credentials, pairing codes, VAPID private keys, CA keys, databases, raw transcripts or debug dumps found by manual inspection and conservative secret-pattern checks. A checksum-verified Gitleaks v8.30.1 scan is now a required CI gate over all reachable history and the current tree; its final result is recorded after the follow-up CI completes. The operator conditionally accepted only the previously identified private IP in `21cf12c`, `65b56f8` and `913ff56`.

The reachable Git history is 49 commits with no tags. The workstation private address is present in reachable historical commits `21cf12c`, `65b56f8` and `913ff56`. This is a public-release privacy blocker. No history rewrite or credential rotation was attempted. The owner must either authorize a carefully reviewed history-remediation plan or explicitly accept the exposure before publication.

## License and supply chain

Apache-2.0 is approved and the complete root `LICENSE` plus `NOTICE` are included. The Codex 0.173.0 generated schemas are attributed to the official `rust-v0.173.0` source release, whose license is Apache-2.0. No blind dependency upgrade was performed. No signing identity, signature or provenance claim was invented. RustSec and cargo-deny CI results remain the final supply-chain gate.

## Platform and installation boundary

Debian 13/Linux x86_64 is the verified target. Ubuntu x86_64 is a supported target requiring operator verification. Linux aarch64 is experimental. macOS native runtime, launchd installation, Windows and WSL are not claimed. The installer is local-artifact driven, user-owned, checksum-verified, repeatable and preserves state outside the release directory.

## Runtime and deployment

The existing private HTTPS deployment and device trust were preserved. A read-only benchmark attempt could not connect to `127.0.0.1:8787` because the release-preparation environment did not have the service active; no service was started merely to manufacture a number. Prior Phase 4I build measurements remain in `docs/PERFORMANCE_BENCHMARKS.md` and are not presented as runtime performance.

## Publication decision

**NO-GO — PUBLICATION BLOCKERS REMAIN.**

**READY FOR PUBLICATION APPROVAL** if the follow-up Gitleaks, RustSec and cargo-deny CI jobs pass. The operator-approved private-IP disposition, Apache-2.0 licensing, package lifecycle checks and npm advisory gate are complete. The v1.0.0 tag, public release and repository visibility change remain blocked until explicit final authorization; no publication has occurred.
