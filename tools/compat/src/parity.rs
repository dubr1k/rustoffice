//! Массовая сверка формул с Excel.
//!
//! `make` берёт примеры движка, подставляет в аргументы граничные значения,
//! считает ответы и пишет книгу. В ней рядом стоят ответ RustOffice и та же
//! формула, которую пересчитает Excel. `check` читает сохранённую Excel книгу
//! и перечисляет расхождения. До пересчёта у формул нет сохранённых результатов.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;

use ro_calc::{CalculationState, Cell, CellKey, SheetId, Value, ValueSource};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::{Language, Localize};
use ro_sheets::{Content, Operation, SheetsSession, SheetsTransaction};

const CASES: [(&str, &str); 10] = [
    (
        "database",
        include_str!("../../../crates/calc/tests/cases/database.case"),
    ),
    (
        "dates",
        include_str!("../../../crates/calc/tests/cases/dates.case"),
    ),
    (
        "distributions",
        include_str!("../../../crates/calc/tests/cases/distributions.case"),
    ),
    (
        "engineering",
        include_str!("../../../crates/calc/tests/cases/engineering.case"),
    ),
    (
        "financial",
        include_str!("../../../crates/calc/tests/cases/financial.case"),
    ),
    (
        "logical",
        include_str!("../../../crates/calc/tests/cases/logical.case"),
    ),
    (
        "lookup",
        include_str!("../../../crates/calc/tests/cases/lookup.case"),
    ),
    (
        "math",
        include_str!("../../../crates/calc/tests/cases/math.case"),
    ),
    (
        "statistics",
        include_str!("../../../crates/calc/tests/cases/statistics.case"),
    ),
    (
        "text",
        include_str!("../../../crates/calc/tests/cases/text.case"),
    ),
];
/// Случаи, которые различают гипотезы об алгоритмах Excel.
const EXTRA: &str = "\
## Приближённые алгоритмы
A1\t-10000
A2\t2750
A3\t4250
A4\t3250
A5\t2750
B1\t39448
B2\t39508
B3\t39751
B4\t39859
B5\t39904
C1\t-10000
C2\t3000
C3\t2500
D1\t39448
D2\t39648
D3\t40000
=XIRR(A1:A5,B1:B5)
=XIRR(A1:A5,B1:B5,0.05)
=XIRR(A1:A5,B1:B5,0.3)
=XIRR(A1:A5,B1:B5,0.37)
=XIRR(A1:A5,B1:B5,1)
=XIRR(A1:A5,B1:B5,-0.1)
=XIRR(C1:C3,D1:D3)
=XIRR(C1:C3,D1:D3,-0.5)
=XIRR({10000,-2750,-4250,-3250,-2750},B1:B5)
=BESSELJ(0.5,0)
=BESSELJ(9.5,0)
=BESSELJ(9.5,1)
=BESSELJ(10.5,3)
=BESSELJ(2.5,7)
=BESSELJ(-2.5,3)
=BESSELI(0.5,0)
=BESSELI(5,0)
=BESSELI(5,2)
=BESSELI(-5,3)
=BESSELK(0.5,0)
=BESSELK(3,0)
=BESSELK(3,4)
=BESSELY(0.5,0)
=BESSELY(9.5,0)
=BESSELY(9.5,2)
=BESSELY(0.5,3)
=MULTINOMIAL(127,2)
=MULTINOMIAL(2,3,4)
";
/// Выражение и ссылка на ячейку с тем же значением. ZZ1 оставляем пустой.
const VALUES: [(&str, &str); 9] = [
    ("ZZ1", "ZZ1"),
    ("0", "AZ2"),
    ("-1", "AZ3"),
    ("0.5", "AZ4"),
    ("\"\"", "AZ5"),
    ("\"abc\"", "AZ6"),
    ("\"5\"", "AZ7"),
    ("TRUE", "AZ8"),
    ("#N/A", "AZ9"),
];
/// Ответ меняется от запуска к запуску или зависит от компьютера.
const SKIPPED: [&str; 12] = [
    "NOW(",
    "TODAY(",
    "RAND(",
    "RANDBETWEEN(",
    "RANDARRAY(",
    "INFO(",
    "CELL(",
    "WEBSERVICE(",
    "HYPERLINK(",
    "SHEET(",
    "SHEETS(",
    "FORMULATEXT(",
];
/// Проверки стоят правее данных: примеры ссылаются на первые столбцы.
const FIRST: u32 = 29;
const TOP: u32 = 1;
const LABELS: [&str; 5] = ["Formula", "Type", "RustOffice", "Match", "Excel"];

