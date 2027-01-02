//! Шаги запроса без кода: действие выбирают в списке, столбцы — из последнего
//! показанного ответа, а текст на языке M дописывает построитель.

use egui::{Button, ComboBox, TextEdit, Ui};
use ro_i18n::Language;
use ro_mashup::steps::{self, ColumnType, Join, Literal, Step, Test, Total};

/// Что сделать с таблицей.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Action {
    #[default]
    Filter,
    Sort,
    Keep,
    Remove,
    Rename,
    Type,
    Replace,
    Split,
    Trim,
    FillDown,
    Custom,
    Index,
    Group,
    Distinct,
    DropBlankRows,
    DropErrors,
    Headers,
    First,
    Skip,
    Append,
    Merge,
    Pivot,
    Unpivot,
}

impl Action {
    const ALL: [Self; 23] = [
        Self::Filter,
        Self::Sort,
        Self::Keep,
        Self::Remove,
        Self::Rename,
        Self::Type,
        Self::Replace,
        Self::Split,
        Self::Trim,
        Self::FillDown,
        Self::Custom,
        Self::Index,
        Self::Group,
        Self::Distinct,
        Self::DropBlankRows,
        Self::DropErrors,
        Self::Headers,
        Self::First,
        Self::Skip,
        Self::Append,
        Self::Merge,
        Self::Pivot,
        Self::Unpivot,
    ];

    fn title(self, language: Language) -> &'static str {
        let (russian, english) = match self {
            Self::Filter => ("Отобрать строки", "Filter rows"),
            Self::Sort => ("Упорядочить", "Sort"),
            Self::Keep => ("Оставить столбцы", "Keep columns"),
            Self::Remove => ("Убрать столбцы", "Remove columns"),
            Self::Rename => ("Переименовать столбец", "Rename a column"),
            Self::Type => ("Сменить тип", "Change the type"),
            Self::Replace => ("Заменить значения", "Replace values"),
            Self::Split => ("Разделить по знаку", "Split by delimiter"),
            Self::Trim => ("Убрать лишние пробелы", "Trim spaces"),
            Self::FillDown => ("Заполнить вниз", "Fill down"),
            Self::Custom => ("Столбец по формуле", "Custom column"),
            Self::Index => ("Номера строк", "Index column"),
            Self::Group => ("Сгруппировать", "Group"),
            Self::Distinct => ("Убрать повторы", "Remove duplicates"),
            Self::DropBlankRows => ("Убрать пустые строки", "Remove blank rows"),
            Self::DropErrors => ("Убрать строки с ошибками", "Remove rows with errors"),
            Self::Headers => ("Первая строка — заголовки", "Use the first row as headers"),
            Self::First => ("Оставить первые строки", "Keep first rows"),
            Self::Skip => ("Пропустить первые строки", "Skip first rows"),
            Self::Append => ("Добавить строки запроса", "Append a query"),
            Self::Merge => ("Объединить с запросом", "Merge with a query"),
            Self::Pivot => ("Значения — в заголовки", "Pivot a column"),
            Self::Unpivot => ("Столбцы — в строки", "Unpivot columns"),
        };
        language.pick(russian, english)
    }

    fn needs_query(self) -> bool {
        matches!(self, Self::Append | Self::Merge)
    }
}

/// Столбец последнего показанного ответа.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Column {
    pub name: String,
    /// Общий тип значений. `None` — значения разные или их нет.
    pub kind: Option<ColumnType>,
}

pub(super) struct Builder {
    columns: Vec<Column>,
    action: Action,
    /// Отмеченные столбцы, когда их может быть несколько.
    chosen: Vec<String>,
    column: String,
    second: String,
    query: String,
    value: String,
    other: String,
    name: String,
    count: u32,
    test: Test,
    kind: ColumnType,
    total: Total,
    join: Join,
    is_descending: bool,
    /// Объединять и похожие ключи, с опечатками.
    is_fuzzy: bool,
    likeness: u32,
}

