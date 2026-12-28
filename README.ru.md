# Herdr Kit Relay

[English](README.md) · Русский

Ретранслятор на Rust раздаёт [PWA](https://github.com/verf1x/herdr-kit-mobile) и пересылает зашифрованные сообщения WebSocket по SSH-соединению каждого компьютера с [Kit](https://github.com/verf1x/herdr-kit). VPS отдаёт браузеру исполняемый код, поэтому выбирайте сервер, которому доверяете. Ретранслятор не хранит ключи привязки и историю чатов. После перезапуска компьютеры заново регистрируют маршруты, а телефоны подключаются с прежними ключами.

## Сборка и проверка

Нужны Linux и стабильный Rust. Соседние репозитории и Node.js не требуются.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
bash tests/compose.sh target/release/herdr-relay
```

Тест на локальных портах 28740 и 28741 проверяет постоянные и временные маршруты v2, параллельные сеансы, обрывы, коды отзыва, перезапуск и старые маршруты v1. Compose использует изолированную сеть. Для проверки TLS и отката выполните `sudo bash tests/install.sh target/release/herdr-relay второй-бинарник` на одноразовой виртуальной машине Ubuntu с пакетами из следующего раздела. Укажите две сборки с разными версиями. Тест сверит исполняемый файл запущенного процесса с каждой сборкой и заново зарегистрирует один и тот же маршрут после перезапуска. Он установит службы и выпустит временный сертификат.

## Установка на Ubuntu 24.04

Подготовьте доменное имя, цепочку сертификатов TLS, закрытый ключ и доступ по SSH с пробросом TCP на `127.0.0.1:18740`. Откройте порт 443 для HTTPS. Порты 8741 и 18740 оставьте закрытыми для внешних подключений. Перед установкой и обновлением сверьте контрольные суммы бинарника и архива `pwa.tar.gz` с доверенным источником. Выполните команды в каталоге с `relayctl`, бинарником для Linux и архивом PWA с файлами в корне.

```sh
sudo apt-get update
sudo apt-get install nginx curl openssl python3 util-linux
sudo bash relayctl setup site.example /etc/ssl/site.pem /etc/ssl/private/site.key ./herdr-relay pwa.tar.gz
sudo bash relayctl status
sudo bash relayctl doctor
sudo bash relayctl logs
```

Скрипт установит службу systemd с динамическим пользователем, запишет конфигурацию в `/etc/nginx/conf.d/herdr-relay.conf` и разместит версии в `/opt/herdr-relay`. При ошибке установки скрипт уберёт свою службу, конфигурацию nginx и каталог версий. После этого установку можно повторить. Настройте продление сертификатов и перезагрузку nginx отдельно. Команда doctor проверяет обе службы, синтаксис конфигурации nginx, локальный HTTPS с указанным доменом и порт для проброса по SSH. Внешний DNS, SSH и привязку проверьте из Kit. Укажите в Kit адрес `https://site.example` и откройте его на телефоне.

## Обновление и откат

```sh
sudo bash relayctl update ./new-herdr-relay
sudo bash relayctl update ./new-herdr-relay pwa.tar.gz
sudo bash relayctl rollback
```

Первая команда оставляет текущую PWA, вторая обновляет оба компонента. После переключения скрипт перезапускает ретранслятор и запускает doctor. Если проверка не пройдёт, скрипт вернёт прежнюю версию. Команда rollback меняет местами две последние рабочие версии. На время обновления оставьте совместимые с v2 шлюз и клиент. Каталоги более ранних версий остаются на диске.

## Docker Compose в Linux

Вместо службы systemd можно запустить контейнер за действующим TLS-прокси. Контейнер использует сеть хоста и слушает только локальные порты. Для nginx возьмите блок `server` из [relayctl](relayctl) и подставьте домен и пути к сертификату и ключу. Для `/socket` сохраните заголовки Host и Upgrade.

```sh
mkdir -p bundle-1/site
install -m755 ./herdr-relay bundle-1/herdr-relay
bash relayctl unpack pwa.tar.gz bundle-1/site
export DOMAIN=site.example BUNDLE="$PWD/bundle-1"
docker compose up -d
docker compose logs relay
```

Для каждой версии подготовьте отдельный каталог, доступный на чтение пользователю контейнера. Измените `BUNDLE` и снова выполните `docker compose up -d`. Для отката выберите предыдущий каталог.
