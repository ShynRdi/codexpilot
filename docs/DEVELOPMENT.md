# Development

Requirements are Rust stable, Node.js 20+, Corepack/npm, and a supported Codex app-server only for native acceptance. Build with `corepack npm --prefix web ci --ignore-scripts && corepack npm --prefix web run build`, then run the Rust checks from the repository root.

Before a pull request run formatting, locked tests, Clippy with warnings denied, release build, TypeScript, frontend, browser, Service Worker syntax and `git diff --check` checks. Use disposable workspaces and never commit private evidence.
