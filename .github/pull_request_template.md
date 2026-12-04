## Summary

<!-- What changed and why? -->

## Validation

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo test --locked --all-targets`
- [ ] `cargo clippy --locked --all-targets -- -D warnings`
- [ ] TypeScript/frontend/browser checks
- [ ] `node --check` for public and built JavaScript
- [ ] `git diff --check`

## Privacy and safety

- [ ] No credentials, private paths, raw transcripts or deployment secrets
- [ ] Native daemon and existing sessions were not restarted or mutated
- [ ] Security and documentation impact reviewed
