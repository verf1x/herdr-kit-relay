#!/bin/bash
set -euo pipefail
export DOMAIN=site.example BUNDLE=$(mktemp -d)
chmod 755 "$BUNDLE"
install -m755 "$1" "$BUNDLE/herdr-relay"
mkdir "$BUNDLE/site"
if [[ -n ${2:-} ]]; then
  bash relayctl unpack "$2" "$BUNDLE/site"
else
  echo shop > "$BUNDLE/site/index.html"
fi
# Test the unmodified command in its own network namespace.
echo 'services: {relay: {network_mode: none}}' > "$BUNDLE/test.yml"
export COMPOSE_PROJECT_NAME=relaytest$$
export COMPOSE_FILE="compose.yaml:$BUNDLE/test.yml"
trap 'docker compose down; rm -rf "$BUNDLE"' EXIT
docker compose up -d
docker compose exec -T relay bash -c '
  exec 3<>/dev/tcp/127.0.0.1/18740
  exec 4<>/dev/tcp/127.0.0.1/8741
  printf "GET / HTTP/1.1\r\nHost: site.example\r\nConnection: close\r\n\r\n" >&4
  grep "HTTP/1.1 200" <&4
'