impl Default for Builder {
    fn default() -> Self {
        Self {
            columns: Vec::new(),
            action: Action::default(),
            chosen: Vec::new(),
            column: String::new(),
            second: String::new(),
            query: String::new(),
            value: String::new(),
            other: String::new(),
            name: String::new(),
            count: 1,
            test: Test::default(),
            kind: ColumnType::Number,
            total: Total::default(),
            join: Join::default(),
            is_descending: false,
            is_fuzzy: false,
            likeness: 80,
        }
    }
}

/// Дата вида 31.12.2026 или 2026-12-31.
fn date(text: &str) -> Option<(i32, u32, u32)> {
    let parts = |sign| -> Option<[u32; 3]> {
        let parts: Option<Vec<u32>> = text.split(sign).map(|own| own.parse().ok()).collect();
        parts?.try_into().ok()
    };
    let (year, month, day) = match (parts('.'), parts('-')) {
        (Some([day, month, year]), _) | (_, Some([year, month, day])) => (year, month, day),
        _ => return None,
    };
    let is_real =
        (1..=9999).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day);
    is_real.then_some((year as i32, month, day))
}

fn number(text: &str) -> Option<f64> {
    let text: String = text.chars().filter(|own| !own.is_whitespace()).collect();
    let number: f64 = text.replace(',', ".").parse().ok()?;
    number.is_finite().then_some(number)
}

/// Значение в том виде, в каком его хранит столбец. Пустой ввод — пусто.
fn literal(text: &str, kind: Option<ColumnType>) -> Option<Literal> {
    let text = text.trim();
    if text.is_empty() {
        return Some(Literal::Null);
    }
    let logical = || match text.to_lowercase().as_str() {
        "истина" | "да" | "true" | "yes" => Some(Literal::Logical(true)),
        "ложь" | "нет" | "false" | "no" => Some(Literal::Logical(false)),
        _ => None,
    };
    match kind {
        Some(ColumnType::Text) => Some(Literal::Text(text.to_owned())),
        Some(ColumnType::Number | ColumnType::Whole) => number(text).map(Literal::Number),
        Some(ColumnType::Date) => date(text).map(|(y, m, d)| Literal::Date(y, m, d)),
        Some(ColumnType::Moment) => date(text).map(|(y, m, d)| Literal::Moment(y, m, d)),
        Some(ColumnType::Logical) => logical(),
        None => Some(number(text).map_or_else(|| Literal::Text(text.to_owned()), Literal::Number)),
    }
}

fn list<T: Copy + PartialEq>(
    ui: &mut Ui,
    title: &str,
    value: &mut T,
    all: &[T],
    name: impl Fn(T) -> String,
) {
    let label = ui.label(title);
    ComboBox::from_id_salt(title)
        .selected_text(name(*value))
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for own in all {
                ui.selectable_value(value, *own, name(*own));
            }
        })
        .response
        .labelled_by(label.id);
}

fn names(ui: &mut Ui, title: &str, value: &mut String, all: &[String]) {
    if !all.contains(value) {
        *value = all.first().cloned().unwrap_or_default();
    }
    let label = ui.label(title);
    ComboBox::from_id_salt(title)
        .selected_text(value.as_str())
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            for own in all {
                ui.selectable_value(value, own.clone(), own);
            }
        })
        .response
        .labelled_by(label.id);
}

fn field(ui: &mut Ui, title: &str, value: &mut String, hint: &str) {
    let label = ui.label(title);
    ui.add(
        TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    )
    .labelled_by(label.id);
}

impl Builder {
    pub fn columns(&mut self, columns: Vec<Column>) {
        self.columns = columns;
        let columns = &self.columns;
        self.chosen
            .retain(|name| columns.iter().any(|own| own.name == *name));
    }

    fn kind(&self) -> Option<ColumnType> {
        let own = self.columns.iter().find(|own| own.name == self.column);
        own.and_then(|own| own.kind)
    }

