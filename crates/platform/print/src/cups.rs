//! Печать через CUPS: команды `lpstat` и `lp` есть в Linux и macOS.

use std::io::{self, Write};
use std::process::{Command, Output, Stdio};

use ro_tasks::Cancel;

use crate::{Job, Paper, PrintError, Printer, Sides};

/// Длиннее ни имя задания, ни сообщение системы не нужны.
const MAX_TEXT: usize = 200;

pub(crate) fn printers() -> Result<Vec<Printer>, PrintError> {
    let list = run(tool("lpstat").arg("-e"), &[])?;
    let names = String::from_utf8_lossy(&list.stdout).into_owned();
    // Принтера по умолчанию может не быть, это не ошибка.
    let known = run(tool("lpstat").arg("-d"), &[]);
    let known = known.map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
    Ok(found(&names, &known.unwrap_or_default()))
}

/// Имена по одному в строке и ответ `system default destination: Имя`.
fn found(names: &str, default: &str) -> Vec<Printer> {
    let default = default.split_whitespace().last();
    let default = default.map(|name| name.split('/').next().unwrap_or(name));
    let names = names.lines().map(str::trim);
    names
        .filter(|name| !name.is_empty() && !name.contains(char::is_whitespace))
        .map(|name| Printer {
            name: name.to_owned(),
            is_default: default == Some(name),
        })
        .collect()
}

pub(crate) fn print(job: &Job, _: &Cancel) -> Result<(), PrintError> {
    run(tool("lp").args(arguments(job)), &job.pdf).map(|_| ())
}

fn arguments(job: &Job) -> Vec<String> {
    let title = job.title.chars().filter(|symbol| !symbol.is_control());
    let mut output = vec![
        "-d".to_owned(),
        job.printer.clone(),
        "-n".to_owned(),
        job.copies.to_string(),
        "-t".to_owned(),
        title.take(MAX_TEXT).collect(),
    ];
    let mut option = |text: String| output.extend(["-o".to_owned(), text]);
    let sides = match job.sides {
        Sides::One => "one-sided",
        Sides::LongEdge => "two-sided-long-edge",
        Sides::ShortEdge => "two-sided-short-edge",
    };
    option(format!("sides={sides}"));
    if job.copies > 1 {
        option("collate=true".to_owned());
    }
    match Paper::of(job.size) {
        // На своей бумаге документ печатается без изменения размера.
        Some(paper) => option(format!("media={}", paper.name)),
        None => option("fit-to-page".to_owned()),
    }
    // Файл приходит через стандартный ввод.
    output.push("-".to_owned());
    output
}

/// Программа запускается без командной оболочки, ответы — на английском.
fn tool(name: &str) -> Command {
    let mut command = Command::new(name);
    command.env("LC_ALL", "C");
    command
}

fn run(command: &mut Command, input: &[u8]) -> Result<Output, PrintError> {
    let command = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => PrintError::NoService,
        _ => PrintError::Refused(error.to_string()),
    })?;
    // Программа могла отказать раньше, чем прочитала файл: причину она пишет в
    // поток ошибок, поэтому обрыв записи сам по себе ничего не значит.
    let written = child.stdin.take().map(|mut pipe| pipe.write_all(input));
    let output = child.wait_with_output();
    let output = output.map_err(|error| PrintError::Refused(error.to_string()))?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        let reason = reason.trim().chars().filter(|symbol| !symbol.is_control());
        return Err(PrintError::Refused(reason.take(MAX_TEXT).collect()));
    }
    match written {
        Some(Err(error)) => Err(PrintError::Refused(error.to_string())),
        _ => Ok(output),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_printer_is_marked() {
        let list = found(
            "Office\nHome\n\n",
            "system default destination: Home/draft\n",
        );
        assert_eq!(list.len(), 2);
        assert!(!list[0].is_default && list[1].is_default);
        assert!(!found("Office\n", "no system default destination\n")[0].is_default);
    }

    #[test]
    fn title_stays_one_argument() {
        let job = Job {
            printer: "Office".into(),
            title: "-o raw\n; rm".into(),
            pdf: Vec::new().into(),
            size: (595.0, 842.0),
            copies: 2,
            sides: Sides::LongEdge,
        };
        let arguments = arguments(&job);
        assert_eq!(arguments[5], "-o raw; rm");
        assert!(arguments.contains(&"media=A4".to_owned()));
        assert!(arguments.contains(&"sides=two-sided-long-edge".to_owned()));
        assert_eq!(arguments.last().unwrap(), "-");
    }
}
