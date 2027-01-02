//! Готовые шаги запроса: действие превращается в текст на языке M и встаёт в
//! конец внешнего `let`, как это делает редактор Power Query.

use ro_i18n::{Language, Phrase};

use crate::document::Document;
use crate::fault::Fault;
use crate::syntax::{TokenKind as Token, quote_name, quote_text as quoted, tokens};

/// Как сравнить значение столбца.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Test {
    #[default]
    Equal,
    Different,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    /// Сравнение текста не различает регистр букв.
    Contains,
    Lacks,
    Begins,
    Ends,
    Blank,
    Filled,
}

impl Test {
    pub const ALL: [Self; 12] = [
        Self::Equal,
        Self::Different,
        Self::Greater,
        Self::GreaterOrEqual,
        Self::Less,
        Self::LessOrEqual,
        Self::Contains,
        Self::Lacks,
        Self::Begins,
        Self::Ends,
        Self::Blank,
        Self::Filled,
    ];

    pub fn title(self) -> Phrase {
        match self {
            Self::Equal => Phrase::new("равно", "equals"),
            Self::Different => Phrase::new("не равно", "does not equal"),
            Self::Greater => Phrase::new("больше", "is greater than"),
            Self::GreaterOrEqual => Phrase::new("больше или равно", "is at least"),
            Self::Less => Phrase::new("меньше", "is less than"),
            Self::LessOrEqual => Phrase::new("меньше или равно", "is at most"),
            Self::Contains => Phrase::new("содержит", "contains"),
            Self::Lacks => Phrase::new("не содержит", "does not contain"),
            Self::Begins => Phrase::new("начинается с", "begins with"),
            Self::Ends => Phrase::new("заканчивается на", "ends with"),
            Self::Blank => Phrase::new("пусто", "is blank"),
            Self::Filled => Phrase::new("не пусто", "is not blank"),
        }
    }

    pub fn needs_value(self) -> bool {
        !matches!(self, Self::Blank | Self::Filled)
    }

    fn is_textual(self) -> bool {
        matches!(
            self,
            Self::Contains | Self::Lacks | Self::Begins | Self::Ends
        )
    }
}

/// Значение для сравнения или замены.
#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    Null,
    Text(String),
    Number(f64),
    Logical(bool),
    /// Год, месяц, день.
    Date(i32, u32, u32),
    /// Начало дня для столбца, где хранится и время.
    Moment(i32, u32, u32),
}

impl Literal {
    fn code(&self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Text(text) => quoted(text),
            Self::Number(number) => format!("{number}"),
            Self::Logical(value) => value.to_string(),
            Self::Date(year, month, day) => format!("#date({year}, {month}, {day})"),
            Self::Moment(year, month, day) => {
                format!("#datetime({year}, {month}, {day}, 0, 0, 0)")
            }
        }
    }
}

/// Тип столбца.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColumnType {
    #[default]
    Text,
    Number,
    Whole,
    Date,
    Moment,
    Logical,
}

impl ColumnType {
    pub const ALL: [Self; 6] = [
        Self::Text,
        Self::Number,
        Self::Whole,
        Self::Date,
        Self::Moment,
        Self::Logical,
    ];

    pub fn title(self) -> Phrase {
        match self {
            Self::Text => Phrase::new("текст", "text"),
            Self::Number => Phrase::new("число", "number"),
            Self::Whole => Phrase::new("целое число", "whole number"),
            Self::Date => Phrase::new("дата", "date"),
            Self::Moment => Phrase::new("дата и время", "date and time"),
            Self::Logical => Phrase::new("логическое", "true or false"),
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Text => "type text",
            Self::Number => "type number",
            Self::Whole => "Int64.Type",
            Self::Date => "type date",
            Self::Moment => "type datetime",
            Self::Logical => "type logical",
        }
    }
}