    /// Поля действия и кнопка. Возвращает готовый шаг.
    pub fn show(&mut self, ui: &mut Ui, language: Language, queries: &[String]) -> Option<Step> {
        if self.columns.is_empty() {
            ui.small(language.pick(
                "Чтобы добавлять шаги кнопками, покажите результат.",
                "Show the result to add steps with buttons.",
            ));
            return None;
        }
        let actions: Vec<Action> = Action::ALL
            .into_iter()
            .filter(|own| !own.needs_query() || !queries.is_empty())
            .collect();
        let title = language.pick("Новый шаг", "New step");
        list(ui, title, &mut self.action, &actions, |own| {
            own.title(language).to_owned()
        });
        self.fields(ui, language, queries);
        let step = self.step();
        let title = language.pick("Добавить шаг", "Add the step");
        let button = ui.add_enabled(step.is_some(), Button::new(title));
        step.filter(|_| button.clicked())
    }

    fn fields(&mut self, ui: &mut Ui, language: Language, queries: &[String]) {
        let all: Vec<String> = self.columns.iter().map(|own| own.name.clone()).collect();
        let column = language.pick("Столбец шага", "Step column");
        match self.action {
            Action::Filter => {
                names(ui, column, &mut self.column, &all);
                let title = language.pick("Условие", "Condition");
                list(ui, title, &mut self.test, &Test::ALL, |own| {
                    own.title().get(language).to_owned()
                });
                if self.test.needs_value() {
                    let hint = self.hint(language);
                    let title = language.pick("Значение", "Value");
                    field(ui, title, &mut self.value, hint);
                }
            }
            Action::Sort => {
                names(ui, column, &mut self.column, &all);
                let title = language.pick("По убыванию", "Descending");
                ui.checkbox(&mut self.is_descending, title);
            }
            Action::Keep | Action::Remove | Action::Unpivot | Action::Distinct => {
                let hint = match self.action {
                    Action::Unpivot => language.pick(
                        "Отмеченные столбцы останутся, остальные станут строками.",
                        "Ticked columns stay, the others become rows.",
                    ),
                    Action::Distinct => language.pick(
                        "Без отметок сравнивается вся строка.",
                        "Without ticks whole rows are compared.",
                    ),
                    _ => "",
                };
                self.ticks(ui, &all, hint);
            }
            Action::Rename => {
                names(ui, column, &mut self.column, &all);
                let title = language.pick("Новое имя", "New name");
                field(ui, title, &mut self.name, "");
            }
            Action::Type => {
                names(ui, column, &mut self.column, &all);
                let title = language.pick("Тип значений", "Value type");
                list(ui, title, &mut self.kind, &ColumnType::ALL, |own| {
                    own.title().get(language).to_owned()
                });
                let title = language.pick("Язык записи", "Written in");
                field(ui, title, &mut self.other, "ru-RU");
            }
            Action::Replace => {
                names(ui, column, &mut self.column, &all);
                let blank = language.pick("пусто", "blank");
                let title = language.pick("Что заменить", "Find");
                field(ui, title, &mut self.value, blank);
                let title = language.pick("На что", "Replace with");
                field(ui, title, &mut self.other, blank);
            }
            Action::Split => {
                names(ui, column, &mut self.column, &all);
                let title = language.pick("Разделитель", "Delimiter");
                ui.label(title);
                ui.text_edit_singleline(&mut self.value);
                let title = language.pick("Сколько столбцов", "Number of columns");
                self.number(ui, title, 2..=50);
            }
            Action::Trim | Action::FillDown => names(ui, column, &mut self.column, &all),
            Action::Custom => {
                let title = language.pick("Имя столбца", "Column name");
                field(ui, title, &mut self.name, "");
                let title = language.pick("Формула строки", "Row formula");
                let hint = language.pick("[Цена] * [Число]", "[Price] * [Count]");
                field(ui, title, &mut self.value, hint);
            }
            Action::Index => {
                let title = language.pick("Имя столбца", "Column name");
                field(ui, title, &mut self.name, "№");
            }
            Action::Group => {
                self.ticks(
                    ui,
                    &all,
                    language.pick("Отметьте столбцы групп.", "Tick the group columns."),
                );
                let title = language.pick("Посчитать", "Calculate");
                list(ui, title, &mut self.total, &Total::ALL, |own| {
                    own.title().get(language).to_owned()
                });
                if self.total != Total::Rows {
                    names(ui, column, &mut self.column, &all);
                }
                let title = language.pick("Имя итога", "Total name");
                field(ui, title, &mut self.name, "");
            }
            Action::First | Action::Skip => {
                let title = language.pick("Сколько строк", "Number of rows");
                self.number(ui, title, 1..=1_048_576);
            }
            Action::Append | Action::Merge => {
                let title = language.pick("Другой запрос", "The other query");
                names(ui, title, &mut self.query, queries);
                if self.action == Action::Merge {
                    let title = language.pick("Ключ этого запроса", "Key of this query");
                    names(ui, title, &mut self.column, &all);
                    let title = language.pick("Ключ другого запроса", "Key of the other query");
                    field(ui, title, &mut self.other, &self.column);
                    let title = language.pick("Строки в ответе", "Rows to return");
                    list(ui, title, &mut self.join, &Join::ALL, |own| {
                        own.title().get(language).to_owned()
                    });
                    let title = language.pick("Похожие ключи тоже", "Similar keys too");
                    ui.checkbox(&mut self.is_fuzzy, title)
                        .on_hover_text(language.pick(
                            "Сходятся ключи с опечаткой, другим регистром и порядком слов.",
                            "Keys with typos, another case or word order match too.",
                        ));
                    if self.is_fuzzy {
                        let title = language.pick("Сходство, %", "Similarity, %");
                        let label = ui.label(title);
                        ui.add(egui::DragValue::new(&mut self.likeness).range(50..=100))
                            .labelled_by(label.id);
                    }
                    if self.join != Join::Missing {
                        let title = language
                            .pick("Взять столбцы, через ;", "Columns to take, separated by ;");
                        field(ui, title, &mut self.value, "");
                    }
                }
            }
            Action::Pivot => {
                let title = language.pick("Столбец заголовков", "Header column");
                names(ui, title, &mut self.column, &all);
                let title = language.pick("Столбец значений", "Value column");
                names(ui, title, &mut self.second, &all);
            }
            Action::DropBlankRows | Action::DropErrors | Action::Headers => {}
        }
    }

