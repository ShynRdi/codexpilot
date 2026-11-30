#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
command -v gh >/dev/null || { echo 'Install GitHub CLI and authenticate first.' >&2; exit 1; }
gh auth status
command -v cargo >/dev/null || { echo 'Install stable Rust first.' >&2; exit 1; }
cargo fmt --all
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
if [[ -e .git ]]; then echo 'Existing git metadata; refusing to overwrite.' >&2; exit 1; fi
owner=$(gh api user --jq .login)
repo="$owner/codexpilot"
if gh repo view "$repo" >/dev/null 2>&1; then echo "Repository already exists: $repo; refusing to modify it." >&2; exit 1; fi
printf 'Create new PRIVATE GitHub repository %s and push this source? [y/N] ' "$repo"
read -r answer
[[ "$answer" == y || "$answer" == Y ]] || exit 1
git init -b main
git add Cargo.toml Cargo.lock .gitignore README.md ROADMAP.md AGENTS.md src tests docs scripts .github
git commit -m 'Initialize Rust core and phase 0/1 acceptance gates'
gh repo create "$repo" --private --source=. --remote=origin --push
gh repo view "$repo" --json url,visibility,defaultBranchRef