/// Делит вызов `ИМЯ(a, b)` на имя и аргументы.
fn split(formula: &str) -> Option<(&str, Vec<&str>)> {
    let body = formula.strip_prefix('=')?;
    let open = body.find('(')?;
    let name = &body[..open];
    let is_name = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '_');
    if name.is_empty() || !name.chars().all(is_name) || !body.ends_with(')') {
        return None;
    }
    let (mut depth, mut is_text, mut start) = (0i32, false, open + 1);
    let mut arguments = Vec::new();
    for (at, letter) in body.char_indices().skip_while(|(at, _)| *at < open) {
        match letter {
            '"' => is_text = !is_text,
            _ if is_text => {}
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => {
                depth -= 1;
                if depth == 0 {
                    // Скобка закрылась раньше конца: это выражение, не вызов.
                    if at + 1 != body.len() {
                        return None;
                    }
                    arguments.push(&body[start..at]);
                }
            }
            ',' if depth == 1 => {
                arguments.push(&body[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    Some((name, arguments))
}

/// Excel удаляет при открытии формулы с литералом вместо обязательной ссылки.
/// Номер аргумента с нуля. Критерии отбора остаются обычными выражениями.
fn needs_reference(name: &str, at: usize) -> bool {
    match name {
        "DSUM" | "DAVERAGE" | "DCOUNT" | "DCOUNTA" | "DGET" | "DMAX" | "DMIN" | "DPRODUCT"
        | "DSTDEV" | "DSTDEVP" | "DVAR" | "DVARP" | "ISFORMULA" | "AREAS" | "COLUMN" | "ROW"
        | "OFFSET" | "COUNTBLANK" | "COUNTIF" | "PHONETIC" => at == 0,
        "RANK" | "RANK.EQ" | "RANK.AVG" => at == 1,
        "SUBTOTAL" => at > 0,
        "SUMIF" | "AVERAGEIF" | "COUNTIFS" => at.is_multiple_of(2),
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => at == 0 || !at.is_multiple_of(2),
        _ => false,
    }
}

/// Пример и его варианты без повторов.
fn variants(formula: &str, seen: &mut HashSet<String>) -> Vec<String> {
    let mut output = Vec::new();
    let mut add = |text: String| {
        if seen.insert(text.clone()) {
            output.push(text);
        }
    };
    add(formula.to_owned());
    if let Some((name, arguments)) = split(formula) {
        if name == "LET" || name == "LAMBDA" {
            return output;
        }
        for at in 0..arguments.len() {
            for (value, address) in VALUES {
                let mut changed = arguments.clone();
                changed[at] = if needs_reference(name, at) {
                    address
                } else {
                    value
                };
                add(format!("={name}({})", changed.join(",")));
            }
        }
        // Пропуск последнего аргумента проверяет значение по умолчанию.
        if arguments.len() > 1 {
            let less = &arguments[..arguments.len() - 1];
            add(format!("={name}({})", less.join(",")));
        }
    }
    output
}

struct Block {
    name: String,
    cells: Vec<(String, String)>,
    formulas: Vec<String>,
}

fn blocks() -> Vec<Block> {
    let mut output: Vec<Block> = Vec::new();
    for (name, text) in CASES.into_iter().chain([("extra", EXTRA)]) {
        let mut number = 0;
        let mut is_english = true;
        for line in text.lines() {
            let mut fields = line.split('\t').filter(|field| !field.is_empty());
            let first = fields.next().unwrap_or_default();
            match first {
                "" => {}
                "@ru" => is_english = false,
                "@en" => is_english = true,
                _ if first.starts_with("##") => {
                    number += 1;
                    output.push(Block {
                        name: format!("{name}{number}"),
                        cells: Vec::new(),
                        formulas: Vec::new(),
                    });
                }
                _ if first.starts_with('#') || !is_english => {}
                _ => {
                    let Some(block) = output.last_mut() else {
                        continue;
                    };
                    if first.starts_with('=') {
                        block.formulas.push(first.to_owned());
                    } else if let Some(value) = fields.next() {
                        block.cells.push((first.to_owned(), value.to_owned()));
                    }
                }
            }
        }
    }
    output.retain(|block| !block.formulas.is_empty());
    output
}

fn enter(session: &mut SheetsSession, key: CellKey, text: &str) -> Result<(), String> {
    let edit = session.model().enter(key, text, Language::English);
    let edit = edit.map_err(|error| error.localize(Language::Russian))?;
    session
        .commit(edit)
        .map_err(|error| error.localize(Language::Russian))
}

/// Вид значения и то, с чем сравнивает Excel: у ошибки её номер.
fn kind(value: &Value) -> Option<(&'static str, Value)> {
    Some(match value {
        Value::Number(number) => ("n", Value::Number(*number)),
        // Формула, вернувшая пустую ячейку, показывает ноль.
        Value::Blank => ("n", Value::Number(0.0)),
        Value::Bool(value) => ("b", Value::Bool(*value)),
        Value::Error(error) => ("e", Value::Number(f64::from(error.number()))),
        Value::Text(text) if text.chars().count() <= 255 => ("s", value.clone()),
        Value::Rich(rich) => kind(rich.plain())?,
        _ => return None,
    })
}

fn verdict(row: u32) -> String {
    let [kind, own, excel] =
        [1, 2, 4].map(|at| format!("{}{}", ro_calc::column_name(FIRST + at), row + 1));
    format!(
        "=IF({kind}=\"e\",IF(ISERROR({excel}),ERROR.TYPE({excel})={own},FALSE),\
         IF(ISERROR({excel}),FALSE,IF({kind}=\"n\",IF(ISNUMBER({excel}),\
         ABS({excel}-{own})<=0.0000000001*MAX(1,ABS({own})),FALSE),\
         IF({kind}=\"b\",IF(ISLOGICAL({excel}),{excel}={own},FALSE),\
         IF(ISTEXT({excel}),EXACT({excel},{own}),FALSE)))))"
    )
}

/// Книга сверки. Возвращает файл, число проверок и число функций.
pub fn make() -> Result<(Vec<u8>, usize, usize), String> {
    let mut options = OpenOptions::default();
    options.environment.language = Language::English;
    options.environment.now = 46_389.5;
    let document = OpenDocument::blank(DocumentKind::Sheets, &options);
    let mut document = document.map_err(|error| error.localize(Language::Russian))?;
    let OpenDocument::Sheets(opened) = &mut document else {
        return Err("не книга".to_owned());
    };
    let session = &mut opened.session;
    let (mut count, mut functions) = (0, HashSet::new());
    let mut ranges: Vec<(String, u32)> = Vec::new();
    for block in blocks() {
        let edit = session.model().add_sheet(Some(&block.name), None);
        let edit = edit.map_err(|error| error.localize(Language::Russian))?;
        session
            .commit(edit)
            .map_err(|error| error.localize(Language::Russian))?;
        let sheet = session.selection().sheet;
        for (address, text) in &block.cells {
            let place = Cell::parse(address).ok_or_else(|| address.clone())?;
            enter(session, CellKey::new(sheet, place), text)?;
        }
        let mut seen = HashSet::new();
        let all: Vec<String> = block
            .formulas
            .iter()
            .flat_map(|formula| variants(formula, &mut seen))
            .filter(|formula| !SKIPPED.iter().any(|name| formula.contains(name)))
            .collect();
        for (literal, address) in VALUES.into_iter().skip(1) {
            let place = Cell::parse(address).ok_or_else(|| address.to_owned())?;
            let key = CellKey::new(sheet, place);
            // Пустая строка отличается от пустой ячейки, а "5" от числа 5.
            enter(session, key, &format!("={literal}"))?;
        }
        // Каждая формула считается в одном и том же свободном месте: соседний
        // массив не должен его занять.
        let mut kept = Vec::new();
        let mut draft = session.model().clone();
        let key = CellKey::new(sheet, Cell::new(900, FIRST + 20));
        for formula in all {
            if draft.book.enter_formula(key, &formula).is_err() {
                continue;
            }
            draft.book.recalculate();
            let view = draft.book.view(key);
            let is_known = view.state == CalculationState::Current;
            if !is_known || draft.book.spill_range(key).is_some() {
                continue;
            }
            if let Some((kind, value)) = kind(&view.value) {
                functions.extend(split(&formula).map(|(name, _)| name.to_owned()));
                kept.push((formula, kind, value));
            }
        }
        let key = |row: u32, at: u32| CellKey::new(sheet, Cell::new(row, FIRST + at));
        for (at, label) in (0..).zip(LABELS) {
            enter(session, key(0, at), label)?;
        }
        let model = session.model();
        let mut operations = Vec::new();
        for (row, (formula, kind, value)) in (TOP..).zip(&kept) {
            let mut put = |at, content| {
                let key = key(row, at);
                operations.push(Operation::SetCell { key, content });
            };
            put(0, Content::Value(Value::text(&formula[1..])));
            put(1, Content::Value(Value::text(kind)));
            put(2, Content::Value(value.clone()));
            for (at, text) in [(3, verdict(row)), (4, formula.clone())] {
                let parsed = model.parse_formula(key(row, at), &text, Language::English);
                let parsed = parsed.map_err(|error| error.localize(Language::Russian))?;
                put(at, Content::Formula(parsed));
            }
        }
        let label = ro_i18n::Phrase::new("Сверка", "Parity");
        session
            .commit(SheetsTransaction::new(label, operations))
            .map_err(|error| error.localize(Language::Russian))?;
        count += kept.len();
        ranges.push((block.name.clone(), TOP + kept.len() as u32));
    }
    summary(session, &ranges, count)?;
    let bytes = document
        .write()
        .map_err(|error| error.localize(Language::Russian))?;
    Ok((
        crate::office::without_results(&bytes)?,
        count,
        functions.len(),
    ))
}

/// Первый лист: сколько проверок совпало всего и по листам.
fn summary(
    session: &mut SheetsSession,
    ranges: &[(String, u32)],
    count: usize,
) -> Result<(), String> {
    let sheet = session.model().first_sheet().ok_or("нет листа")?;
    let key = |row, column| CellKey::new(sheet, Cell::new(row, column));
    let last = ranges.len() as u32 + 4;
    for (place, text) in [
        (
            key(0, 0),
            "Пересчитайте книгу в Excel и сохраните её".to_owned(),
        ),
        (key(1, 0), "Проверок".to_owned()),
        (key(1, 1), count.to_string()),
        (key(2, 0), "Совпало".to_owned()),
        (key(2, 1), format!("=SUM(C5:C{last})")),
        (key(3, 0), "Лист".to_owned()),
        (key(3, 1), "Проверок".to_owned()),
        (key(3, 2), "Совпало".to_owned()),
    ] {
        enter(session, place, &text)?;
    }
    let column = ro_calc::column_name(FIRST + 3);
    for (row, (name, end)) in (4..).zip(ranges) {
        enter(session, key(row, 0), name)?;
        enter(session, key(row, 1), &(end - TOP).to_string())?;
        let range = format!("{name}!{column}2:{column}{end}");
        enter(session, key(row, 2), &format!("=COUNTIF({range},TRUE)"))?;
    }
    Ok(())
}

/// Читает книгу, которую пересчитал и сохранил Excel. Возвращает сводку и
/// таблицу расхождений с разделителем-табуляцией.
pub fn check(bytes: Vec<u8>) -> Result<(String, String), String> {
    let document = OpenDocument::open(bytes, &OpenOptions::default());
    let document = document.map_err(|error| error.localize(Language::Russian))?;
    let OpenDocument::Sheets(opened) = &document else {
        return Err("это не книга".to_owned());
    };
    if !crate::saved::application(opened.session.model()).contains("Excel") {
        return Err("сначала пересчитайте и сохраните книгу в Excel".to_owned());
    }
    let model = opened.session.model();
    let book = &model.book;
    let first = model.first_sheet().ok_or("нет листа")?;
    let mut summary_row = 4;
    let mut table = String::from("sheet\tformula\ttype\trustoffice\texcel\n");
    let (mut count, mut wrong) = (0, 0);
    // Совпавшие и все проверки каждой функции.
    let mut by_name: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for sheet in book.sheets() {
        let value = |row: u32, at: u32, id: SheetId| {
            book.view(CellKey::new(id, Cell::new(row, FIRST + at)))
                .value
        };
        if value(0, 0, sheet.id) != Value::text(LABELS[0]) {
            continue;
        }
        let (before, previous_wrong) = (count, wrong);
        let mut uses_helpers = false;
        for row in TOP.. {
            let (Value::Text(formula), Value::Text(kind)) =
                (value(row, 0, sheet.id), value(row, 1, sheet.id))
            else {
                break;
            };
            let parsed = format!("={formula}");
            uses_helpers |= formula.contains("AZ");
            for at in [3, 4] {
                let cell = Cell::new(row, FIRST + at);
                let key = CellKey::new(sheet.id, cell);
                let view = book.view(key);
                let Some(actual) = view.formula else {
                    return Err(format!(
                        "{}!{}{}: нет формулы, возможно, Excel восстановил книгу",
                        sheet.name,
                        ro_calc::column_name(cell.column),
                        row + 1
                    ));
                };
                if view.source != ValueSource::Cached {
                    return Err(format!(
                        "{}!{}{}: нет результата Excel",
                        sheet.name,
                        ro_calc::column_name(cell.column),
                        row + 1
                    ));
                }
                if at == 4
                    && actual.source != formula.as_ref()
                    && !model
                        .parse_formula(key, &parsed, Language::English)
                        .is_ok_and(|own| own.source == actual.source)
                {
                    return Err(format!(
                        "{}!AH{}: формула отличается от задания в AD",
                        sheet.name,
                        row + 1
                    ));
                }
            }
            let (own, excel) = (value(row, 2, sheet.id), value(row, 4, sheet.id));
            count += 1;
            let name = split(&parsed).map(|(name, _)| name);
            // Вердикт самой книги надёжнее: #CALC! и #FIELD! в файле записаны
            // как #VALUE!, и при чтении их уже не различить.
            let Value::Bool(matched) = value(row, 3, sheet.id) else {
                return Err(format!(
                    "{}!AG{}: нет результата сравнения Excel",
                    sheet.name,
                    row + 1
                ));
            };
            if let Some(name) = name {
                let entry = by_name.entry(name.to_owned()).or_default();
                entry.1 += 1;
                entry.0 += usize::from(matched);
            }
            if !matched {
                wrong += 1;
                let _ = writeln!(
                    table,
                    "{}\t{formula}\t{kind}\t{own:?}\t{excel:?}",
                    sheet.name
                );
            }
        }
        if uses_helpers {
            for (_, address) in VALUES.into_iter().skip(1) {
                let cell = Cell::parse(address).ok_or_else(|| address.to_owned())?;
                let view = book.view(CellKey::new(sheet.id, cell));
                if view.formula.is_none() || view.source != ValueSource::Cached {
                    return Err(format!(
                        "{}!{address}: потеряно значение для проверки",
                        sheet.name
                    ));
                }
            }
        }
        let cases = count - before;
        let matches = cases - (wrong - previous_wrong);
        let summary = |column| book.view(CellKey::new(first, Cell::new(summary_row, column)));
        let verdict = summary(2);
        if summary(0).value != Value::text(&sheet.name)
            || summary(1).value != Value::Number(f64::from(cases))
            || verdict.formula.is_none()
            || verdict.source != ValueSource::Cached
            || verdict.value != Value::Number(f64::from(matches))
        {
            return Err(format!("неполный или неверный итог листа {}", sheet.name));
        }
        summary_row += 1;
    }
    let expected = book.view(CellKey::new(first, Cell::new(1, 1))).value;
    if count == 0 || expected != Value::Number(f64::from(count)) {
        return Err(format!("неполная книга сверки, найдено проверок: {count}"));
    }
    let total = book.view(CellKey::new(first, Cell::new(2, 1)));
    if total.formula.is_none()
        || total.source != ValueSource::Cached
        || total.value != Value::Number(f64::from(count - wrong))
    {
        return Err("итог Excel не совпадает с результатами строк, пересчитайте книгу".to_owned());
    }
    let full = by_name.values().filter(|(good, all)| good == all).count();
    let mut text = format!(
        "Проверок: {count}. Расхождений: {wrong}.\nФункций: {}, без расхождений: {full}.\n",
        by_name.len()
    );
    for (name, (good, all)) in by_name.iter().filter(|(_, (good, all))| good < all) {
        let _ = writeln!(text, "  {name}: {} из {all}", all - good);
    }
    Ok((text, table))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_ranges_survive_excel_import() {
        for (formula, valid, invalid) in [
            ("=COUNTIF(A1:A5,12)", "=COUNTIF(AZ2,12)", "=COUNTIF(0,12)"),
            (
                "=SUMIFS(A1:A5,B1:B5,2)",
                "=SUMIFS(A1:A5,AZ2,2)",
                "=SUMIFS(A1:A5,0,2)",
            ),
            ("=RANK(1,A1:A5)", "=RANK(1,AZ2)", "=RANK(1,0)"),
            ("=SUBTOTAL(9,A1:A5)", "=SUBTOTAL(9,AZ2)", "=SUBTOTAL(9,0)"),
        ] {
            let all = variants(formula, &mut HashSet::new());
            assert!(all.iter().any(|s| s == valid));
            assert!(!all.iter().any(|s| s == invalid));
        }
        let all = variants("=COUNTIFS(A1:A5,12,B1:B5,3)", &mut HashSet::new());
        assert!(all.iter().any(|s| s == "=COUNTIFS(A1:A5,0,B1:B5,3)"));
        assert!(all.iter().any(|s| s == "=COUNTIFS(A1:A5,12,AZ2,3)"));
    }

    #[test]
    fn calls_are_split_at_their_own_commas() {
        let (name, arguments) = split("=IF(A1=\",\",{1,2},SUM(1,2))").unwrap();
        assert_eq!(name, "IF");
        assert_eq!(arguments, ["A1=\",\"", "{1,2}", "SUM(1,2)"]);
        assert!(split("=SUM(1)+SUM(2)").is_none());
        assert!(split("=1+2").is_none());
    }

    #[test]
    fn own_answers_match_and_a_foreign_answer_is_reported() {
        let mut book = ro_calc::Book::new();
        let sheet = book.add_sheet("Data").unwrap();
        let key = |at| CellKey::new(sheet, Cell::new(TOP, FIRST + at));
        book.enter_formula(key(3), &verdict(TOP)).unwrap();
        for (kind, own, excel, expected) in [
            ("s", Value::text("a"), Value::text("a"), true),
            ("s", Value::text("a"), Value::text("A"), false),
            ("n", Value::Number(5.0), Value::text("5"), false),
            ("e", Value::Number(7.0), Value::Number(7.0), false),
            (
                "e",
                Value::Number(3.0),
                Value::Error(ro_calc::ErrorKind::Na),
                false,
            ),
            ("n", Value::Number(1e20), Value::Number(1e20 + 1e5), true),
        ] {
            book.set_value(key(1), Value::text(kind)).unwrap();
            book.set_value(key(2), own).unwrap();
            book.set_value(key(4), excel).unwrap();
            book.recalculate();
            assert_eq!(book.view(key(3)).value, Value::Bool(expected));
        }
    }
}
