#!/bin/sh
# Установка уже собранного сервера. Cargo запускает обычный пользователь.
set -eu
umask 022
cd "$(dirname "$0")/../.."

case "${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}" in
    en*) lang=en ;;
    *) lang=ru ;;
esac

message() {
    if [ "$lang" = en ]; then
        printf '%s\n' "$2"
    else
        printf '%s\n' "$1"
    fi
}

fail() {
    message "$1" "$2" >&2
    exit 1
}

usage() {
    message "Установка RustOffice Relay" "Install RustOffice Relay"
    printf '%s\n' \
        '  sh packaging/relay/install.sh [--lang ru|en]' \
        '  sh packaging/relay/install.sh [--lang ru|en] PUBLIC_HOST:PORT [LISTEN_IP:PORT]' \
        '  sh packaging/relay/install.sh [--lang ru|en] --update' ''
    message 'Без аргументов откроется мастер настройки в терминале.
Для установки без мастера укажите публичный адрес и при необходимости
локальный адрес. --update обновляет службу с сохранением профиля.' \
        'With no arguments, start the interactive setup wizard.
To skip the wizard, supply the public address and optionally the local
listening address. --update upgrades the service and keeps the profile.'
}

if [ "${1:-}" = --lang ]; then
    case "${2:-}" in
        ru|en) lang=$2; shift 2 ;;
        *) fail "Укажите --lang ru или --lang en." "Specify --lang ru or --lang en." ;;
    esac
fi

case "$#:${1:-}" in
    1:--help|1:-h) usage; exit 0 ;;
    0:) mode=wizard ;;
    1:--update) mode=update ;;
    1:*:*|2:*:*) mode=init ;;
    *) usage >&2; exit 1 ;;
esac

if [ "$mode" = wizard ]; then
    [ -t 0 ] && [ -t 1 ] || fail \
        "Для мастера нужен терминал. В скрипте укажите публичный адрес HOST:PORT." \
        "The wizard needs a terminal. For scripts, specify the public address HOST:PORT."
fi
[ "$(id -u)" -eq 0 ] || fail "Запустите установщик с правами root." "Run this installer as root."
[ -d /run/systemd/system ] || fail "Нужен Linux с systemd." "This installer needs Linux with systemd."
command -v systemctl >/dev/null || fail "Не найдена команда systemctl." "Cannot find systemctl."
program=target/release/rustoffice-relay
[ -x "$program" ] || fail \
    "Сначала выполните cargo build --locked --release -p rustoffice-relay." \
    "Run cargo build --locked --release -p rustoffice-relay first."
bin=/usr/local/bin/rustoffice-relay
conf=/etc/rustoffice-relay/relay.conf
unit=/etc/systemd/system/rustoffice-relay.service
docs=/usr/local/share/doc/rustoffice-relay

if [ "$mode" = update ]; then
    [ -f "$unit" ] && [ -x "$bin" ] || fail \
        "Сначала установите RustOffice Relay." "Install RustOffice Relay first."
    "$program" check --config "$conf" --lang "$lang"
else
    for path in "$bin" "$conf" "$unit"; do
        if [ -e "$path" ] || [ -L "$path" ]; then
            fail "Путь $path уже занят. Для обновления используйте --update." \
                "Found $path. For an existing installation use --update."
        fi
    done
    if [ "$mode" = init ]; then
        # Служба запускается без прав на привилегированные порты.
        listen=${2:-$1}
        port=${listen##*:}
        case "$port" in
            ''|*[!0-9]*|??????*) fail "Укажите TCP-порт." "Specify a TCP port." ;;
        esac
        [ "$port" -ge 1024 ] && [ "$port" -le 65535 ] || fail \
            "Для службы нужен локальный порт от 1024 до 65535." \
            "Use a listening port from 1024 to 65535."
    fi
    install -d -m 700 /etc/rustoffice-relay
    if [ "$mode" = wizard ]; then
        "$program" setup --config "$conf" --lang "$lang"
    elif [ "$#" -eq 2 ]; then
        "$program" init --config "$conf" --public "$1" --listen "$2" --lang "$lang"
    else
        "$program" init --config "$conf" --public "$1" --lang "$lang"
    fi
    [ -s "$conf" ] || fail "Настройки не сохранены. Установка остановлена." \
        "No configuration was saved. Installation stopped."
fi

mkdir -p /usr/local/bin
install -d -m 755 "$docs"
install -m 644 LICENSE NOTICE packaging/relay/README.md packaging/relay/README.en.md "$docs/"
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
if [ "$mode" = update ]; then
    systemctl try-restart rustoffice-relay.service
    message "RustOffice Relay обновлён. Профиль сохранён." "RustOffice Relay updated. The profile was preserved."
else
    if ! systemctl start rustoffice-relay.service; then
        systemctl stop rustoffice-relay.service || true
        fail "Служба не запустилась. Настройки сохранены. Проверьте порт и журнал. После исправления выполните systemctl enable --now rustoffice-relay.service" \
            "Service failed to start. Settings were saved. Check the port and logs. After fixing the issue run systemctl enable --now rustoffice-relay.service"
    fi
    systemctl enable rustoffice-relay.service
    message "RustOffice Relay установлен. Автозапуск включён." "RustOffice Relay installed. Autostart is enabled."
fi
message "Проверка службы и управление профилем" "Check the service and manage the profile"
printf '  sudo %s tui --lang %s\n' "$bin" "$lang"
