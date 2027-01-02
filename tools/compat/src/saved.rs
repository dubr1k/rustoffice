//! Сверка с ответами, которые уже сохранены в книгах.
//!
//! Каждая книга открывается, все формулы считаются заново, и новый результат
//! сравнивается с сохранённым. Если книгу сохранил Excel, это сверка с ним без
//! самого Excel. Книги других программ учитываются отдельно: их ответы ничего
//! не говорят об Excel.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ro_calc::syntax::Expr;
use ro_calc::{CalculationState, CellKey, Formula, FormulaKind, Value, ValueSource};
use ro_codecs::Limits;
use ro_documents::{OpenDocument, OpenOptions};
use ro_i18n::Language;

/// Ответы этих функций зависят от времени, случая и окружения.
const MOVING: [&str; 7] = [
    "TODAY",
    "NOW",
    "RAND",
    "RANDBETWEEN",
    "RANDARRAY",
    "CELL",
    "INFO",
];
/// Excel хранит 15 значащих цифр, последние зависят от порядка действий.
const NEAR: f64 = 1e-9;

#[derive(Debug, Default)]
pub struct Totals {
    pub books: usize,
    pub failed: Vec<String>,
    pub same: usize,
    pub different: usize,
    /// То же в книгах, которые сохранил не Excel.
    pub foreign: usize,
    pub foreign_same: usize,
    /// Формулы, которые движок не взялся считать.
    pub skipped: usize,
    pub moving: usize,
    pub functions: BTreeSet<String>,
}

pub(crate) fn books(folder: &Path, output: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|own| own.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            books(&path, output);
        } else if path
            .extension()
            .and_then(|own| own.to_str())
            .is_some_and(|own| {
                ["xls", "xlsx", "xlsm", "xlsb"].contains(&own.to_lowercase().as_str())
            })
        {
            output.push(path);
        }
    }
}

fn is_near(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= NEAR * a.abs().max(b.abs()).max(1e-300) || (a - b).abs() < 1e-14
}

pub(crate) fn same(saved: &Value, own: &Value) -> bool {
    match (saved, own) {
        (Value::Number(a), Value::Number(b)) => is_near(*a, *b),
        // Пустой результат формулы файл хранит пустым текстом или никак.
        (Value::Blank, Value::Text(text)) | (Value::Text(text), Value::Blank) => text.is_empty(),
        _ => saved == own,
    }
}

pub(crate) fn shown(value: &Value) -> String {
    match value {
        Value::Blank => "пусто".to_owned(),
        Value::Number(number) => format!("{number:?}"),
        Value::Text(text) => format!("{text:?}"),
        Value::Bool(value) => value.to_string().to_uppercase(),
        Value::Error(kind) => kind.code().to_owned(),
        other => format!("{other:?}"),
    }
}

/// Программа, которая записала старый файл XLS.
pub(crate) fn program(bytes: &[u8]) -> Option<String> {
    let root = ro_compound::open(bytes, &Limits::default()).ok()?;
    ro_compound::program(&root)
}

/// То же для книг OOXML.
pub(crate) fn application(book: &ro_sheets::Workbook) -> String {
    let mut all = book.properties.technical.iter();
    let own = all.find(|(name, _)| name == "Application");
    own.map_or_else(String::new, |(_, value)| value.clone())
}

/// Сверяет все книги папки. Возвращает итоги и таблицу расхождений.
pub fn check(folder: &Path) -> (Totals, String) {
    let mut totals = Totals::default();
    let mut table =
        String::from("Программа\tКнига\tЯчейка\tФормула\tСохранено\tRustOffice\tАргументы\n");
    let mut paths = Vec::new();
    books(folder, &mut paths);
    for path in paths {
        let name = path.strip_prefix(folder).unwrap_or(&path).display();
        let name = name.to_string();
        // Книга, на которой программа зависла или упала, видна по последней
        // строке.
        eprintln!("{name}");
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let known = program(&bytes);
        let opened = OpenDocument::open(bytes, &OpenOptions::default());
        let Ok(OpenDocument::Sheets(opened)) = opened else {
            totals.failed.push(name);
            continue;
        };
        totals.books += 1;
        let program = known.unwrap_or_else(|| application(opened.session.model()));
        let is_excel = program.contains("Excel");
        let mut book = opened.session.model().book.clone();
        let mut saved: BTreeMap<CellKey, Value> = BTreeMap::new();
        for sheet in book.sheets() {
            for (cell, _) in sheet.formulas() {
                let key = CellKey::new(sheet.id, cell);
                let view = book.view(key);
                if view.source == ValueSource::Cached {
                    saved.insert(key, view.value);
                }
            }
        }
        book.calculate_all();
        for (key, before) in saved {
            let view = book.view(key);
            let Some(formula) = &view.formula else {
                continue;
            };
            if view.state != CalculationState::Current {
                totals.skipped += 1;
                continue;
            }
            let mut names = BTreeSet::new();
            formula.expr.visit(&mut |own| {
                if let Expr::Call(name, _) = own {
                    names.insert(name.clone());
                }
            });
            if names.iter().any(|own| MOVING.contains(&own.as_str())) {
                totals.moving += 1;
                continue;
            }
            if same(&before, &view.value) {
                if is_excel {
                    totals.same += 1;
                    totals.functions.extend(names);
                } else {
                    totals.foreign_same += 1;
                }
                continue;
            }
            if is_excel {
                totals.different += 1;
            } else {
                totals.foreign += 1;
            }
            let sheet = book.sheet(key.sheet).map_or("", |own| own.name.as_str());
            // Значения ячеек, на которые формула ссылается прямо.
            let mut inputs: Vec<String> = Vec::new();
            formula.expr.visit(&mut |own| {
                if matches!(own, Expr::Reference(_) | Expr::Name { .. }) && inputs.len() < 8 {
                    let value = Formula::from_expr(own.clone(), FormulaKind::Dynamic);
                    inputs.push(match book.calculate(&value, key) {
                        Value::Array(own) => {
                            let cells: Vec<String> =
                                own.cells().iter().take(12).map(shown).collect();
                            format!("{{{}}}", cells.join("; "))
                        }
                        own => shown(&own),
                    });
                }
            });
            let text = formula
                .display(Language::English)
                .replace(['\t', '\n', '\r'], " ");
            table.push_str(&format!(
                "{program}\t{name}\t{sheet}!{}{}\t{text}\t{}\t{}\t{}\n",
                ro_calc::column_name(key.cell.column),
                key.cell.row + 1,
                shown(&before).replace(['\t', '\n'], " "),
                shown(&view.value).replace(['\t', '\n'], " "),
                inputs.join(" · ").replace(['\t', '\n'], " ")
            ));
        }
    }
    (totals, table)
}