/// Что посчитать по группе.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Total {
    #[default]
    Sum,
    Average,
    Min,
    Max,
    Rows,
    Distinct,
}

impl Total {
    pub const ALL: [Self; 6] = [
        Self::Sum,
        Self::Average,
        Self::Min,
        Self::Max,
        Self::Rows,
        Self::Distinct,
    ];

    pub fn title(self) -> Phrase {
        match self {
            Self::Sum => Phrase::new("Сумма", "Sum"),
            Self::Average => Phrase::new("Среднее", "Average"),
            Self::Min => Phrase::new("Минимум", "Min"),
            Self::Max => Phrase::new("Максимум", "Max"),
            Self::Rows => Phrase::new("Число строк", "Row count"),
            Self::Distinct => Phrase::new("Число разных", "Distinct count"),
        }
    }

    fn code(self, column: &str) -> String {
        let list = field(column);
        match self {
            Self::Sum => format!("each List.Sum({list}), type nullable number"),
            Self::Average => format!("each List.Average({list}), type nullable number"),
            Self::Min => format!("each List.Min({list})"),
            Self::Max => format!("each List.Max({list})"),
            Self::Rows => "each Table.RowCount(_), Int64.Type".to_owned(),
            Self::Distinct => format!("each List.Count(List.Distinct({list})), Int64.Type"),
        }
    }
}

/// Какие строки оставить при объединении.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Join {
    /// Все строки первой таблицы и найденное во второй.
    #[default]
    Left,
    Inner,
    Full,
    /// Строки первой таблицы без пары.
    Missing,
}

impl Join {
    pub const ALL: [Self; 4] = [Self::Left, Self::Inner, Self::Full, Self::Missing];

    pub fn title(self) -> Phrase {
        match self {
            Self::Left => Phrase::new("все строки этого запроса", "all rows of this query"),
            Self::Inner => Phrase::new("только совпавшие строки", "matching rows only"),
            Self::Full => Phrase::new("все строки обоих", "all rows of both"),
            Self::Missing => Phrase::new("строки без пары", "rows without a match"),
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Left => "JoinKind.LeftOuter",
            Self::Inner => "JoinKind.Inner",
            Self::Full => "JoinKind.FullOuter",
            Self::Missing => "JoinKind.LeftAnti",
        }
    }
}

/// Действие над таблицей предыдущего шага.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Keep(Vec<String>),
    Remove(Vec<String>),
    Rename {
        column: String,
        name: String,
    },
    /// Строки, которые подходят под условие, остаются.
    Filter {
        column: String,
        test: Test,
        value: Literal,
    },
    Sort {
        column: String,
        is_descending: bool,
    },
    Type {
        column: String,
        kind: ColumnType,
        /// Как записаны числа и даты: `ru-RU`.
        culture: Option<String>,
    },
    Replace {
        column: String,
        from: Literal,
        to: Literal,
    },
    /// Делит текст на столбцы `Имя.1`, `Имя.2` и так далее.
    Split {
        column: String,
        delimiter: String,
        count: usize,
    },
    Headers,
    First(u32),
    Skip(u32),
    /// Убирает повторы. Пустой список — по всем столбцам.
    Distinct(Vec<String>),
    DropBlankRows,
    DropErrors(Vec<String>),
    FillDown(String),
    Trim(String),
    Group {
        by: Vec<String>,
        column: String,
        total: Total,
        name: String,
    },
    /// Новый столбец по формуле M: `[Цена] * [Число]`.
    Custom {
        name: String,
        formula: String,
    },
    Index(String),
    /// Строки другого запроса после строк этого.
    Append(String),
    /// Столбцы другого запроса по совпадению ключа.
    Merge {
        query: String,
        key: String,
        other: String,
        columns: Vec<String>,
        join: Join,
        /// Сколько процентов знаков должно совпасть. `None` — ключи равны.
        likeness: Option<u32>,
    },
    /// Значения столбца становятся заголовками.
    Pivot {
        names: String,
        values: String,
    },
    /// Все столбцы, кроме этих, превращаются в пары «признак — значение».
    Unpivot(Vec<String>),
}

