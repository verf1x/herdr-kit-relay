#!/bin/bash
# Run only on a fresh test VM with systemd.
set -euo pipefail
binary=$(realpath "$1")
next=$(realpath "${2:-$1}")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=site.example \
  -addext subjectAltName=DNS:site.example -keyout "$tmp/key" -out "$tmp/cert" 2>/dev/null
mkdir "$tmp/site"
archive() {
  echo "$1" > "$tmp/site/index.html"
  tar czf "$tmp/pwa.tar.gz" -C "$tmp/site" index.html
}
check() {
  curl -fsS --noproxy '*' --cacert "$tmp/cert" --resolve site.example:443:127.0.0.1 https://site.example/ | grep -Fx "$1"
}
archive shop
bash relayctl setup site.example "$tmp/cert" "$tmp/key" "$binary" "$tmp/pwa.tar.gz"
bash relayctl status
bash relayctl doctor
bash relayctl logs
check shop
bash relayctl update "$next"
check shop
test "$(/opt/herdr-relay/current/herdr-relay --version)" = "$("$next" --version)"
bash relayctl rollback
check shop
test "$(/opt/herdr-relay/current/herdr-relay --version)" = "$("$binary" --version)"
archive site
bash relayctl update "$binary" "$tmp/pwa.tar.gz"
check site
printf '#!/bin/sh\n[ "$1" = --version ]\n' > "$tmp/broken"
if bash relayctl update "$tmp/broken"; then exit 1; fi
check site
bash relayctl rollback
check shop
echo "VM-PASS"
