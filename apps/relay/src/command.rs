//! Обычные команды подходят для автоматизации. Диалог открывается только
//! в терминале. В вывод команд проверки закрытый профиль не попадает.

#[path = "cli_text.rs"]
mod text;

use std::ffi::OsString;
use std::io::{self, ErrorKind, IsTerminal, Write};
use std::path::Path;

use ro_relay::{Endpoint, Server};

use crate::config::Config;
use crate::language::Language;
use crate::service::{self, Action, DEFAULT_CONFIG};
use crate::{probe, tui};

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, message)
}

fn usage(lang: Language) -> io::Error {
    invalid(lang.pick(
        "Некорректные параметры. См. rustoffice-relay --help.",
        "Invalid arguments. See rustoffice-relay --help.",
    ))
}

/// Определяем язык даже для ошибок в параметрах, стоящих до --lang.
/// Флаг остаётся на месте, чтобы не склеить имя параметра с чужим значением.
fn language(args: &[OsString]) -> io::Result<Language> {
    let default = Language::select(None)?;
    let mut flags = args.iter().enumerate().filter(|(_, s)| *s == "--lang");
    let Some((index, _)) = flags.next() else {
        return Ok(default);
    };
    let lang = args
        .get(index + 1)
        .and_then(|value| value.to_str())
        .and_then(|value| Language::select(Some(value)).ok())
        .ok_or_else(|| {
            invalid(default.pick(
                "Укажите --lang ru или --lang en.",
                "Use --lang ru or --lang en.",
            ))
        })?;
    if flags.next().is_some() {
        return Err(invalid(
            lang.pick("Укажите --lang один раз.", "Specify --lang only once."),
        ));
    }
    Ok(lang)
}

#[derive(Default)]
struct Options {
    path: Option<OsString>,
    public: Option<String>,
    listen: Option<String>,
    yes: bool,
}

impl Options {
    fn parse(
        action: &str,
        mut args: impl Iterator<Item = OsString>,
        lang: Language,
    ) -> io::Result<Self> {
        let mut options = Self::default();
        let confirm = matches!(action, "rotate-key" | "stop" | "restart");
        while let Some(flag) = args.next() {
            if flag == "--yes" && confirm && !options.yes {
                options.yes = true;
                continue;
            }
            let value = args.next().ok_or_else(|| usage(lang))?;
            if value.is_empty() || value.as_encoded_bytes().starts_with(b"--") {
                return Err(usage(lang));
            }
            let addresses = matches!(action, "init" | "set");
            let slot = match flag.to_str() {
                Some("--lang") => continue,
                Some("--config")
                    if options.path.is_none()
                        && !matches!(action, "--help" | "-h" | "--version") =>
                {
                    options.path = Some(value);
                    continue;
                }
                Some("--public") if addresses => &mut options.public,
                Some("--listen") if addresses => &mut options.listen,
                _ => return Err(usage(lang)),
            };
            if slot
                .replace(value.into_string().map_err(|_| usage(lang))?)
                .is_some()
            {
                return Err(usage(lang));
            }
        }
        if confirm && !options.yes {
            return Err(invalid(lang.pick(
                "Действие может прервать сеансы. Добавьте --yes для подтверждения.",
                "This action can disrupt active sessions. Add --yes to confirm.",
            )));
        }
        if action == "init" && options.public.is_none() {
            return Err(invalid(lang.pick(
                "Укажите публичный адрес через --public ДОМЕН:ПОРТ.",
                "Specify a public address with --public HOST:PORT.",
            )));
        }
        if action == "set" && options.public.is_none() && options.listen.is_none() {
            return Err(invalid(lang.pick(
                "Укажите --public или --listen.",
                "Specify --public or --listen.",
            )));
        }
        if options
            .public
            .as_deref()
            .is_some_and(|s| Endpoint::new(s).is_none())
        {
            return Err(invalid(lang.pick(
                "Некорректный адрес --public. Ожидается ДОМЕН:ПОРТ или IP:ПОРТ.",
                "Invalid --public address. Expected HOST:PORT.",
            )));
        }
        Ok(options)
    }
}

/// Служба из комплекта работает без права на привилегированные порты.
pub fn validate_listener(path: &Path, config: &Config) -> io::Result<()> {
    if path.as_os_str() == DEFAULT_CONFIG && config.listen.port() < 1024 {
        return Err(invalid(
            "the installed service needs a local port of 1024 or higher",
        ));
    }
    Ok(())
}

pub fn run(args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let args: Vec<_> = args.collect();
    let lang = language(&args)?;
    let mut args = args.into_iter().peekable();
    if args.peek().is_some_and(|s| s == "--lang") {
        args.next();
        args.next();
    }
    let first = args.next().unwrap_or_else(|| {
        if io::stdin().is_terminal() && io::stdout().is_terminal() {
            "tui".into()
        } else {
            "--help".into()
        }
    });
    let action = first.to_str().ok_or_else(|| usage(lang))?;
    let options = Options::parse(action, args, lang)?;
    let path = options
        .path
        .as_deref()
        .map(Path::new)
        .unwrap_or_else(|| Path::new(DEFAULT_CONFIG));
    if matches!(action, "tui" | "setup") {
        return tui::run(path, lang, action == "setup");
    }
    execute(action, &options, path, lang)
}

