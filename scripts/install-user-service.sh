#!/usr/bin/env bash
set -euo pipefail

repo_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
test -x "$repo_dir/target/release/codexpilot"
test -d "$repo_dir/web/dist"

systemctl --user link "$repo_dir/deploy/codexpilot.service"
systemctl --user daemon-reload
systemctl --user enable --now codexpilot.service
systemctl --user --no-pager --full status codexpilot.service

user_home=$(getent passwd "$(id -u)" | cut -d: -f6)
if [ -x "$user_home/.local/bin/caddy" ] && [ -f "$user_home/.config/codexpilot/Caddyfile" ] && [ -f "$user_home/.config/codexpilot/caddy.env" ]; then
  systemctl --user link "$repo_dir/deploy/codexpilot-caddy.service"
  systemctl --user daemon-reload
  systemctl --user enable --now codexpilot-caddy.service
  systemctl --user --no-pager --full status codexpilot-caddy.service
else
  echo "Caddy HTTPS proxy not installed/configured; CodexPilot remains loopback-only."
fi
