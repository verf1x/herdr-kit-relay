#!/bin/bash
# Run only on a fresh test VM with systemd.
set -euo pipefail
binary=$(realpath "$1")
next=$(realpath "$2")
test "$("$binary" --version)" != "$("$next" --version)"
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
running() {
  local pid
  pid=$(systemctl show -p MainPID --value herdr-relay)
  test "$pid" -gt 0
  cmp "$1" "/proc/$pid/exe"
  timeout 5 bash -c '
    exec 3<>/dev/tcp/127.0.0.1/18740
    printf "{\"v\":2,\"route\":\"%064d\",\"offer\":null}\n" 1 >&3
    read -r reply <&3 && [[ $reply == *\"registered\":true* ]]
  '
}
failed_setup() {
  if bash relayctl setup site.example "$tmp/cert" "$1" "$2" "$tmp/pwa.tar.gz"; then exit 1; fi
  test ! -e /opt/herdr-relay
  test ! -e /etc/systemd/system/herdr-relay.service
  test ! -e /etc/nginx/conf.d/herdr-relay.conf
  if systemctl is-active --quiet herdr-relay; then exit 1; fi
  test ! -L /etc/systemd/system/multi-user.target.wants/herdr-relay.service
  nginx -t
}
archive shop
printf '#!/bin/sh\n[ "$1" = --version ]\n' > "$tmp/broken"
failed_setup "$tmp/cert" "$binary"
failed_setup "$tmp/key" "$tmp/broken"
bash relayctl setup site.example "$tmp/cert" "$tmp/key" "$binary" "$tmp/pwa.tar.gz"
bash relayctl status
bash relayctl doctor
bash relayctl logs
check shop
running "$binary"
bash relayctl update "$next"
check shop
running "$next"
bash relayctl rollback
check shop
running "$binary"
archive site
bash relayctl update "$binary" "$tmp/pwa.tar.gz"
check site
if bash relayctl update "$tmp/broken"; then exit 1; fi
check site
bash relayctl rollback
check shop
echo "VM-PASS"