/// Список имён столбцов.
fn names(columns: &[String]) -> String {
    let all: Vec<String> = columns.iter().map(|own| quoted(own)).collect();
    format!("{{{}}}", all.join(", "))
}

/// Обращение к полю строки. Имя со знаками пишется в кавычках.
fn field(name: &str) -> String {
    let is_plain = name.chars().next().is_some_and(char::is_alphabetic)
        && name
            .chars()
            .all(|own| own.is_alphanumeric() || own == '_' || own == ' ')
        && !name.ends_with(' ')
        && !name.contains("  ");
    if is_plain {
        format!("[{name}]")
    } else {
        format!("[#{}]", quoted(name))
    }
}

impl Step {
    /// Имя шага. Excel называет шаги так же.
    fn title(&self) -> Phrase {
        match self {
            Self::Keep(_) => Phrase::new("Другие удаленные столбцы", "Removed Other Columns"),
            Self::Remove(_) => Phrase::new("Удаленные столбцы", "Removed Columns"),
            Self::Rename { .. } => Phrase::new("Переименованные столбцы", "Renamed Columns"),
            Self::Filter { .. } => Phrase::new("Строки с примененным фильтром", "Filtered Rows"),
            Self::Sort { .. } => Phrase::new("Сортированные строки", "Sorted Rows"),
            Self::Type { .. } => Phrase::new("Измененный тип", "Changed Type"),
            Self::Replace { .. } => Phrase::new("Замененное значение", "Replaced Value"),
            Self::Split { .. } => Phrase::new(
                "Разделить столбец по разделителю",
                "Split Column by Delimiter",
            ),
            Self::Headers => Phrase::new("Повышенные заголовки", "Promoted Headers"),
            Self::First(_) => Phrase::new("Сохраненные первые строки", "Kept First Rows"),
            Self::Skip(_) => Phrase::new("Удаленные верхние строки", "Removed Top Rows"),
            Self::Distinct(_) => Phrase::new("Удаленные дубликаты", "Removed Duplicates"),
            Self::DropBlankRows => Phrase::new("Удаленные пустые строки", "Removed Blank Rows"),
            Self::DropErrors(_) => Phrase::new("Удаленные ошибки", "Removed Errors"),
            Self::FillDown(_) => Phrase::new("Заполнение вниз", "Filled Down"),
            Self::Trim(_) => Phrase::new("Усеченный текст", "Trimmed Text"),
            Self::Group { .. } => Phrase::new("Сгруппированные строки", "Grouped Rows"),
            Self::Custom { .. } => Phrase::new("Добавлен пользовательский объект", "Added Custom"),
            Self::Index(_) => Phrase::new("Добавлен индекс", "Added Index"),
            Self::Append(_) => Phrase::new("Добавленный запрос", "Appended Query"),
            Self::Merge { .. } => Phrase::new("Объединенные запросы", "Merged Queries"),
            Self::Pivot { .. } => Phrase::new("Сведенный столбец", "Pivoted Column"),
            Self::Unpivot(_) => {
                Phrase::new("Несвернутые другие столбцы", "Unpivoted Other Columns")
            }
        }
    }

