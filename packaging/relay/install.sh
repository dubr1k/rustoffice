#!/bin/sh
# Установка уже собранного сервера. Cargo запускает обычный пользователь.
set -eu
umask 022
cd "$(dirname "$0")/../.."

fail() {
    echo "$*" >&2
    exit 1
}

case "$#:${1:-}" in
    1:--update) update=yes ;;
    1:*:*|2:*:*) update=no ;;
    *) fail "Usage: $0 PUBLIC_HOST:PORT [LISTEN_IP:PORT] | --update" ;;
esac

[ "$(id -u)" -eq 0 ] || fail "Run this installer as root."
[ -d /run/systemd/system ] || fail "This installer needs Linux with systemd."
command -v systemctl >/dev/null || fail "Missing systemctl."
program=target/release/rustoffice-relay
[ -x "$program" ] || fail "Run cargo build --locked --release -p rustoffice-relay first."
bin=/usr/local/bin/rustoffice-relay
conf=/etc/rustoffice-relay/relay.conf
unit=/etc/systemd/system/rustoffice-relay.service
docs=/usr/local/share/doc/rustoffice-relay

if [ "$update" = yes ]; then
    [ -f "$unit" ] && [ -x "$bin" ] || fail "Install RustOffice Relay first."
    "$program" check --config "$conf"
else
    for path in "$bin" "$conf" "$unit"; do
        if [ -e "$path" ] || [ -L "$path" ]; then
            fail "Found $path. For an existing installation use --update."
        fi
    done
    # Служба запускается без прав на привилегированные порты.
    listen=${2:-$1}
    port=${listen##*:}
    case "$port" in
        ''|*[!0-9]*) fail "Specify a TCP port." ;;
    esac
    [ "$port" -ge 1024 ] || fail "Use a listening port from 1024 to 65535."
    install -d -m 700 /etc/rustoffice-relay
    if [ "$#" -eq 2 ]; then
        "$program" init --config "$conf" --public "$1" --listen "$2"
    else
        "$program" init --config "$conf" --public "$1"
    fi
fi

mkdir -p /usr/local/bin
install -d -m 755 "$docs"
install -m 644 LICENSE NOTICE packaging/relay/README.md "$docs/"
if [ -f THIRD-PARTY-NOTICES.txt ]; then
    install -m 644 THIRD-PARTY-NOTICES.txt "$docs/"
fi
install -m 644 packaging/relay/rustoffice-relay.service "$unit"
staged=$(mktemp "$bin.XXXXXX")
trap 'rm -f -- "$staged"' EXIT
install -m 755 "$program" "$staged"
mv "$staged" "$bin"
trap - EXIT

systemctl daemon-reload
if [ "$update" = yes ]; then
    systemctl try-restart rustoffice-relay.service
else
    systemctl enable --now rustoffice-relay.service
fi
echo "Check status with systemctl status rustoffice-relay.service"
echo "Read the private host profile with sudo $bin profile --config $conf"