fn execute(action: &str, options: &Options, path: &Path, lang: Language) -> io::Result<()> {
    let public = options.public.as_deref();
    let listen = options.listen.as_deref();
    let file_error = |e: io::Error| io::Error::new(e.kind(), lang.file_error(e.kind()));
    let output_error = |e: io::Error| {
        io::Error::new(
            e.kind(),
            lang.pick("Ошибка вывода.", "Cannot write output."),
        )
    };
    let config_error = |e: io::Error| {
        let message = if e.kind() == ErrorKind::InvalidInput {
            lang.pick(
                "Некорректный адрес --listen. Укажите IP:ПОРТ.",
                "Invalid --listen address. Specify IP:PORT.",
            )
        } else {
            lang.pick(
                "Не удалось создать ключ Relay.",
                "Cannot generate the Relay key.",
            )
        };
        io::Error::new(e.kind(), message)
    };
    let validate = |config: &Config| {
        validate_listener(path, config).map_err(|_| {
            invalid(lang.pick(
                "Для службы укажите локальный порт от 1024.",
                "The installed service needs a local port of 1024 or higher.",
            ))
        })
    };
    match action {
        "--help" | "-h" => {
            return writeln!(io::stdout(), "{}", text::help(lang)).map_err(output_error);
        }
        "--version" => {
            return writeln!(
                io::stdout(),
                "rustoffice-relay {}",
                env!("CARGO_PKG_VERSION")
            )
            .map_err(output_error);
        }
        "init" => {
            let config =
                Config::new(public.ok_or_else(|| usage(lang))?, listen).map_err(config_error)?;
            validate(&config)?;
            config.save(path, None).map_err(|e| {
                if e.kind() == ErrorKind::AlreadyExists {
                    io::Error::new(
                        e.kind(),
                        lang.pick(
                            "Файл настроек уже существует. Используйте set или tui.",
                            "Configuration already exists. Use set or tui.",
                        ),
                    )
                } else {
                    file_error(e)
                }
            })?;
            let message = lang.pick(
                "Закрытый файл настроек создан. Для просмотра профиля выполните profile в приватном терминале.",
                "Private configuration created. Use the profile command in a private terminal.",
            );
            return writeln!(io::stdout(), "{message}").map_err(output_error);
        }
        "start" | "stop" | "restart" => {
            let operation = match action {
                "start" => Action::Start,
                "stop" => Action::Stop,
                _ => Action::Restart,
            };
            if operation != Action::Stop {
                validate(&Config::load(path).map_err(file_error)?)?;
            }
            service::apply(path, operation).map_err(|e| text::service(lang, e.kind()))?;
            return writeln!(io::stdout(), "systemd={:?}", service::state(path))
                .map_err(output_error);
        }
        "check" | "status" | "probe" | "profile" | "serve" | "set" | "rotate-key" => (),
        _ => return Err(usage(lang)),
    }
    let config = if action == "serve" {
        Config::load_listener(path)
    } else {
        Config::load(path)
    }
    .map_err(file_error)?;
    match action {
        "set" | "rotate-key" => {
            let next = if action == "rotate-key" {
                config.rotated()
            } else {
                config.edited(public, listen)
            }
            .map_err(config_error)?;
            validate(&next)?;
            if next == config {
                return writeln!(
                    io::stdout(),
                    "{}",
                    lang.pick("Изменений нет.", "Configuration unchanged.")
                )
                .map_err(output_error);
            }
            next.save(path, Some(&config)).map_err(file_error)?;
            let message =
                if next.listen != config.listen || next.profile.key() != config.profile.key() {
                    lang.pick(
                        "Сохранено. Перезапустите Relay для применения изменений.",
                        "Saved. Restart Relay to apply changes.",
                    )
                } else {
                    lang.pick("Настройки сохранены.", "Configuration saved.")
                };
            writeln!(io::stdout(), "{message}").map_err(output_error)?;
            if next.profile != config.profile {
                writeln!(
                    io::stdout(),
                    "{}",
                    lang.pick(
                        "Передайте ведущим новый закрытый профиль.",
                        "Distribute the new private profile to hosts."
                    )
                )
                .map_err(output_error)?;
            }
            Ok(())
        }
        "check" | "status" => {
            validate(&config)?;
            writeln!(
                io::stdout(),
                "OK  public={}  listen={}",
                config.profile.endpoint(),
                config.listen
            )
            .map_err(output_error)?;
            if action == "status" {
                writeln!(io::stdout(), "systemd={:?}", service::state(path))
                    .map_err(output_error)?;
            }
            Ok(())
        }
        "probe" => {
            probe::check(&config)
                .map_err(|e| io::Error::new(e.kind(), lang.probe_error(e.kind())))?;
            writeln!(
                io::stdout(),
                "{}",
                lang.pick(
                    "OK  Локальный обмен в обе стороны прошёл. Внешний доступ не проверялся.",
                    "OK  Local two-way relay test passed. External access was not tested."
                )
            )
            .map_err(output_error)
        }
        "profile" => writeln!(io::stdout(), "{}", config.profile.code()).map_err(output_error),
        "serve" => {
            let server = Server::start(config.listen, *config.profile.key())
                .map_err(|e| text::listener(lang, e.kind()))?;
            writeln!(
                io::stderr(),
                "{} {}",
                lang.pick("Сервер слушает", "Listening on"),
                server.local_addr()
            )
            .map_err(output_error)?;
            if crate::daemon::credential(path) {
                crate::daemon::ready().map_err(|e| {
                    io::Error::new(
                        e.kind(),
                        lang.pick(
                            "Не удалось сообщить systemd о готовности службы.",
                            "Could not notify systemd that Relay is ready.",
                        ),
                    )
                })?;
            }
            server.run().map_err(|e| {
                io::Error::new(
                    e.kind(),
                    lang.pick(
                        "Сервер Relay остановился из-за ошибки сети.",
                        "Relay stopped after a network error.",
                    ),
                )
            })
        }
        _ => Err(usage(lang)),
    }
}
