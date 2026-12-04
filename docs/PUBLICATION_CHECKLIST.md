# v1.0.0 publication checklist

## Required before publication

- [ ] Owner approves a compatible project license; add final `LICENSE` and required `NOTICE`.
- [ ] Resolve or explicitly approve historical private-address disclosures in `21cf12c`, `65b56f8` and `913ff56`; obtain authorization before any history rewrite or rotation.
- [ ] Run current `cargo audit`/RustSec and `cargo deny` or equivalent license checks with advisory data available.
- [ ] Review generated protocol schema attribution and third-party notices.
- [ ] Confirm advertised platform support with operator evidence.
- [ ] Confirm sanitized screenshots and public documentation contain no private deployment data.
- [ ] Review artifact, checksum and installer output.
- [ ] Explicitly authorize repository visibility change, `v1.0.0` tag and GitHub Release.

## Must remain true

- Do not publish credentials, VAPID/CA keys, cookies, pairing codes, private paths, raw transcripts or private screenshots.
- Do not restart the native Codex daemon or mutate real sessions during release preparation.
- Do not claim closed-PWA, native-completion push, second-device or macOS support without evidence.
- Do not claim unified multi-host proxying, universal agent control or complete local historical telemetry.

## Operator acceptance carry-forward

Verify only the remaining physical gates: trusted HTTPS and existing iPhone pairing; disposable native task/streaming; keyboard/model/Usage; prompt insertion and manual workflow; authorized GitHub Center; additional-device pairing/revocation; background/closed-PWA push; and real native completion notification. The operator’s post-v15 notification report remains evidence for the reported notification test only, not each unverified subtest.
