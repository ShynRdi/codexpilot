# Contributing

Read `AGENTS.md`, the roadmap and security documentation before changing code. Keep the repository private until the owner authorizes publication. Use focused branches and pull requests, preserve the native daemon boundary, and use disposable sessions for mutation tests.

Required checks include locked Rust tests, formatting, Clippy with warnings denied, TypeScript/frontend builds, browser regressions, Service Worker syntax checks and `git diff --check`. Never include credentials, cookies, pairing codes, private paths, raw transcripts or unredacted logs.