    /// Выражение шага над таблицей `from`.
    fn code(&self, from: &str, language: Language) -> String {
        match self {
            Self::Keep(columns) => format!("Table.SelectColumns({from}, {})", names(columns)),
            Self::Remove(columns) => format!("Table.RemoveColumns({from}, {})", names(columns)),
            Self::Rename { column, name } => format!(
                "Table.RenameColumns({from}, {{{{{}, {}}}}})",
                quoted(column),
                quoted(name)
            ),
            Self::Filter {
                column,
                test,
                value,
            } => format!(
                "Table.SelectRows({from}, each {})",
                condition(column, *test, value)
            ),
            Self::Sort {
                column,
                is_descending,
            } => {
                let order = match is_descending {
                    true => "Order.Descending",
                    false => "Order.Ascending",
                };
                format!("Table.Sort({from}, {{{{{}, {order}}}}})", quoted(column))
            }
            Self::Type {
                column,
                kind,
                culture,
            } => {
                let culture = culture.as_deref().map(quoted);
                let culture = culture.map_or_else(String::new, |own| format!(", {own}"));
                format!(
                    "Table.TransformColumnTypes({from}, {{{{{}, {}}}}}{culture})",
                    quoted(column),
                    kind.code()
                )
            }
            Self::Replace {
                column,
                from: old,
                to,
            } => {
                let is_text =
                    matches!((old, to), (Literal::Text(old), Literal::Text(_)) if !old.is_empty());
                let replacer = match is_text {
                    true => "Replacer.ReplaceText",
                    false => "Replacer.ReplaceValue",
                };
                format!(
                    "Table.ReplaceValue({from}, {}, {}, {replacer}, {{{}}})",
                    old.code(),
                    to.code(),
                    quoted(column)
                )
            }
            Self::Split {
                column,
                delimiter,
                count,
            } => {
                let parts: Vec<String> = (1..=(*count).max(1))
                    .map(|number| format!("{column}.{number}"))
                    .collect();
                format!(
                    "Table.SplitColumn({from}, {}, Splitter.SplitTextByDelimiter({}, QuoteStyle.Csv), {})",
                    quoted(column),
                    quoted(delimiter),
                    names(&parts)
                )
            }
            Self::Headers => format!("Table.PromoteHeaders({from}, [PromoteAllScalars=true])"),
            Self::First(count) => format!("Table.FirstN({from}, {count})"),
            Self::Skip(count) => format!("Table.Skip({from}, {count})"),
            Self::Distinct(columns) if columns.is_empty() => format!("Table.Distinct({from})"),
            Self::Distinct(columns) => format!("Table.Distinct({from}, {})", names(columns)),
            Self::DropBlankRows => format!(
                "Table.SelectRows({from}, each not List.IsEmpty(List.RemoveMatchingItems(Record.FieldValues(_), {{\"\", null}})))"
            ),
            Self::DropErrors(columns) if columns.is_empty() => {
                format!("Table.RemoveRowsWithErrors({from})")
            }
            Self::DropErrors(columns) => {
                format!("Table.RemoveRowsWithErrors({from}, {})", names(columns))
            }
            Self::FillDown(column) => format!("Table.FillDown({from}, {{{}}})", quoted(column)),
            Self::Trim(column) => format!(
                "Table.TransformColumns({from}, {{{{{}, Text.Trim, type text}}}})",
                quoted(column)
            ),
            Self::Group {
                by,
                column,
                total,
                name,
            } => format!(
                "Table.Group({from}, {}, {{{{{}, {}}}}})",
                names(by),
                quoted(name),
                total.code(column)
            ),
            Self::Custom { name, formula } => format!(
                "Table.AddColumn({from}, {}, each {})",
                quoted(name),
                formula.trim().trim_start_matches('=').trim()
            ),
            Self::Index(name) => {
                format!(
                    "Table.AddIndexColumn({from}, {}, 1, 1, Int64.Type)",
                    quoted(name)
                )
            }
            Self::Append(query) => format!("Table.Combine({{{from}, {}}})", quote_name(query)),
            Self::Merge {
                query,
                key,
                other,
                columns,
                join,
                likeness,
            } => {
                let nested = quoted(query);
                let (function, options) = match likeness {
                    Some(percent) => (
                        "Table.FuzzyNestedJoin",
                        format!(", [Threshold={}]", f64::from((*percent).min(100)) / 100.0),
                    ),
                    None => ("Table.NestedJoin", String::new()),
                };
                let joined = format!(
                    "{function}({from}, {{{}}}, {}, {{{}}}, {nested}, {}{options})",
                    quoted(key),
                    quote_name(query),
                    quoted(other),
                    join.code()
                );
                if columns.is_empty() || *join == Join::Missing {
                    return format!("Table.RemoveColumns({joined}, {{{nested}}})");
                }
                let titles: Vec<String> = columns
                    .iter()
                    .map(|column| format!("{query}.{column}"))
                    .collect();
                format!(
                    "Table.ExpandTableColumn({joined}, {nested}, {}, {})",
                    names(columns),
                    names(&titles)
                )
            }
            Self::Pivot { names, values } => {
                // Заголовком может стать только текст.
                let (names, values) = (quoted(names), quoted(values));
                let typed =
                    format!("Table.TransformColumnTypes({from}, {{{{{names}, type text}}}})");
                format!(
                    "let Typed = {typed}, Names = List.RemoveNulls(List.Distinct(Table.Column(Typed, {names}))) \
                     in Table.Pivot(Typed, Names, {names}, {values}, List.Sum)"
                )
            }
            Self::Unpivot(columns) => {
                let (attribute, value) =
                    language.pick(("Атрибут", "Значение"), ("Attribute", "Value"));
                format!(
                    "Table.UnpivotOtherColumns({from}, {}, {}, {})",
                    names(columns),
                    quoted(attribute),
                    quoted(value)
                )
            }
        }
    }
}

