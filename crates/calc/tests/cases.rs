//! Табличные проверки формул.
//!
//! Файл состоит из блоков. Строка `##` начинает новую книгу, `@ru` и `@en`
//! выбирают язык. `A1<TAB>значение` заполняет ячейку так, как её ввёл бы
//! пользователь. `=ФОРМУЛА<TAB>ожидание` проверяет результат. Адрес перед
//! формулой ставит её в конкретную ячейку.
//!
//! Ожидаемое число сравнивается с точностью до последнего написанного знака.
//! Каталог из `RUSTOFFICE_CASES` добавляет внешние случаи без записи в Git.

use std::fmt::Write as _;
use std::path::Path;

use ro_calc::syntax::FormulaLocale;
use ro_calc::{Book, Cell, CellKey, ErrorKind, SheetId, Value, coerce};
use ro_i18n::Language;

struct Runner {
    /// Внешние страницы показывают числа и текст одинаково, без кавычек.
    lenient: bool,
    book: Book,
    sheet: SheetId,
    checks: Vec<(usize, CellKey, String, String)>,
}

impl Runner {
    fn new(language: Language, lenient: bool) -> Self {
        let mut book = Book::new();
        book.environment.language = language;
        // 19 декабря 2026 года, полдень.
        book.environment.now = 46_375.5;
        let sheet = book
            .add_sheet(language.pick("Лист1", "Sheet1"))
            .expect("новый лист");
        Self {
            lenient,
            book,
            sheet,
            checks: Vec::new(),
        }
    }

    fn line(&mut self, number: usize, line: &str) -> Result<(), String> {
        let mut fields = line.split('\t').filter(|field| !field.is_empty());
        let first = fields.next().unwrap_or_default();
        let (cell, text) = if first.starts_with('=') {
            // Свободное место: проверки не должны мешать друг другу массивами.
            (Cell::new(1000 * (self.checks.len() as u32 + 1), 60), first)
        } else {
            let cell = Cell::parse(first).ok_or_else(|| format!("{number}: адрес {first}"))?;
            (cell, fields.next().unwrap_or_default())
        };
        let key = CellKey::new(self.sheet, cell);
        if text.starts_with('=') {
            if let Err(error) = self.book.enter_formula(key, text) {
                return Err(format!("{number}: {text}: {error}"));
            }
            if let Some(expected) = fields.next() {
                self.checks
                    .push((number, key, text.to_owned(), expected.to_owned()));
            }
            return Ok(());
        }
        let value = typed(text, self.book.environment.language);
        self.book
            .set_value(key, value)
            .map_err(|error| format!("{number}: {error}"))
    }

    fn finish(mut self) -> (usize, Vec<String>) {
        self.book.recalculate();
        let language = self.book.environment.language;
        let count = self.checks.len();
        let mut failures = Vec::new();
        for (number, key, formula, expected) in std::mem::take(&mut self.checks) {
            let actual = self.shown(key);
            let wanted = if expected.starts_with('{') {
                let mut other = Self::new(language, false);
                let home = CellKey::new(other.sheet, Cell::new(0, 0));
                match other.book.enter_formula(home, &format!("={expected}")) {
                    Ok(()) => {
                        other.book.recalculate();
                        other.shown(home)
                    }
                    Err(error) => vec![vec![Value::from(error.to_string())]],
                }
            } else {
                vec![vec![typed(&expected, language)]]
            };
            let digits = tolerance(&expected, language);
            let same = actual.len() == wanted.len()
                && actual.iter().zip(&wanted).all(|(a, b)| {
                    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| matches(a, b, digits))
                });
            let as_text = self.lenient
                && matches!(&actual[0][0], Value::Text(text) if text.trim() == expected.trim());
            if !same && !as_text {
                let mut text = String::new();
                for row in &actual {
                    let cells: Vec<String> =
                        row.iter().map(|value| printed(value, language)).collect();
                    let _ = write!(text, "{};", cells.join(","));
                }
                failures.push(format!(
                    "{number}: {formula}\n      ждали {expected}\n      вышло {text}"
                ));
            }
        }
        (count, failures)
    }

    fn shown(&self, key: CellKey) -> Vec<Vec<Value>> {
        let Some(range) = self.book.spill_range(key) else {
            return vec![vec![self.book.value(key)]];
        };
        (range.start.row..=range.end.row)
            .map(|row| {
                (range.start.column..=range.end.column)
                    .map(|column| {
                        self.book
                            .value(CellKey::new(key.sheet, Cell::new(row, column)))
                    })
                    .collect()
            })
            .collect()
    }
}

