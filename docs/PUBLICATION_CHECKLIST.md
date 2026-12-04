# v1.0.0 publication checklist

## Required before publication

- [x] Owner approves Apache-2.0; complete `LICENSE` and `NOTICE` are included.
- [x] Operator conditionally accepts the identified private-address disclosures in `21cf12c`, `65b56f8` and `913ff56`; no other approved disclosure is implied and history was preserved.
- [x] Final CI run 47413080299: current `cargo audit`/RustSec and `cargo deny` license checks pass after the targeted SQLite/Web Push remediation.
- [x] Review generated protocol schema attribution and third-party notices against the official Codex 0.173.0 Apache-2.0 source license.
- [x] Limit the official platform claim to Debian 13 Linux x86_64.
- [x] Confirm sanitized screenshots and public documentation contain no private deployment data through tracked-tree inspection, Gitleaks and repository-hygiene CI.
- [x] Review final artifact, checksum and installer output: `codexpilot-v1.0.0-linux-x86_64.tar.gz`, 5,836,677 bytes, SHA-256 `a7559bab1a354aca0edb51ba54de0123fac27521b241d3e0ea200d949d6f622a`.
- [ ] Explicitly authorize repository visibility change, `v1.0.0` tag and GitHub Release.

## Must remain true

- Do not publish credentials, VAPID/CA keys, cookies, pairing codes, private paths, raw transcripts or private screenshots.
- Do not restart the native Codex daemon or mutate real sessions during release preparation.
- Do not claim closed-PWA, native-completion push, second-device or macOS support without evidence.
- Do not claim unified multi-host proxying, universal agent control or complete local historical telemetry.

## Operator acceptance carry-forward

Verify only the remaining physical gates: trusted HTTPS and existing iPhone pairing; disposable native task/streaming; keyboard/model/Usage; prompt insertion and manual workflow; authorized GitHub Center; additional-device pairing/revocation; background/closed-PWA push; and real native completion notification. The operator’s post-v15 notification report remains evidence for the reported notification test only, not each unverified subtest.