fn condition(column: &str, test: Test, value: &Literal) -> String {
    let own = field(column);
    if test.is_textual() {
        let text = match value {
            Literal::Text(text) => quoted(text),
            other => quoted(other.code().trim_matches('"')),
        };
        // Пустая ячейка ничего не содержит, число ищется по своей записи.
        let call = |name: &str| {
            format!("Text.{name}(Text.From({own} ?? \"\"), {text}, Comparer.OrdinalIgnoreCase)")
        };
        return match test {
            Test::Lacks => format!("not {}", call("Contains")),
            Test::Begins => call("StartsWith"),
            Test::Ends => call("EndsWith"),
            _ => call("Contains"),
        };
    }
    let sign = match test {
        Test::Blank => return format!("{own} = null or {own} = \"\""),
        Test::Filled => return format!("{own} <> null and {own} <> \"\""),
        Test::Different => "<>",
        Test::Greater => ">",
        Test::GreaterOrEqual => ">=",
        Test::Less => "<",
        Test::LessOrEqual => "<=",
        _ => "=",
    };
    let compared = format!("{own} {sign} {}", value.code());
    match test {
        // Сравнение с пустым даёт null, а отбору нужен ответ.
        Test::Equal | Test::Different => compared,
        _ => format!("{own} <> null and {compared}"),
    }
}

/// Внешний `let`: места шагов, слова `in` и выражения после него.
struct Frame {
    /// Начало имени и конец выражения каждого шага.
    steps: Vec<std::ops::Range<usize>>,
    /// Место слова `in`.
    close: usize,
    body: std::ops::Range<usize>,
    tokens: Vec<crate::syntax::Token>,
}

fn frame(text: &str) -> Result<Option<Frame>, Fault> {
    let all = tokens(text)?;
    if !matches!(all.first().map(|own| &own.kind), Some(Token::Word("let"))) {
        return Ok(None);
    }
    let (mut depth, mut nested) = (0usize, 0usize);
    let mut steps = Vec::new();
    let mut start = 0;
    for (at, token) in all.iter().enumerate() {
        match token.kind {
            Token::Word("let") => {
                depth += 1;
                if depth == 1 {
                    start = all[at + 1].start;
                }
            }
            Token::Word("in") => {
                depth -= usize::from(depth > 0);
                if depth == 0 {
                    steps.push(start..all[at - 1].end);
                    let end = all.iter().rev().find(|own| own.kind != Token::End);
                    let end = end.map_or(text.len(), |own| own.end);
                    return Ok(Some(Frame {
                        steps,
                        close: token.start,
                        body: all[at + 1].start..end,
                        tokens: all,
                    }));
                }
            }
            Token::Sign("(" | "[" | "{") => nested += 1,
            Token::Sign(")" | "]" | "}") => nested = nested.saturating_sub(1),
            Token::Sign(",") if depth == 1 && nested == 0 => {
                steps.push(start..all[at - 1].end);
                start = all[at + 1].start;
            }
            _ => {}
        }
    }
    Ok(None)
}