fn typed(text: &str, language: Language) -> Value {
    if let Some(quoted) = text.strip_prefix('\'') {
        return Value::text(quoted);
    }
    if let Some(quoted) = text
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        return Value::from(quoted.replace("\"\"", "\""));
    }
    if let Some(flag) = coerce::parse_bool(text, language) {
        return Value::Bool(flag);
    }
    if let Some(kind) = ErrorKind::ALL
        .into_iter()
        .find(|kind| language.error(*kind) == text)
    {
        return Value::Error(kind);
    }
    coerce::parse_number(text, language).map_or_else(|| Value::text(text), Value::Number)
}

/// Половина последнего написанного разряда.
fn tolerance(text: &str, language: Language) -> f64 {
    let decimal = language.pick(',', '.');
    let upper = text.to_uppercase();
    let (body, exponent) = match upper.trim_end_matches('%').rsplit_once('E') {
        Some((body, power)) => (body.to_owned(), power.parse().unwrap_or(0)),
        None => (upper.trim_end_matches('%').to_owned(), 0),
    };
    let places = body.rsplit_once(decimal).map_or(0, |(_, part)| {
        part.chars().take_while(char::is_ascii_digit).count() as i32
    });
    let percent = if upper.ends_with('%') { 2 } else { 0 };
    if places == 0 && exponent == 0 && percent == 0 {
        return 1e-9;
    }
    0.500_001 * 10f64.powi(exponent - places - percent)
}

fn matches(actual: &Value, wanted: &Value, digits: f64) -> bool {
    match (actual, wanted) {
        (Value::Number(a), Value::Number(b)) => {
            (a - b).abs() <= digits.max(b.abs() * 1e-14) || coerce::same_number(*a, *b)
        }
        (Value::Blank, Value::Text(text)) => text.is_empty(),
        _ => actual == wanted,
    }
}

fn printed(value: &Value, language: Language) -> String {
    match value {
        Value::Text(text) => format!("\"{text}\""),
        Value::Error(kind) => kind.code().to_owned(),
        other => coerce::to_text(other, language)
            .map_or_else(|kind| kind.code().into(), |t| t.to_string()),
    }
}

fn run_file(path: &Path, lenient: bool) -> (usize, Vec<String>) {
    let text = std::fs::read_to_string(path).expect("файл случаев");
    let mut language = Language::English;
    let mut runner = Runner::new(language, lenient);
    let (mut total, mut failures) = (0, Vec::new());
    let mut close = |runner: Runner| {
        let (count, failed) = runner.finish();
        total += count;
        failures.extend(failed);
    };
    let mut broken = Vec::new();
    for (index, line) in text.lines().enumerate() {
        match line.trim_end() {
            "" => {}
            "@ru" | "@en" => {
                language = if line.starts_with("@ru") {
                    Language::Russian
                } else {
                    Language::English
                };
                close(std::mem::replace(
                    &mut runner,
                    Runner::new(language, lenient),
                ));
            }
            block if block.starts_with("##") => {
                close(std::mem::replace(
                    &mut runner,
                    Runner::new(language, lenient),
                ));
            }
            comment if comment.starts_with("# ") => {}
            line => {
                if let Err(error) = runner.line(index + 1, line) {
                    broken.push(error);
                }
            }
        }
    }
    close(runner);
    failures.extend(broken);
    (total, failures)
}

fn run_folder(folder: &Path, lenient: bool) -> (usize, String) {
    let mut paths: Vec<_> = std::fs::read_dir(folder)
        .expect("каталог случаев")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "case")
        })
        .collect();
    paths.sort();
    let (mut total, mut report) = (0, String::new());
    for path in paths {
        let (count, failures) = run_file(&path, lenient);
        total += count;
        for failure in failures {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let _ = writeln!(report, "{name}:{failure}");
        }
    }
    (total, report)
}

#[test]
fn documented_results() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases");
    let (total, report) = run_folder(&folder, false);
    assert!(total > 0, "случаи не найдены");
    assert!(report.is_empty(), "расхождения:\n{report}");
}

#[test]
fn external_results() {
    let Some(folder) = std::env::var_os("RUSTOFFICE_CASES") else {
        return;
    };
    let (total, report) = run_folder(
        Path::new(&folder),
        std::env::var_os("RUSTOFFICE_STRICT").is_none(),
    );
    let failed = report
        .lines()
        .filter(|line| line.trim_start().starts_with("вышло"))
        .count();
    assert!(
        report.is_empty(),
        "проверено {total}, расхождений {failed}:\n{report}"
    );
}
