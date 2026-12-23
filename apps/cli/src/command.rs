//! Выполнение одной команды.

use std::ffi::OsString;
use std::path::PathBuf;

use ro_agent_access::{
    Access, Call, Engine, Event, Failure, Request, Settings, Tool, read_passwords, tools,
};
use ro_arguments::{ArgumentError, Arguments};
use ro_codecs::Limits;
use ro_commands::ErrorCode;
use ro_i18n::Language;
use ro_tasks::Cancel;

use crate::output::{Format, Output};
use crate::{help, request};

/// Код завершения: 0 при успехе, иначе код причины.
pub fn run(arguments: impl Iterator<Item = OsString>) -> u8 {
    let system = ro_host::language();
    let (arguments, problem) = match Arguments::parse_with_context(arguments, help::FLAGS) {
        Ok(arguments) => (arguments, None),
        Err((error, options)) => (options, Some(misuse(error))),
    };
    let asked = arguments.one("lang");
    let language = asked
        .as_ref()
        .ok()
        .and_then(|tag| tag.as_deref())
        .and_then(Language::from_tag);
    let mut output = Output::new(
        Format::of(&arguments),
        language.unwrap_or(system),
        arguments.has("quiet"),
    );
    let outcome = match (problem, asked) {
        (Some(failure), _) => Err(failure),
        (_, Err(error)) => Err(misuse(error)),
        (_, Ok(Some(_))) if language.is_none() => {
            let text = "--lang: ru, en";
            Err(Failure::with(ErrorCode::InvalidRequest, |_| text.into()))
        }
        _ => execute(&arguments, &mut output),
    };
    outcome.unwrap_or_else(|failure| {
        output.failure(&failure);
        failure.code.exit_code()
    })
}

pub fn misuse(error: ArgumentError) -> Failure {
    Failure::new(ErrorCode::InvalidRequest, &error)
}

fn execute(arguments: &Arguments, output: &mut Output) -> Result<u8, Failure> {
    let name = arguments.values.first().map(String::as_str);
    if arguments.has("version") {
        let version = env!("CARGO_PKG_VERSION");
        output.text(&format!("rustoffice {version} (RustOffice by dubr1k)\n"));
        return Ok(0);
    }
    if arguments.has("help") || matches!(name, None | Some("help")) {
        let topic = match name {
            Some("help") => arguments.values.get(1).map(String::as_str),
            other => other,
        };
        output.text(&help::page(topic.and_then(Tool::find), output.language));
        // Запуск без команды — ошибка, но справка полезнее сообщения.
        let is_asked = arguments.has("help") || name.is_some();
        return Ok(if is_asked {
            0
        } else {
            ErrorCode::InvalidRequest.exit_code()
        });
    }
    let name = name.unwrap_or_default();
    let tool = Tool::find(name).ok_or_else(|| unknown(name))?;
    let fields = request::build(tool, arguments, output.language)?;
    // Ответ и ошибка приходят на языке запроса, как у MCP.
    output.language = Request::language_of(&fields).unwrap_or(output.language);
    let request = Request::parse(tool.name, fields)?;
    let engine = Engine::new(settings(arguments, output.language)?)?;
    perform(&engine, &request, output)
}

fn unknown(name: &str) -> Failure {
    let known: Vec<&str> = tools().iter().map(|tool| tool.name).collect();
    let known = known.join(", ");
    Failure::with(ErrorCode::InvalidRequest, |language| {
        ro_i18n::tr!(
            language,
            "неизвестная команда {name}. Доступны: {known}",
            "unknown command {name}. Available: {known}"
        )
    })
}

/// Границы по умолчанию задаёт вызывающая среда. Ключи их сужают.
fn settings(arguments: &Arguments, language: Language) -> Result<Settings, Failure> {
    let folders = |name: &str| -> Vec<PathBuf> {
        arguments.all(name).into_iter().map(PathBuf::from).collect()
    };
    let (read, write) = (folders("allow-read"), folders("allow-write"));
    let current = std::env::current_dir().unwrap_or_default();
    let access = if read.is_empty() && write.is_empty() {
        Access::unrestricted(&current)
    } else {
        Access::limited(&read, &write)?.relative_to(&current)
    };
    let state = arguments.one("state").map_err(misuse)?.map(PathBuf::from);
    let passwords = arguments.one("passwords").map_err(misuse)?;
    let passwords = passwords.map(|path| read_passwords(path.as_ref()));
    Ok(Settings {
        access,
        state: state.or_else(ro_host::state_folder),
        language,
        limits: Limits::default(),
        passwords: passwords.transpose()?.unwrap_or_default(),
        window: ro_host::state_folder(),
    })
}

fn perform(engine: &Engine, request: &Request, output: &Output) -> Result<u8, Failure> {
    let cancel = Cancel::new();
    let asked = cancel.clone();
    // Ctrl+C просит остановиться. Начатая запись завершается или откатывается.
    let _ = ctrlc::set_handler(move || asked.cancel());
    let report = |event: Event<'_>| match event {
        Event::Step { done, total, name } => output.progress(done, total, name),
        Event::Item(item) => output.item(item),
    };
    let call = Call {
        cancel: &cancel,
        report: &report,
    };
    let response = engine.run(request, &call)?;
    output.response(&response);
    Ok(response.exit_code())
}
