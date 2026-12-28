# Herdr Kit Relay

English · [Русский](README.ru.md)

The Rust relay serves the [PWA](https://github.com/verf1x/herdr-kit-mobile) and routes encrypted WebSocket messages through each [Kit](https://github.com/verf1x/herdr-kit) computer's SSH connection. The VPS serves executable client code, so use a server you trust. Pairing keys and chat history stay off the relay. After a restart, computers register their routes again and phones reconnect with their existing keys.

## Build and test

Use stable Rust on Linux. No sibling repositories or Node.js are required.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
bash tests/compose.sh target/release/herdr-relay
```

The socket test uses loopback ports 28740 and 28741. It covers v2 host and pairing routes, concurrent sessions, disconnects, revocation codes, restart and legacy v1 routing. Compose tests run in an isolated network. On a disposable Ubuntu VM with the packages below, run `sudo bash tests/install.sh target/release/herdr-relay second-binary` to test TLS and rollback. Use two builds with distinct versions. The test compares the running executable to each build and registers the same route after each restart. It installs services and uses a temporary test certificate.

## Install on Ubuntu 24.04

Prepare a DNS name, an existing TLS certificate chain and its private key, and SSH access with TCP forwarding to `127.0.0.1:18740`. Allow HTTPS on port 443. Keep ports 8741 and 18740 private. Verify the binary and the flat `pwa.tar.gz` archive against trusted checksums before setup or updates. Run the following in the directory containing `relayctl`, the Linux binary and the archive.

```sh
sudo apt-get update
sudo apt-get install nginx curl openssl python3 util-linux
sudo bash relayctl setup site.example /etc/ssl/site.pem /etc/ssl/private/site.key ./herdr-relay pwa.tar.gz
sudo bash relayctl status
sudo bash relayctl doctor
sudo bash relayctl logs
```

Setup installs a systemd service under a dynamic user, writes `/etc/nginx/conf.d/herdr-relay.conf` and stores releases in `/opt/herdr-relay`. If setup fails, it removes its service, nginx configuration and release directory so you can retry. Renew certificates separately and reload nginx. Doctor checks both services, nginx syntax, local HTTPS with the configured hostname and the SSH forwarding port. Verify external DNS, SSH and pairing from Kit separately. Set the origin in Kit to `https://site.example` and use the same domain on the phone.

## Update or roll back

```sh
sudo bash relayctl update ./new-herdr-relay
sudo bash relayctl update ./new-herdr-relay pwa.tar.gz
sudo bash relayctl rollback
```

The first command keeps the current PWA. The second replaces both components. Each switch restarts the relay and runs doctor. A failed check restores the previous release. Rollback swaps the two most recent successful releases. Keep a compatible v2 gateway and client during the switch. Older release directories remain on disk.

## Docker Compose on Linux

Use this instead of the systemd service with an existing TLS proxy. The container shares the host network and listens only on loopback. Configure nginx as in the `server` block in [relayctl](relayctl), replacing the hostname and certificate paths. Preserve the Host and Upgrade headers for `/socket`.

```sh
mkdir -p bundle-1/site
install -m755 ./herdr-relay bundle-1/herdr-relay
bash relayctl unpack pwa.tar.gz bundle-1/site
export DOMAIN=site.example BUNDLE="$PWD/bundle-1"
docker compose up -d
docker compose logs relay
```

Use a new readable bundle directory for each update. Change `BUNDLE` and run `docker compose up -d` again. Select the previous directory to roll back.
