//! Сверка с LibreOffice: та же копия, открытая и сохранённая другой программой.

use std::fs;
use std::path::Path;
use std::process::Command;

use ro_codecs::Limits;
use ro_documents::DocumentKind;
use ro_i18n::Language;
use ro_opc::Package;

use crate::{Outcome, Sample};

/// Убирает сохранённые результаты формул, чтобы программа вычислила их сама.
pub(super) fn without_results(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let text = |error: &dyn std::fmt::Display| error.to_string();
    let package = Package::open(bytes.to_vec(), Limits::default());
    let mut package = package.map_err(|error| text(&error))?;
    let names: Vec<String> = package.part_names().map(str::to_owned).collect();
    for name in names
        .iter()
        .filter(|name| name.starts_with("xl/worksheets/sheet"))
    {
        let part = package.part(name).map_err(|error| text(&error))?.to_vec();
        let part = String::from_utf8(part).map_err(|error| text(&error))?;
        let output = clear_formula_values(&part)?;
        package
            .replace(name, output.into_bytes())
            .map_err(|error| text(&error))?;
    }
    package.to_bytes().map_err(|error| text(&error))
}

/// Формат листов, которые пишет RustOffice. У текстовых результатов
/// с крайними пробелами на элементе v есть атрибут xml:space.
fn clear_formula_values(part: &str) -> Result<String, String> {
    let mut pieces = part.split("</f>");
    let mut output = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        output.push_str("</f>");
        let rest = if piece.starts_with("<v>") || piece.starts_with("<v ") {
            piece
                .split_once("</v>")
                .ok_or("ячейка без конца значения")?
                .1
        } else {
            piece
        };
        output.push_str(rest);
    }
    Ok(output)
}

#[test]
fn clears_only_the_cached_formula_values() {
    let xml = r#"<c><f>1</f><v>1</v></c><c><v>2</v></c><c><f>" "</f><v xml:space="preserve"> </v></c><c><f>3</f></c>"#;
    let clean = r#"<c><f>1</f></c><c><v>2</v></c><c><f>" "</f></c><c><f>3</f></c>"#;
    assert_eq!(clear_formula_values(xml).unwrap(), clean);
}

/// Что сравнивается: адрес и текст у таблиц, порядок текстов у остальных.
fn content(sample: &Sample) -> Result<Vec<String>, String> {
    let items = sample.items(None)?.into_iter();
    Ok(items
        .filter(|item| !item.text.is_empty() && item.kind != "slide")
        .map(|item| match sample.kind() {
            DocumentKind::Sheets => format!("{}={}", item.at, item.text),
            _ => item.text,
        })
        .collect())
}

/// Открывает копии в LibreOffice, сохраняет в том же формате и сравнивает
/// содержимое. Рабочая папка должна быть пустой.
pub fn compare_in_office(program: &Path, work: &Path, id: &str, copies: &[Sample]) -> Outcome {
    let mut outcome = Outcome::default();
    for (index, copy) in copies.iter().enumerate() {
        let name = format!("{id}: {}", copy.name);
        match convert(program, &work.join(format!("{id}-{index}")), copy) {
            Ok(result) => outcome.equal(&name, result.0, result.1),
            Err(error) => outcome.fail(&name, error),
        }
    }
    outcome
}

type Texts = Vec<String>;

fn convert(program: &Path, work: &Path, copy: &Sample) -> Result<(Texts, Texts), String> {
    let text = |error: std::io::Error| error.to_string();
    let (input, output) = (work.join("in"), work.join("out"));
    fs::create_dir_all(&input).map_err(text)?;
    fs::create_dir_all(&output).map_err(text)?;
    let bytes = match copy.kind() {
        DocumentKind::Sheets => without_results(&copy.bytes)?,
        _ => copy.bytes.to_vec(),
    };
    let file = input.join(&copy.name);
    fs::write(&file, bytes).map_err(text)?;
    let profile = format!(
        "-env:UserInstallation=file://{}",
        work.join("profile").display()
    );
    let format = copy.kind().extension();
    let run = Command::new(program)
        .args(["--headless", &profile, "--convert-to", format, "--outdir"])
        .args([&output, &file])
        .output()
        .map_err(text)?;
    let result = output.join(&copy.name);
    let bytes = fs::read(result).map_err(|_| String::from_utf8_lossy(&run.stderr).into_owned())?;
    let result = Sample::from_bytes(&copy.name, bytes, Language::Russian)?;
    let expected = Sample::from_bytes(&copy.name, copy.bytes.to_vec(), Language::Russian)?;
    Ok((content(&result)?, content(&expected)?))
}