impl Frame {
    /// Места, где после `from` названо это имя. Поле строки `[Имя]` и имя
    /// поля записи `[Имя = 1]` к шагу не относятся.
    fn mentions(&self, name: &str, from: usize) -> Vec<std::ops::Range<usize>> {
        let all = &self.tokens;
        let sign = |at: Option<usize>, wanted: &str| {
            let token = at.and_then(|at| all.get(at));
            matches!(token.map(|own| &own.kind), Some(Token::Sign(own)) if *own == wanted)
        };
        let named = all.iter().enumerate().filter(|(_, own)| {
            let is_name = match &own.kind {
                Token::Name(own) | Token::Quoted(own) => **own == *name,
                _ => false,
            };
            is_name && own.start >= from
        });
        named
            .filter(|(at, _)| {
                let is_field = sign(at.checked_sub(1), "[") && sign(Some(at + 1), "]");
                !is_field && !sign(Some(at + 1), "=")
            })
            .map(|(_, own)| own.start..own.end)
            .collect()
    }
}

/// Заменяет участки текста. Они не пересекаются.
fn edited(text: &str, mut edits: Vec<(std::ops::Range<usize>, String)>) -> String {
    edits.sort_by_key(|(range, _)| (range.start, range.end));
    let mut output = String::with_capacity(text.len());
    let mut at = 0;
    for (range, new) in edits {
        output.push_str(&text[at..range.start]);
        output.push_str(&new);
        at = range.end;
    }
    output.push_str(&text[at..]);
    output
}

fn no_step(name: &str) -> Fault {
    Fault::expression(
        format!("в запросе нет шага {name}"),
        format!("the query has no step {name}"),
    )
}

/// Запрос, его шаги и номер нужного шага.
fn located(text: &str, name: &str) -> Result<(Frame, Vec<String>, usize), Fault> {
    let steps = Document::steps(text)?;
    let at = steps.iter().position(|own| own == name);
    let frame = frame(text)?.filter(|own| own.steps.len() == steps.len());
    match (frame, at) {
        (Some(frame), Some(at)) => Ok((frame, steps, at)),
        _ => Err(no_step(name)),
    }
}

/// Имя, которого среди шагов ещё нет: `Сортированные строки1`.
fn free(steps: &[String], base: &str) -> String {
    let is_free = |name: &String| !steps.contains(name);
    let mut names =
        std::iter::once(base.to_owned()).chain((1..).map(|number: u32| format!("{base}{number}")));
    names.find(is_free).unwrap_or_default()
}

/// Добавляет шаг в конец запроса и делает его ответом.
///
/// Запрос без `let` становится первым шагом. Выражение после `in` тоже
/// получает своё имя, чтобы новый шаг мог на него сослаться.
pub fn append(text: &str, step: &Step, language: Language) -> Result<String, Fault> {
    let steps = Document::steps(text)?;
    let text = text.trim();
    let title = free(&steps, step.title().get(language));
    let name = quote_name(&title);
    let Some(frame) = frame(text)? else {
        let first = language.pick("Источник", "Source");
        let output = format!(
            "let\n    {first} = {text},\n    {name} = {}\nin\n    {name}",
            step.code(first, language)
        );
        Document::steps(&output)?;
        return Ok(output);
    };
    let body = &text[frame.body.clone()];
    let known = steps
        .iter()
        .find(|own| quote_name(own) == body || *own == body);
    let (extra, from) = match known {
        Some(_) => (String::new(), body.to_owned()),
        None => {
            let own = quote_name(&free(&steps, language.pick("Результат", "Result")));
            (format!(",\n    {own} = {body}"), own)
        }
    };
    let last = frame.steps.last().map_or(0, |own| own.end);
    let notes = text[last..frame.close].trim_end();
    let output = format!(
        "{}{extra},{notes}\n    {name} = {}\nin\n    {name}",
        &text[..last],
        step.code(&from, language)
    );
    // Своя формула пользователя может оказаться с ошибкой.
    Document::steps(&output)?;
    Ok(output)
}

