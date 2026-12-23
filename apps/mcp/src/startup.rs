//! Запуск сервера.

use std::ffi::OsString;
use std::io::{Write, stderr, stdin, stdout};
use std::path::PathBuf;

use ro_agent_access::{Access, Engine, Failure, Settings, read_passwords};
use ro_arguments::{ArgumentError, Arguments, Flag, describe};
use ro_codecs::Limits;
use ro_commands::ErrorCode;
use ro_i18n::{Language, Localize, Phrase};

use crate::server::Server;

const FOLDER: Phrase = Phrase::new("папка", "folder");

const FLAGS: &[Flag] = &[
    Flag::with(
        "read",
        FOLDER,
        Phrase::new(
            "разрешить чтение из папки, можно повторять",
            "allow reading from a folder, repeatable",
        ),
    ),
    Flag::with(
        "write",
        FOLDER,
        Phrase::new(
            "разрешить запись копий в папку, можно повторять",
            "allow writing copies to a folder, repeatable",
        ),
    ),
    Flag::with(
        "passwords",
        Phrase::new("файл", "file"),
        Phrase::new(
            "пароли документов, по одному в строке",
            "document passwords, one per line",
        ),
    ),
    Flag::with(
        "state",
        FOLDER,
        Phrase::new("журнал ключей операций", "journal of operation keys"),
    ),
    Flag::with(
        "lang",
        Phrase::new("ru|en", "ru|en"),
        Phrase::new(
            "язык описаний и ответов",
            "language of descriptions and answers",
        ),
    ),
    Flag::switch("help", Phrase::new("справка", "help")),
    Flag::switch("version", Phrase::new("версия", "version")),
];

pub fn run(arguments: impl Iterator<Item = OsString>) -> u8 {
    let mut language = ro_host::language();
    let outcome = Arguments::parse_with_context(arguments, FLAGS)
        .map_err(|(error, options)| {
            if let Ok(Some(tag)) = options.one("lang") {
                language = Language::from_tag(&tag).unwrap_or(language);
            }
            misuse(error)
        })
        .and_then(|arguments| start(&arguments, &mut language));
    match outcome {
        Ok(()) => 0,
        Err(failure) => {
            let _ = writeln!(stderr(), "rustoffice-mcp: {}", failure.localize(language));
            failure.code.exit_code()
        }
    }
}

fn misuse(error: ArgumentError) -> Failure {
    Failure::new(ErrorCode::InvalidRequest, &error)
}

fn start(arguments: &Arguments, language: &mut Language) -> Result<(), Failure> {
    if let Some(tag) = arguments.one("lang").map_err(misuse)? {
        *language = Language::from_tag(&tag)
            .ok_or_else(|| Failure::with(ErrorCode::InvalidRequest, |_| "--lang: ru, en".into()))?;
    }
    let language = *language;
    if arguments.has("version") {
        print(&format!("rustoffice-mcp {}\n", env!("CARGO_PKG_VERSION")));
        return Ok(());
    }
    if arguments.has("help") {
        print(&help(language));
        return Ok(());
    }
    if let Some(extra) = arguments.values.first() {
        return Err(misuse(ArgumentError::Unknown(extra.clone())));
    }
    let folders = |name: &str| -> Vec<PathBuf> {
        arguments.all(name).into_iter().map(PathBuf::from).collect()
    };
    let state = arguments.one("state").map_err(misuse)?.map(PathBuf::from);
    let passwords = arguments.one("passwords").map_err(misuse)?;
    let passwords = passwords.map(|path| read_passwords(path.as_ref()));
    let passwords = passwords.transpose()?.unwrap_or_default();
    let engine = Engine::new(Settings {
        // Без папок сервер не запускается: доступ выдаёт только человек.
        access: Access::limited(&folders("read"), &folders("write"))?,
        state: state.or_else(ro_host::state_folder),
        language,
        limits: Limits::default(),
        passwords,
        window: ro_host::state_folder(),
    })?;
    Server::new(engine, stdout()).run(stdin().lock());
    Ok(())
}

fn print(text: &str) {
    let _ = stdout().write_all(text.as_bytes());
}

fn help(language: Language) -> String {
    let flags = describe(FLAGS, language);
    ro_i18n::tr!(
        language,
        "RustOffice by dubr1k. Сервер MCP для документов, обмен через stdin и stdout.\n\n\
         Вызов: rustoffice-mcp --read <папка> --write <папка>\n\nКлючи:\n{flags}",
        "RustOffice by dubr1k. MCP server for documents, talks over stdin and stdout.\n\n\
         Usage: rustoffice-mcp --read <folder> --write <folder>\n\nOptions:\n{flags}"
    )
}
