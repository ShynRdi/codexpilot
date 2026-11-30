#!/usr/bin/env bash
set -euo pipefail

repo_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
test -x "$repo_dir/target/release/codexpilot"
test -d "$repo_dir/web/dist"

systemctl --user link "$repo_dir/deploy/codexpilot.service"
systemctl --user daemon-reload
systemctl --user enable --now codexpilot.service
systemctl --user --no-pager --full status codexpilot.service