/// Ставит шаг сразу после `after`. Всё, что опиралось на `after`, берёт теперь
/// новый шаг.
pub fn insert(text: &str, after: &str, step: &Step, language: Language) -> Result<String, Fault> {
    let text = text.trim();
    let (frame, steps, at) = located(text, after)?;
    let name = quote_name(&free(&steps, step.title().get(language)));
    let end = frame.steps[at].end;
    let mentions = frame.mentions(after, end).into_iter();
    let mut edits: Vec<_> = mentions.map(|own| (own, name.clone())).collect();
    let code = step.code(&quote_name(after), language);
    edits.push((end..end, format!(",\n    {name} = {code}")));
    let output = edited(text, edits);
    Document::steps(&output)?;
    Ok(output)
}

/// Убирает шаг. Следующие берут таблицу у шага перед ним.
pub fn remove(text: &str, name: &str) -> Result<String, Fault> {
    let text = text.trim();
    let (frame, steps, at) = located(text, name)?;
    let Some(before) = at.checked_sub(1) else {
        return Err(Fault::expression(
            "первый шаг убрать нельзя: на нём держится запрос",
            "the first step cannot be removed: the query rests on it",
        ));
    };
    let own = frame.steps[at].clone();
    let link = quote_name(&steps[before]);
    let mentions = frame.mentions(name, own.end).into_iter();
    let mut edits: Vec<_> = mentions.map(|own| (own, link.clone())).collect();
    match frame.steps.get(at + 1) {
        Some(next) => edits.push((own.start..next.start, String::new())),
        None => {
            // Запятая перед последним шагом уходит вместе с ним.
            let end = frame.steps[before].end;
            let comma = frame.tokens.iter().find(|own| own.start >= end);
            edits.extend(comma.map(|own| (own.start..own.end, String::new())));
            let start = text[..own.start].trim_end().len();
            // Замечание до конца строки не должно поглотить `in`.
            let rest = text[own.end..].trim_start_matches([' ', '\t']);
            let gap = match rest.starts_with(['\n', '\r']) {
                true => "",
                false => "\n",
            };
            edits.push((start..own.end, gap.to_owned()));
        }
    }
    let output = edited(text, edits);
    Document::steps(&output)?;
    Ok(output)
}

/// Переименовывает шаг вместе со ссылками на него.
pub fn rename(text: &str, name: &str, new: &str) -> Result<String, Fault> {
    let text = text.trim();
    let new = new.trim();
    let (frame, steps, at) = located(text, name)?;
    if new.is_empty() || steps.iter().any(|own| own == new) {
        return Err(Fault::expression(
            "имя шага пустое или уже занято",
            "the step name is empty or already taken",
        ));
    }
    let own = &frame.steps[at];
    let title = frame.tokens.iter().find(|token| token.start == own.start);
    let title = title.ok_or_else(|| no_step(name))?;
    let code = quote_name(new);
    let mentions = frame.mentions(name, title.end).into_iter();
    let mut edits: Vec<_> = mentions.map(|own| (own, code.clone())).collect();
    edits.push((title.start..title.end, code));
    let output = edited(text, edits);
    Document::steps(&output)?;
    Ok(output)
}
