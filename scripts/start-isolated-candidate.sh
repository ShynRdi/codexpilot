#!/usr/bin/env bash
set -Eeuo pipefail
umask 077

fail() { printf 'candidate: %s\n' "$*" >&2; exit 1; }
trap 'printf "candidate failed at line %s\n" "$LINENO" >&2' ERR
(( $# == 7 )) || fail "usage: $0 ARCHIVE SHA256 COMMIT CONFIG TLS_CERT TLS_KEY TRUSTED_CA"
archive=$1 digest=$2 commit=$3 config=$4 cert=$5 key=$6 ca=$7
state=${CANDIDATE_STATE:?set CANDIDATE_STATE}
ip=${CANDIDATE_IP:?set CANDIDATE_IP}
endpoint=https://$ip:18443
production=https://$ip:8443
for tool in curl sha256sum tar openssl python3 flock ss realpath; do
  command -v "$tool" >/dev/null || fail "missing dependency $tool"
done
[[ "$commit" =~ ^[a-f0-9]{40}$ && "$digest" =~ ^[a-f0-9]{64}$ ]] || fail "invalid commit or checksum"
[[ "$state" == /tmp/cp-* && "$(realpath "$state")" == "$state" && -O "$state" ]] ||
  fail "candidate directory is missing or unsafe"
[[ "$config" == "$state/"* && "$(realpath "$config")" == "$config" && -O "$config" ]] ||
  fail "configuration must be a user-owned file inside the candidate state directory"
for path in "$archive" "$config" "$cert" "$key" "$ca"; do
  [[ -f "$path" && -r "$path" ]] || fail "required input is missing or unreadable"
done
archive=$(realpath "$archive")
openssl x509 -in "$cert" -checkend 86400 -noout || fail "candidate certificate expires within 24 hours"
curl --silent --show-error --fail --max-time 8 --cacert "$ca" "$production/healthz" >/dev/null ||
  fail "production health check failed"
[[ "$(sha256sum "$archive" | cut -d' ' -f1)" == "$digest" ]] || fail "archive checksum mismatch"
exec 9>"$state/.candidate-launch.lock"
flock -n 9 || fail "another candidate launcher is active"
[[ -z "$(ss -H -ltn 'sport = :18443')" ]] || fail "stop the active candidate before taking a backup"

backup=$(mktemp /tmp/codexpilot-candidate-backup.XXXXXXXX.tar.gz)
tar -czf "$backup" --exclude=.candidate-launch.lock -C "$(dirname "$state")" "$(basename "$state")"
printf 'Candidate backup %s\n' "$backup"
install_root=$(mktemp -d "$state/install.XXXXXXXX")
printf '%s  %s\n' "$digest" "$(basename "$archive")" > "$install_root/SHA256SUMS"
tar -xzf "$archive" -C "$install_root" --wildcards '*/scripts/install.sh'
installer=("$install_root"/codexpilot-*/scripts/install.sh)
[[ ${#installer[@]} == 1 && -f "${installer[0]}" ]] || fail "archive installer is missing"
bash "${installer[0]}" --artifact "$archive" --checksums "$install_root/SHA256SUMS" \
  --prefix "$install_root/opt" --bin-dir "$install_root/bin" --service-dir "$install_root/service" --no-service
root=$install_root/opt/current
[[ "$("$root/codexpilot" release-id)" == "$commit" &&
   "$(cat "$root/RELEASE_ID")" == "$commit" &&
   "$(cat "$root/web/dist/RELEASE_ID")" == "$commit" ]] || fail "installed release identity mismatch"

log=$install_root/server.log
printf 'Server log %s\n' "$log"
CODEXPILOT_TRUSTED_ORIGINS="$endpoint" "$root/codexpilot" serve \
  --bind "$ip:18443" --config "$config" --web-dir "$root/web/dist" \
  --tls-cert "$cert" --tls-key "$key" >"$log" 2>&1 &
child=$!
cleanup() { kill -TERM "$child" 2>/dev/null || true; wait "$child" 2>/dev/null || true; }
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
health=
for (( attempt=0; attempt<20; attempt++ )); do
  kill -0 "$child" 2>/dev/null || fail "server exited, see $log"
  if health=$(curl -fsS --max-time 2 --cacert "$ca" "$endpoint/healthz" 2>/dev/null); then break; fi
  sleep 0.5
done
python3 -c 'import json,sys; h=json.loads(sys.argv[1]); sys.exit(not (h.get("ok") is True and h.get("releaseId")==sys.argv[2]))' \
  "$health" "$commit" || fail "candidate health or release verification failed, see $log"
curl -fsS --max-time 8 --cacert "$ca" "$endpoint/" >/dev/null || fail "frontend unavailable, see $log"
printf '%s\nCandidate running at %s. Press Ctrl-C to stop.\n' "$health" "$endpoint"
wait "$child"
