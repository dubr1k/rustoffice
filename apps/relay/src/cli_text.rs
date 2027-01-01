//! Текст команд, включая диагностику. Непроверенные параметры и содержимое
//! конфигурации никогда не подставляются в сообщения.
use std::io::{self, ErrorKind};

use crate::language::Language;

pub(super) fn help(lang: Language) -> &'static str {
    lang.pick(
        "RustOffice Relay  ·  Сервер совместной работы

  rustoffice-relay [--lang ru|en] [КОМАНДА] [ПАРАМЕТРЫ]

  Без команды   В терминале открывает панель, в конвейере выводит справку
  tui           Открыть панель управления
  setup         Создать конфигурацию с помощью мастера

Настройка
  init --public ДОМЕН:ПОРТ [--listen IP:ПОРТ]   Создать закрытый файл
  set [--public ДОМЕН:ПОРТ] [--listen IP:ПОРТ]  Изменить адреса, сохранив ключ
  check         Проверить файл без подключения к сети
  status        Показать адреса и состояние службы
  probe         Проверить локальный обмен через временную комнату
  profile       Вывести СЕКРЕТНЫЙ профиль ведущего в приватном терминале
  rotate-key --yes   Сменить ключ. Перезапустите Relay и обновите профили.

Служба
  start | restart --yes | stop --yes   Управлять службой systemd
  serve                                Запустить в текущем терминале
  --version                            Показать версию

Путь задаётся через --config ФАЙЛ. По умолчанию и для управления systemd
используется /etc/rustoffice-relay/relay.conf. Флаг --lang ru|en можно
поставить перед командой или после неё. По умолчанию сервер слушает
0.0.0.0 для имени и IPv4 или [::] для IPv6 на публичном порту. После
смены ключа или адреса прослушивания нужен перезапуск. Правила
межсетевого экрана не меняются.",
        "RustOffice Relay  ·  Self-hosted TCP relay

  rustoffice-relay [--lang ru|en] [COMMAND] [OPTIONS]

  No command    Open the dashboard in a terminal or print help in a pipe
  tui           Configure and manage an installed relay
  setup         Create a configuration with a wizard

Configuration
  init --public HOST:PORT [--listen IP:PORT]   Create a new private file
  set [--public HOST:PORT] [--listen IP:PORT]  Change addresses, keep the key
  check         Validate the file without opening a socket
  status        Show public address, listener and service state
  probe         Test a running relay locally with a temporary room
  profile       Print the SECRET host profile in a private terminal
  rotate-key --yes   Replace the host key. Restart and reissue profiles.

Service
  start | restart --yes | stop --yes   Control the installed systemd unit
  serve                                Run in the foreground
  --version                            Show the version

Use --config FILE to select a configuration. Only the default path
/etc/rustoffice-relay/relay.conf controls systemd. Put --lang ru|en before
or after the command. The default listener uses the public port on
0.0.0.0 for a hostname or IPv4, or [::] for an IPv6 address.
Restart after changing the key or listener. Firewall rules are unchanged.",
    )
}

pub(super) fn service(lang: Language, kind: ErrorKind) -> io::Error {
    let text = match kind {
        ErrorKind::InvalidInput => lang.pick(
            "Управление через systemd доступно только для /etc/rustoffice-relay/relay.conf.",
            "systemd controls only /etc/rustoffice-relay/relay.conf."),
        ErrorKind::NotFound => lang.pick(
            "Сначала установите службу rustoffice-relay.service.",
            "Install rustoffice-relay.service first."),
        ErrorKind::Unsupported => lang.pick(
            "Не удалось запросить состояние rustoffice-relay.service через systemd.",
            "Cannot query rustoffice-relay.service with systemd."),
        ErrorKind::TimedOut => lang.pick(
            "Истекло время ожидания systemctl. Перед повтором проверьте состояние службы.",
            "systemctl timed out. Check the service state before retrying."),
        _ => lang.pick(
            "Ошибка systemctl. Проверьте права и журнал через journalctl -u rustoffice-relay.service.",
            "systemctl failed. Check permissions and journalctl -u rustoffice-relay.service."),
    };
    io::Error::new(kind, text)
}

pub(super) fn listener(lang: Language, kind: ErrorKind) -> io::Error {
    let text = match kind {
        ErrorKind::AddrInUse => lang.pick(
            "Порт уже занят. Проверьте запущенные службы.",
            "Port is in use. Check running services.",
        ),
        ErrorKind::AddrNotAvailable => lang.pick(
            "Адрес прослушивания недоступен на этом сервере.",
            "Listener address is unavailable on this server.",
        ),
        ErrorKind::PermissionDenied => lang.pick(
            "Нет прав на открытие порта.",
            "Permission denied when opening the port.",
        ),
        _ => lang.pick("Не удалось открыть порт Relay.", "Cannot start listener."),
    };
    io::Error::new(kind, text)
}
