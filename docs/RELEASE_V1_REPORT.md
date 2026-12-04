# CodexPilot v1.0.0 release-preparation report

Status: final publication-gate preparation on a follow-up branch from merged PR #12. No tag, GitHub Release or visibility change has been performed.

## Evidence completed

- Package version: `1.0.0` in Cargo, Cargo.lock, npm metadata and the release manifest.
- Rust: 44 tests passed (16 library, 21 server, 7 mock Unix-socket integration); `cargo fmt`, locked Clippy and locked release build passed.
- Frontend: TypeScript, Vite production build, public JavaScript syntax, built JavaScript syntax, 11/11 push scenarios, real Chromium Service Worker lifecycle and 11/11 responsive Chromium states passed.
- Npm advisory query: `0 vulnerabilities` at validation time.
- Final release artifact after the security remediation: `codexpilot-v1.0.0-linux-x86_64.tar.gz`, 5,838,030 bytes, SHA-256 `5243bc419c77da085d4184b06bcea4f4c2e01eeb44cc6f38c4db774cf70e23a6`.
- `release-manifest.json`, `LICENSE`, `NOTICE`, release notes and third-party metadata are included. Archive verification, extraction-safety checks, clean isolated install, repeat install, version output, invalid-checksum rejection, synthetic service lifecycle, state preservation and purge refusal passed.
- `codexpilot --version`, `doctor`, lifecycle command surface, checksum installer and portable user service template are implemented. The live deployment was not replaced or restarted.

## Privacy gate

The current tracked tree contains no credentials, pairing codes, VAPID private keys, CA keys, databases, raw transcripts or debug dumps found by manual inspection and conservative secret-pattern checks. Gitleaks v8.30.1 identified one non-secret RFC 6455 WebSocket challenge in historical `scripts/verify-pwa.sh` (commit `f999c78d`); the literal was removed from the current tree and the exact historical false positive is narrowly allowlisted in `.gitleaks.toml`. The operator conditionally accepted only the previously identified private IP in `21cf12c`, `65b56f8` and `913ff56`.

The reachable Git history is 49 commits with no tags. The workstation private address is present in reachable historical commits `21cf12c`, `65b56f8` and `913ff56`. This is a public-release privacy blocker. No history rewrite or credential rotation was attempted. The owner must either authorize a carefully reviewed history-remediation plan or explicitly accept the exposure before publication.

## License and supply chain

Apache-2.0 is approved and the complete root `LICENSE` plus `NOTICE` are included. The Codex 0.173.0 generated schemas are attributed to the official `rust-v0.173.0` source release, whose license is Apache-2.0. The current RustSec findings were remediated by the targeted SQLite and Web Push dependency updates documented in `docs/DEPENDENCY_AUDIT.md`; `CDLA-Permissive-2.0` is explicitly allowed for `webpki-roots`. No signing identity, signature or provenance claim was invented. The final CI audit remains the authoritative current advisory snapshot.

## Platform and installation boundary

Debian 13/Linux x86_64 is the verified target. Ubuntu x86_64 is a supported target requiring operator verification. Linux aarch64 is experimental. macOS native runtime, launchd installation, Windows and WSL are not claimed. The installer is local-artifact driven, user-owned, checksum-verified, repeatable and preserves state outside the release directory.

## Runtime and deployment

The existing private HTTPS deployment and device trust were preserved. A read-only benchmark attempt could not connect to `127.0.0.1:8787` because the release-preparation environment did not have the service active; no service was started merely to manufacture a number. Prior Phase 4I build measurements remain in `docs/PERFORMANCE_BENCHMARKS.md` and are not presented as runtime performance.

## Publication decision

**NO-GO — PUBLICATION BLOCKERS REMAIN pending the final CI run for this remediation commit.**

**READY FOR PUBLICATION APPROVAL** if the follow-up Gitleaks, RustSec and cargo-deny CI jobs pass. The operator-approved private-IP disposition, Apache-2.0 licensing, package lifecycle checks and npm advisory gate are complete. The v1.0.0 tag, public release and repository visibility change remain blocked until explicit final authorization; no publication has occurred.
