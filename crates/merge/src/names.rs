//! Имена готовых файлов.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::{MergeError, Table};

const MAX_LENGTH: usize = 120;

/// Путь для каждой строки. Столбцы в фигурных скобках бывают только в имени:
/// данные таблицы не выбирают папку.
pub(crate) fn paths(target: &Path, table: &Table) -> Result<Vec<PathBuf>, MergeError> {
    let stem = target.file_stem().unwrap_or_default().to_string_lossy();
    let extension = target.extension().unwrap_or_default().to_string_lossy();
    let parts = parts(&stem);
    let mut names = parts.iter().filter_map(|part| part.1.then_some(part.0));
    if let Some(name) = names.find(|name| !table.has(name)) {
        return Err(MergeError::NoColumns(vec![name.to_owned()]));
    }
    let has_columns = parts.iter().any(|part| part.1);
    let width = table.rows.len().to_string().len();
    let mut taken = HashSet::new();
    let paths = (0..table.rows.len()).map(|index| {
        let base = match has_columns {
            false => format!("{stem}-{:0width$}", index + 1),
            true => {
                let record = table.record(index);
                let text: String = parts
                    .iter()
                    .map(|(text, is_column)| match is_column {
                        true => clean(record.get(&text.to_lowercase()).map_or("", |own| own)),
                        false => (*text).to_owned(),
                    })
                    .collect();
                let text: String = text.trim().chars().take(MAX_LENGTH).collect();
                match text.trim_matches(['.', ' ']).is_empty() {
                    true => format!("{:0width$}", index + 1),
                    false => text,
                }
            }
        };
        let mut name = base.clone();
        let mut number = 1;
        // Имена сравниваются без регистра: так их различают macOS и Windows.
        while !taken.insert(name.to_lowercase()) {
            number += 1;
            name = format!("{base}-{number}");
        }
        target.with_file_name(format!("{name}.{extension}"))
    });
    Ok(paths.collect())
}

/// Текст имени и столбцы в нём. Второе значение — признак столбца.
fn parts(stem: &str) -> Vec<(&str, bool)> {
    let mut output = Vec::new();
    let mut rest = stem;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((name, tail)) = after.split_once('}') else {
            break;
        };
        output.push((before, false));
        output.push((name.trim(), true));
        rest = tail;
    }
    output.push((rest, false));
    output
}

/// Значение без знаков, которых не бывает в именах файлов.
fn clean(value: &str) -> String {
    let symbols = value.trim().chars();
    let symbols = symbols.map(|symbol| match symbol {
        '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
        symbol if symbol.is_control() => ' ',
        symbol => symbol,
    });
    symbols.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Table {
        let row = |name: &str| vec![name.to_owned()];
        Table {
            columns: vec!["Имя".into()],
            rows: vec![row("Ира"), row("../ира"), row("Ира")],
        }
    }

    #[test]
    fn values_name_files_but_not_folders() {
        let names = paths(Path::new("out/Письмо {имя}.docx"), &table()).unwrap();
        assert_eq!(
            names,
            [
                "out/Письмо Ира.docx",
                "out/Письмо .._ира.docx",
                "out/Письмо Ира-2.docx"
            ]
            .map(PathBuf::from)
        );
        let names = paths(Path::new("Письмо.pdf"), &table()).unwrap();
        assert_eq!(names[2], Path::new("Письмо-3.pdf"));
        assert!(paths(Path::new("{Город}.docx"), &table()).is_err());
    }
}