    fn hint(&self, language: Language) -> &'static str {
        match self.kind() {
            Some(ColumnType::Number | ColumnType::Whole) => language.pick("число", "a number"),
            Some(ColumnType::Date | ColumnType::Moment) => {
                language.pick("31.12.2026", "2026-12-31")
            }
            Some(ColumnType::Logical) => language.pick("да или нет", "yes or no"),
            _ => "",
        }
    }

    fn number(&mut self, ui: &mut Ui, title: &str, range: std::ops::RangeInclusive<u32>) {
        self.count = self.count.clamp(*range.start(), *range.end());
        let label = ui.label(title);
        ui.add(egui::DragValue::new(&mut self.count).range(range))
            .labelled_by(label.id);
    }

    fn ticks(&mut self, ui: &mut Ui, all: &[String], hint: &str) {
        if !hint.is_empty() {
            ui.small(hint);
        }
        for name in all {
            let mut is_on = self.chosen.contains(name);
            if ui.checkbox(&mut is_on, name).changed() {
                match is_on {
                    true => self.chosen.push(name.clone()),
                    false => self.chosen.retain(|own| own != name),
                }
            }
        }
    }

    /// Шаг по заполненным полям. `None` — чего-то не хватает.
    fn step(&self) -> Option<Step> {
        let column = self.column.clone();
        let name = || {
            let name = self.name.trim();
            (!name.is_empty()).then(|| name.to_owned())
        };
        // Столбцы встают в порядке таблицы, а не отметок.
        let chosen: Vec<String> = self
            .columns
            .iter()
            .map(|own| own.name.clone())
            .filter(|own| self.chosen.contains(own))
            .collect();
        let some = || (!chosen.is_empty()).then(|| chosen.clone());
        Some(match self.action {
            Action::Filter => Step::Filter {
                column,
                test: self.test,
                value: match self.test.needs_value() {
                    true => {
                        literal(&self.value, self.kind()).filter(|own| *own != Literal::Null)?
                    }
                    false => Literal::Null,
                },
            },
            Action::Sort => Step::Sort {
                column,
                is_descending: self.is_descending,
            },
            Action::Keep => Step::Keep(some()?),
            Action::Remove if chosen.len() == self.columns.len() => return None,
            Action::Remove => Step::Remove(some()?),
            Action::Unpivot if chosen.len() == self.columns.len() => return None,
            Action::Unpivot => Step::Unpivot(some()?),
            Action::Distinct => Step::Distinct(chosen),
            Action::Rename => Step::Rename {
                column,
                name: name()?,
            },
            Action::Type => Step::Type {
                column,
                kind: self.kind,
                culture: Some(self.other.trim().to_owned()).filter(|own| !own.is_empty()),
            },
            Action::Replace => Step::Replace {
                column,
                from: literal(&self.value, self.kind())?,
                to: literal(&self.other, self.kind())?,
            },
            Action::Split if self.value.is_empty() => return None,
            Action::Split => Step::Split {
                column,
                delimiter: self.value.clone(),
                count: self.count as usize,
            },
            Action::Trim => Step::Trim(column),
            Action::FillDown => Step::FillDown(column),
            Action::Custom if self.value.trim().is_empty() => return None,
            Action::Custom => Step::Custom {
                name: name()?,
                formula: self.value.clone(),
            },
            Action::Index => Step::Index(name().unwrap_or_else(|| "№".to_owned())),
            Action::Group => Step::Group {
                by: some()?,
                column,
                total: self.total,
                name: name()?,
            },
            Action::DropBlankRows => Step::DropBlankRows,
            Action::DropErrors => Step::DropErrors(Vec::new()),
            Action::Headers => Step::Headers,
            Action::First => Step::First(self.count),
            Action::Skip => Step::Skip(self.count),
            Action::Append => Step::Append(self.query.clone()),
            Action::Merge => {
                let other = self.other.trim();
                Step::Merge {
                    query: self.query.clone(),
                    key: column.clone(),
                    other: match other.is_empty() {
                        true => column,
                        false => other.to_owned(),
                    },
                    columns: self
                        .value
                        .split(';')
                        .map(|own| own.trim().to_owned())
                        .filter(|own| !own.is_empty())
                        .collect(),
                    join: self.join,
                    likeness: self.is_fuzzy.then_some(self.likeness),
                }
            }
            Action::Pivot if self.column == self.second => return None,
            Action::Pivot => Step::Pivot {
                names: column,
                values: self.second.clone(),
            },
        })
    }

    /// Поля добавленного шага больше не нужны.
    fn clear(&mut self) {
        for own in [&mut self.value, &mut self.other, &mut self.name] {
            own.clear();
        }
        self.chosen.clear();
    }

    /// Дописывает шаг в текст запроса: после `after` или в конец.
    pub fn add(
        &mut self,
        text: &str,
        after: Option<&str>,
        step: &Step,
        language: Language,
    ) -> Result<String, ro_mashup::Fault> {
        let text = match after {
            Some(after) => steps::insert(text, after, step, language)?,
            None => steps::append(text, step, language)?,
        };
        self.clear();
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_follow_the_column_type() {
        let text = |own: &str| Some(Literal::Text(own.to_owned()));
        assert_eq!(literal("12", Some(ColumnType::Text)), text("12"));
        assert_eq!(
            literal("1 200,5", Some(ColumnType::Number)),
            Some(Literal::Number(1200.5))
        );
        assert_eq!(literal("много", Some(ColumnType::Number)), None);
        assert_eq!(
            literal("31.12.2026", Some(ColumnType::Date)),
            Some(Literal::Date(2026, 12, 31))
        );
        assert_eq!(
            literal("2026-12-31", Some(ColumnType::Moment)),
            Some(Literal::Moment(2026, 12, 31))
        );
        assert_eq!(literal("31.13.2026", Some(ColumnType::Date)), None);
        assert_eq!(
            literal("Да", Some(ColumnType::Logical)),
            Some(Literal::Logical(true))
        );
        assert_eq!(literal("7", None), Some(Literal::Number(7.0)));
        assert_eq!(literal("семь", None), text("семь"));
        assert_eq!(literal(" ", None), Some(Literal::Null));
    }
}
