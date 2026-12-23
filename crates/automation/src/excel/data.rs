//! Поиск, замена, сортировка, отбор и заполнение.

use std::collections::{BTreeMap, HashSet};

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_calc::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, Relation, SheetId, general_text};
use ro_i18n::{Language, Phrase};
use ro_sheets::{
    ColumnFilter, Entry, FilterKind, Join, RowFilter, SeriesKind, SheetLine, SortArea, SortKey,
    Test, Top, parse_entry,
};

use super::Excel;
use super::cells::chosen;
use super::thing::{Thing, Unit, Zone, moved};
use crate::given::{arranged, given as present, needed, truth, whole};

const SORT_ROWS: Phrase = Phrase::new(
    "сортировка столбцов слева направо пока недоступна",
    "sorting columns from left to right is not available yet",
);
const NOTHING_FOUND: Phrase = Phrase::new("подходящих ячеек нет", "no cells were found");
const FILTER: Phrase = Phrase::new(
    "такой вид отбора пока недоступен",
    "this kind of filter is not available yet",
);
const FILL: Phrase = Phrase::new(
    "такой вид заполнения пока недоступен",
    "this kind of fill is not available yet",
);
const SPECIAL: Phrase = Phrase::new(
    "такой вид ячеек пока не отбирается",
    "this kind of cells cannot be selected yet",
);

/// Последний поиск: его продолжает `FindNext`.
#[derive(Debug, Clone)]
pub(super) struct Search {
    what: String,
    in_formulas: bool,
    is_whole: bool,
    is_exact: bool,
    by_columns: bool,
    is_back: bool,
}

/// Подходит ли текст образцу. Знаки `*`, `?` и `~` — как в поиске Excel.
fn matches(text: &str, own: &Search) -> bool {
    let fold = |text: &str| match own.is_exact {
        true => text.to_owned(),
        false => text.to_lowercase(),
    };
    let (text, mut what) = (fold(text), fold(&own.what));
    if !own.is_whole {
        what = format!("*{what}*");
    }
    fits(&text.chars().collect::<Vec<_>>(), &tokens(&what))
}

enum Token {
    Letter(char),
    One,
    Many,
}

fn tokens(what: &str) -> Vec<Token> {
    let mut letters = what.chars().peekable();
    let mut output = Vec::new();
    while let Some(letter) = letters.next() {
        output.push(match letter {
            '*' if matches!(output.last(), Some(Token::Many)) => continue,
            '*' => Token::Many,
            '?' => Token::One,
            '~' => match letters.next_if(|next| matches!(next, '*' | '?' | '~')) {
                Some(next) => Token::Letter(next),
                None => Token::Letter('~'),
            },
            letter => Token::Letter(letter),
        });
    }
    output
}

/// Сравнение с возвратом только к последней звёздочке: время не растёт
/// как степень.
fn fits(text: &[char], what: &[Token]) -> bool {
    let (mut at, mut token) = (0, 0);
    let mut back: Option<(usize, usize)> = None;
    while at < text.len() {
        match what.get(token) {
            Some(Token::Many) => {
                back = Some((token + 1, at));
                token += 1;
            }
            Some(Token::One) => (at, token) = (at + 1, token + 1),
            Some(Token::Letter(own)) if *own == text[at] => (at, token) = (at + 1, token + 1),
            _ => match back {
                Some((after, from)) => {
                    back = Some((after, from + 1));
                    (at, token) = (from + 1, after);
                }
                None => return false,
            },
        }
    }
    what[token..].iter().all(|own| matches!(own, Token::Many))
}

/// Подбирает размер по содержимому. Точную ширину знает только окно, здесь она
/// оценивается по числу знаков.
pub(super) fn fit(excel: &mut Excel, zone: &Zone) -> Result<(), Fault> {
    let is_rows = zone.unit == Unit::Rows || zone.first().columns() == MAX_COLUMNS;
    if is_rows {
        // Без своей высоты строка занимает обычную.
        for range in &zone.ranges {
            let start = Cell::new(range.start.row, 0);
            let end = Cell::new(range.end.row, MAX_COLUMNS - 1);
            let own = excel.zone(zone.sheet, Range::new(start, end));
            let height = excel
                .book()
                .layout(zone.sheet)
                .map(|own| own.default_height);
            excel.resize_lines(&own, SheetLine::Rows, height.unwrap_or(15.0))?;
        }
        return Ok(());
    }
    let mut widths: BTreeMap<u32, f64> = BTreeMap::new();
    for cell in excel.inside(zone).ranges.iter().flat_map(|own| own.cells()) {
        let key = CellKey::new(zone.sheet, cell);
        if excel.book().book.value(key).is_blank() {
            continue;
        }
        let format = excel.book().format(key);
        let scale = format.size / 11.0 * if format.bold { 1.08 } else { 1.0 };
        let text = excel.book().shown(key, excel.language).text;
        let longest = text.lines().map(|line| line.chars().count()).max();
        let width = (longest.unwrap_or(0) as f64 + 1.0) * scale;
        let known = widths.entry(cell.column).or_default();
        *known = known.max(width.min(255.0));
    }
    for (column, width) in widths {
        let range = Range::new(Cell::new(0, column), Cell::new(MAX_ROWS - 1, column));
        let own = excel.zone(zone.sheet, range);
        excel.resize_lines(&own, SheetLine::Columns, super::look::points(width))?;
    }
    Ok(())
}

impl Excel {
    pub(super) fn of_data(
        &mut self,
        zone: &Zone,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "find" => self.find(zone, given),
            "findnext" | "findprevious" => {
                let [after] = arranged(given, ["after"])?;
                let mut own = self.sought.clone().ok_or(Fault::ARGUMENT)?;
                own.is_back = member == "findprevious";
                self.look_for(zone, &own, &after)
            }
            "replace" => self.replace(zone, given),
            "sort" => {
                self.sort(zone, given)?;
                Ok(Value::Boolean(true))
            }
            "autofilter" => {
                self.filter(zone, given)?;
                Ok(Value::Boolean(true))
            }
            "autofill" => {
                self.fill(zone, given)?;
                Ok(Value::Boolean(true))
            }
            "filldown" | "fillup" | "fillright" | "fillleft" => {
                self.spread(zone, member)?;
                Ok(Value::Boolean(true))
            }
            "removeduplicates" => {
                self.remove_duplicates(zone, given)?;
                Ok(Value::Empty)
            }
            "specialcells" => self.special(zone, given),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn searched(&self, key: CellKey, in_formulas: bool) -> String {
        match in_formulas {
            true => match self.formula_at(key, self.language) {
                Value::Text(own) => own.to_string(),
                _ => String::new(),
            },
            false => self.book().shown(key, self.language).text,
        }
    }

    fn find(&mut self, zone: &Zone, given: &[Given]) -> Result<Value, Fault> {
        const NAMES: [&str; 9] = [
            "what",
            "after",
            "lookin",
            "lookat",
            "searchorder",
            "searchdirection",
            "matchcase",
            "matchbyte",
            "searchformat",
        ];
        let [what, after, place, part, order, side, case, ..] = arranged(given, NAMES)?;
        let what = match self.plain(needed(present(&what))?)? {
            // Дата ищется так, как показана в ячейке.
            Value::Date(own) => general_text(own),
            own => own.to_text(self.locale())?.to_string(),
        };
        // Незаданные условия Excel берёт из прошлого поиска.
        let known = self.sought.clone();
        let known = known.as_ref();
        let own = Search {
            what,
            in_formulas: match whole(&place)? {
                Some(place) => place == -4123,
                None => known.is_none_or(|own| own.in_formulas),
            },
            is_whole: match whole(&part)? {
                Some(part) => part == 1,
                None => known.is_some_and(|own| own.is_whole),
            },
            by_columns: match whole(&order)? {
                Some(order) => order == 2,
                None => known.is_some_and(|own| own.by_columns),
            },
            is_back: whole(&side)? == Some(2),
            is_exact: truth(&case, self.locale())?.unwrap_or(false),
        };
        self.sought = Some(own.clone());
        self.look_for(zone, &own, &after)
    }

    /// Ищет от ячейки `after` по кругу.
    fn look_for(&self, zone: &Zone, own: &Search, after: &Value) -> Result<Value, Fault> {
        let mut cells: Vec<Cell> = Vec::new();
        let sheet = self.book().book.sheet(zone.sheet).ok_or(Fault::OBJECT)?;
        // Пустые ячейки образцу не подходят, их можно не смотреть.
        for (cell, value) in sheet.values() {
            let is_inside = zone.ranges.iter().any(|own| own.contains(cell));
            let key = CellKey::new(zone.sheet, cell);
            if is_inside && !value.is_blank() && matches(&self.searched(key, own.in_formulas), own)
            {
                cells.push(cell);
            }
        }
        let place = |cell: &Cell| match own.by_columns {
            true => (cell.column, cell.row),
            false => (cell.row, cell.column),
        };
        cells.sort_unstable_by_key(place);
        let from = match after.foreign::<Thing>() {
            Some(Thing::Range(own)) => self.current(own)?.first().start,
            _ => zone.first().start,
        };
        let found = match own.is_back {
            true => {
                let before = cells.iter().rfind(|cell| place(cell) < place(&from));
                before.or(cells.last())
            }
            false => {
                let next = cells.iter().find(|cell| place(cell) > place(&from));
                next.or(cells.first())
            }
        };
        Ok(found.map_or(Value::NOTHING, |cell| {
            Thing::Range(self.zone(zone.sheet, Range::cell(*cell))).value()
        }))
    }

    fn replace(&mut self, zone: &Zone, given: &[Given]) -> Result<Value, Fault> {
        const NAMES: [&str; 8] = [
            "what",
            "replacement",
            "lookat",
            "searchorder",
            "matchcase",
            "matchbyte",
            "searchformat",
            "replaceformat",
        ];
        let [what, with, part, _, case, ..] = arranged(given, NAMES)?;
        let own = Search {
            what: self.text(needed(present(&what))?)?,
            in_formulas: true,
            is_whole: whole(&part)? == Some(1),
            is_exact: truth(&case, self.locale())?.unwrap_or(false),
            by_columns: false,
            is_back: false,
        };
        let with = self.text(needed(present(&with))?)?;
        let mut changed = Vec::new();
        for cell in self.inside(zone).ranges.iter().flat_map(|own| own.cells()) {
            let key = CellKey::new(zone.sheet, cell);
            let text = self.searched(key, true);
            if text.is_empty() || !matches(&text, &own) {
                continue;
            }
            let text = match own.is_whole || own.what.contains(['*', '?', '~']) {
                true => with.clone(),
                false => swapped(&text, &own.what, &with, own.is_exact),
            };
            changed.push((cell, text));
        }
        let is_done = !changed.is_empty();
        for (cell, text) in changed {
            let own = self.zone(zone.sheet, Range::cell(cell));
            self.write(&own, &Value::text(text), self.language)?;
        }
        Ok(Value::Boolean(is_done))
    }

    fn sort(&mut self, zone: &Zone, given: &[Given]) -> Result<(), Fault> {
        const NAMES: [&str; 15] = [
            "key1",
            "order1",
            "key2",
            "type",
            "order2",
            "key3",
            "order3",
            "header",
            "ordercustom",
            "matchcase",
            "orientation",
            "sortmethod",
            "dataoption1",
            "dataoption2",
            "dataoption3",
        ];
        let [
            key1,
            order1,
            key2,
            _,
            order2,
            key3,
            order3,
            header,
            _,
            _,
            side,
            ..,
        ] = arranged(given, NAMES)?;
        if whole(&side)? == Some(2) {
            return Err(self.unsupported(SORT_ROWS));
        }
        let mut keys = Vec::new();
        for (key, order) in [(key1, order1), (key2, order2), (key3, order3)] {
            let Some(key) = present(&key) else {
                continue;
            };
            let column = match key.foreign::<Thing>() {
                Some(Thing::Range(own)) => self.current(own)?.first().start.column,
                _ => {
                    let text = self.text(key)?;
                    self.named(&text, zone.sheet)?.first().start.column
                }
            };
            keys.push(SortKey {
                column,
                descending: whole(&order)? == Some(2),
            });
        }
        // Одна ячейка означает область вокруг неё. Диапазон макрос задал сам,
        // поэтому данные рядом его не останавливают.
        let place = chosen(zone, zone.first());
        let mut area = match self.book().sort_area(&place) {
            Ok(area) => area,
            Err(_) if !zone.is_single() => SortArea {
                range: self.inside(zone).first(),
                has_header: false,
            },
            Err(error) => {
                let error = ro_commands::CommandError::invalid(&error);
                return Err(crate::suite::refused(&error, self.language));
            }
        };
        match whole(&header)? {
            Some(1) => area.has_header = true,
            Some(0) => {}
            _ => area.has_header = false,
        }
        if keys.is_empty() {
            keys.push(SortKey {
                column: area.range.start.column,
                descending: false,
            });
        }
        self.arrange(zone.sheet, area, &keys)
    }

    fn arrange(&mut self, sheet: SheetId, area: SortArea, keys: &[SortKey]) -> Result<(), Fault> {
        let edit = self.book().sort(sheet, area, keys);
        self.commit(edit)
    }

    /// `AutoFilter`: без столбца включает и выключает отбор.
    fn filter(&mut self, zone: &Zone, given: &[Given]) -> Result<(), Fault> {
        const NAMES: [&str; 6] = [
            "field",
            "criteria1",
            "operator",
            "criteria2",
            "visibledropdown",
            "subfield",
        ];
        let [field, first, operator, second, ..] = arranged(given, NAMES)?;
        let known = self
            .book()
            .layout(zone.sheet)
            .and_then(|own| own.filter.clone());
        let Some(field) = whole(&field)? else {
            if let Some(own) = known {
                let edit = self.book().clear_filter(zone.sheet, own.range);
                return self.commit(edit);
            }
            let filter = RowFilter {
                range: self.filtered_area(zone),
                columns: BTreeMap::new(),
            };
            let edit = self.book().set_filter(zone.sheet, filter);
            return self.commit(edit);
        };
        let mut filter = match known {
            Some(own) if own.range.intersection(&zone.first()).is_some() => own,
            Some(own) => {
                let edit = self.book().clear_filter(zone.sheet, own.range);
                self.commit(edit)?;
                RowFilter {
                    range: self.filtered_area(zone),
                    columns: BTreeMap::new(),
                }
            }
            None => RowFilter {
                range: self.filtered_area(zone),
                columns: BTreeMap::new(),
            },
        };
        let gap = u32::try_from(field - 1).map_err(|_| Fault::ARGUMENT)?;
        let column = filter.range.start.column.saturating_add(gap);
        if column > filter.range.end.column {
            return Err(Fault::ARGUMENT);
        }
        match self.criterion(&first, whole(&operator)?, &second)? {
            Some(own) => {
                filter.columns.insert(column, own);
            }
            None => {
                filter.columns.remove(&column);
            }
        }
        let edit = self.book().set_filter(zone.sheet, filter);
        self.commit(edit)
    }

    fn filtered_area(&self, zone: &Zone) -> Range {
        let own = zone.first();
        let data = self.book().book.sheet(zone.sheet);
        match data {
            Some(data) if own.is_single() => data.region(own.start),
            _ => self.inside(zone).first(),
        }
    }

    /// Условие столбца. `None` — показывать всё.
    fn criterion(
        &self,
        first: &Value,
        operator: Option<i64>,
        second: &Value,
    ) -> Result<Option<ColumnFilter>, Fault> {
        let Some(first) = present(first) else {
            return Ok(None);
        };
        let failed = |error: ro_sheets::EditError| {
            let error = ro_commands::CommandError::invalid(&error);
            crate::suite::refused(&error, self.language)
        };
        let count = |is_percent, is_bottom| -> Result<Option<ColumnFilter>, Fault> {
            Ok(Some(ColumnFilter::Top(Top {
                count: u32::try_from(self.whole(first)?).map_err(|_| Fault::ARGUMENT)?,
                is_percent,
                is_bottom,
            })))
        };
        match operator {
            Some(3) => return count(false, false),
            Some(4) => return count(false, true),
            Some(5) => return count(true, false),
            Some(6) => return count(true, true),
            Some(7) => {
                let list = match self.plain(first)? {
                    Value::Array(own) => {
                        let items = own.items().iter().map(|own| self.text(own));
                        items.collect::<Result<Vec<String>, Fault>>()?
                    }
                    own => vec![self.text(&own)?],
                };
                // Перечень хранит значения так, как их сравнивает отбор.
                let list = list.into_iter().map(|own| self.operand(&own));
                return Ok(Some(ColumnFilter::values(list.collect())));
            }
            Some(11) => {
                return match self.whole(first)? {
                    33 => Ok(Some(ColumnFilter::Average { is_above: true })),
                    34 => Ok(Some(ColumnFilter::Average { is_above: false })),
                    _ => Err(self.unsupported(FILTER)),
                };
            }
            Some(8..=10) => return Err(self.unsupported(FILTER)),
            _ => {}
        }
        let Some(own) = self.test(&self.text(first)?) else {
            return Ok(None);
        };
        let Some(second) = present(second) else {
            return Ok(Some(own));
        };
        let Some(other) = self.test(&self.text(second)?) else {
            return Ok(Some(own));
        };
        let join = if operator == Some(2) {
            Join::Or
        } else {
            Join::And
        };
        let joined = own.joined(join, other);
        joined
            .map(Some)
            .ok_or_else(|| failed(ro_sheets::EditError::Rule(FILTER)))
    }

    /// `">=10"`, `"<>"`, `"=*а*"`. `None` — условие пропускает всё.
    fn test(&self, text: &str) -> Option<ColumnFilter> {
        const SIGNS: [(&str, Relation); 6] = [
            ("<>", Relation::NotEqual),
            (">=", Relation::GreaterEqual),
            ("<=", Relation::LessEqual),
            (">", Relation::Greater),
            ("<", Relation::Less),
            ("=", Relation::Equal),
        ];
        let known = SIGNS.iter().find_map(|(sign, relation)| {
            let rest = text.strip_prefix(sign)?;
            Some((*relation, rest))
        });
        let (relation, operand) = known.unwrap_or((Relation::Equal, text));
        match (relation, operand) {
            (Relation::Equal, "") => return Some(ColumnFilter::Blank),
            (Relation::NotEqual, "") => {
                return FilterKind::NotBlank.build("", "", self.language, 0.0).ok();
            }
            (Relation::Equal, "*") => return None,
            _ => {}
        }
        Some(ColumnFilter::Tests {
            first: Test {
                relation,
                operand: self.operand(operand),
            },
            second: None,
        })
    }

    /// Число или дата условия в записи, которую понимает отбор.
    fn operand(&self, text: &str) -> String {
        let now = self.book().book.environment.now;
        let languages = [Language::English, self.language];
        let mut own = languages.into_iter().map(|own| parse_entry(text, own, now));
        let number = own.find_map(|entry| match entry {
            Entry::Value {
                value: ro_calc::Value::Number(own),
                ..
            } => Some(own),
            _ => None,
        });
        number.map_or_else(|| text.to_owned(), general_text)
    }

    /// `AutoFill`: продолжает ряд на `Destination`.
    fn fill(&mut self, zone: &Zone, given: &[Given]) -> Result<(), Fault> {
        use ro_sheets::DateUnit;

        let [target, kind] = arranged(given, ["destination", "type"])?;
        let Some(Thing::Range(target)) = target.foreign() else {
            return Err(Fault::OPTIONAL);
        };
        let target = self.current(target)?;
        let kind = match whole(&kind)?.unwrap_or(0) {
            0 => SeriesKind::Auto,
            1 => SeriesKind::Copy,
            2 => SeriesKind::Linear(None),
            5 => SeriesKind::Dates(DateUnit::Day, 1),
            6 => SeriesKind::Dates(DateUnit::Weekday, 1),
            7 => SeriesKind::Dates(DateUnit::Month, 1),
            8 => SeriesKind::Dates(DateUnit::Year, 1),
            9 => SeriesKind::Linear(None),
            10 => SeriesKind::Growth(None),
            _ => return Err(self.unsupported(FILL)),
        };
        let edit = self
            .book()
            .extend(zone.sheet, zone.first(), target.first(), kind);
        self.commit(edit)
    }

    /// `FillDown` и другие: край диапазона копируется на остальное.
    fn spread(&mut self, zone: &Zone, member: &str) -> Result<(), Fault> {
        for range in &self.inside(zone).ranges {
            let lines: Vec<(Cell, Range)> = match member {
                "filldown" | "fillup" => (range.start.column..=range.end.column)
                    .map(|column| {
                        let row = match member == "filldown" {
                            true => range.start.row,
                            false => range.end.row,
                        };
                        let start = Cell::new(range.start.row, column);
                        let end = Cell::new(range.end.row, column);
                        (Cell::new(row, column), Range::new(start, end))
                    })
                    .collect(),
                _ => (range.start.row..=range.end.row)
                    .map(|row| {
                        let column = match member == "fillright" {
                            true => range.start.column,
                            false => range.end.column,
                        };
                        let start = Cell::new(row, range.start.column);
                        let end = Cell::new(row, range.end.column);
                        (Cell::new(row, column), Range::new(start, end))
                    })
                    .collect(),
            };
            for (from, target) in lines {
                let from = CellKey::new(zone.sheet, from);
                let edit = self.book().copy(from, zone.sheet, target);
                self.commit(edit)?;
            }
        }
        Ok(())
    }

    /// Удаляет повторы строк: оставшиеся поднимаются вверх, низ очищается.
    fn remove_duplicates(&mut self, zone: &Zone, given: &[Given]) -> Result<(), Fault> {
        let [columns, header] = arranged(given, ["columns", "header"])?;
        let zone = self.inside(zone);
        let range = zone.first();
        let columns: Vec<u32> = match present(&columns) {
            None => (range.start.column..=range.end.column).collect(),
            Some(own) => {
                let list = match self.plain(own)? {
                    Value::Array(own) => own.items().to_vec(),
                    own => vec![own],
                };
                let mut output = Vec::new();
                for own in list {
                    let gap = u32::try_from(own.whole()? - 1).map_err(|_| Fault::ARGUMENT)?;
                    let column = range.start.column.saturating_add(gap);
                    if column > range.end.column {
                        return Err(Fault::ARGUMENT);
                    }
                    output.push(column);
                }
                output
            }
        };
        let first = range.start.row + u32::from(whole(&header)? == Some(1));
        let mut seen = HashSet::new();
        let kept: Vec<u32> = (first..=range.end.row)
            .filter(|row| {
                let line = columns.iter().map(|column| {
                    let key = CellKey::new(zone.sheet, Cell::new(*row, *column));
                    // Регистр для Excel не различает значения.
                    format!("{:?}", self.book().book.value(key)).to_lowercase()
                });
                seen.insert(line.collect::<Vec<_>>())
            })
            .collect();
        for (gap, from) in kept.iter().enumerate() {
            let row = first + gap as u32;
            if row == *from {
                continue;
            }
            let line = |row| {
                Range::new(
                    Cell::new(row, range.start.column),
                    Cell::new(row, range.end.column),
                )
            };
            let clip = self.book().clip(&chosen(&zone, line(*from)));
            let clip = clip.ok_or(Fault::MEMORY)?;
            let edit = self.book().paste_clip(&clip, &chosen(&zone, line(row)));
            self.commit(edit)?;
        }
        let rest = first + kept.len() as u32;
        if rest <= range.end.row {
            let start = Cell::new(rest, range.start.column);
            let own = self.zone(zone.sheet, Range::new(start, range.end));
            self.clear_contents(&own)?;
        }
        Ok(())
    }

    fn special(&self, zone: &Zone, given: &[Given]) -> Result<Value, Fault> {
        let [kind, value] = arranged(given, ["type", "value"])?;
        let kind = whole(&kind)?.ok_or(Fault::OPTIONAL)?;
        let mask = whole(&value)?.unwrap_or(23);
        let sheet = self.book().book.sheet(zone.sheet).ok_or(Fault::OBJECT)?;
        if kind == 11 {
            let last = Range::cell(sheet.extent());
            return Ok(Thing::Range(self.zone(zone.sheet, last)).value());
        }
        let layout = self.book().layout(zone.sheet).ok_or(Fault::OBJECT)?;
        // Одна ячейка означает весь лист.
        let own = match zone.is_single() {
            true => self.zone(zone.sheet, Range::new(Cell::default(), sheet.extent())),
            false => self.inside(zone),
        };
        let is_kind = |value: &ro_calc::Value| {
            let bit = match value {
                ro_calc::Value::Number(_) => 1,
                ro_calc::Value::Text(_) => 2,
                ro_calc::Value::Bool(_) => 4,
                ro_calc::Value::Error(_) => 16,
                _ => return false,
            };
            mask & bit != 0
        };
        let is_wanted = |cell: Cell| {
            let view = self.book().book.view(CellKey::new(zone.sheet, cell));
            Some(match kind {
                4 => view.value.is_blank() && view.formula.is_none(),
                2 => view.formula.is_none() && is_kind(&view.value),
                -4123 => view.formula.is_some() && is_kind(&view.value),
                12 => {
                    !self.is_row_hidden(zone, cell.row)
                        && !layout.hidden_columns.contains(&cell.column)
                }
                -4144 => layout.comments.iter().any(|own| own.cell == cell),
                _ => return None,
            })
        };
        let mut ranges: Vec<Range> = Vec::new();
        for own in &own.ranges {
            for row in own.start.row..=own.end.row {
                let mut line: Option<Range> = None;
                for column in own.start.column..=own.end.column {
                    let cell = Cell::new(row, column);
                    if is_wanted(cell).ok_or_else(|| self.unsupported(SPECIAL))? {
                        match &mut line {
                            Some(line) if line.end.column + 1 == column => line.end = cell,
                            _ => {
                                ranges.extend(line.take());
                                line = Some(Range::cell(cell));
                            }
                        }
                    }
                }
                let Some(line) = line else { continue };
                // Одинаковые соседние строки соединяются в одну область.
                match ranges.last_mut() {
                    Some(last)
                        if last.start.column == line.start.column
                            && last.end.column == line.end.column
                            && moved(last.end, 1, 0) == Some(line.end) =>
                    {
                        last.end = line.end;
                    }
                    _ => ranges.push(line),
                }
            }
        }
        if ranges.is_empty() {
            return Err(self.unsupported(NOTHING_FOUND));
        }
        Ok(Thing::Range(zone.with(ranges, Unit::Cells)).value())
    }

    /// `Worksheet.AutoFilter`.
    pub(super) fn of_filter(
        &mut self,
        sheet: SheetId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        crate::given::nothing(given)?;
        let own = self.book().layout(sheet).and_then(|own| own.filter.clone());
        let own = own.ok_or(Fault::OBJECT)?;
        match member {
            "range" => Ok(Thing::Range(self.zone(sheet, own.range)).value()),
            "filtermode" => Ok(Value::Boolean(!own.columns.is_empty())),
            "showalldata" => {
                self.show_all(sheet)?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Показывает все строки, отбор остаётся включённым.
    pub(super) fn show_all(&mut self, sheet: SheetId) -> Result<(), Fault> {
        let own = self.book().layout(sheet).and_then(|own| own.filter.clone());
        let Some(own) = own else {
            return Ok(());
        };
        let filter = RowFilter {
            range: own.range,
            columns: BTreeMap::new(),
        };
        let edit = self.book().set_filter(sheet, filter);
        self.commit(edit)
    }
}

/// Замена всех вхождений. Без учёта регистра сравниваются отдельные знаки:
/// смещения строк в разном регистре могут не совпасть.
fn swapped(text: &str, what: &str, with: &str, is_exact: bool) -> String {
    if what.is_empty() {
        return text.to_owned();
    }
    if is_exact {
        return text.replace(what, with);
    }
    let same = |one: char, two: char| one == two || one.to_lowercase().eq(two.to_lowercase());
    let what: Vec<char> = what.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut output, mut at) = (String::new(), 0);
    while at < text.len() {
        let part = text.get(at..at + what.len());
        let is_found = part.is_some_and(|own| own.iter().zip(&what).all(|(a, b)| same(*a, *b)));
        if is_found {
            output.push_str(with);
            at += what.len();
        } else {
            output.push(text[at]);
            at += 1;
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_found(text: &str, what: &str, is_whole: bool) -> bool {
        let own = Search {
            what: what.to_owned(),
            in_formulas: false,
            is_whole,
            is_exact: false,
            by_columns: false,
            is_back: false,
        };
        matches(text, &own)
    }

    #[test]
    fn patterns_work_like_in_the_search_window() {
        assert!(is_found("Итоги года", "ИТОГ", false));
        assert!(!is_found("Итоги года", "итог", true));
        assert!(is_found("Итоги года", "и*а", true));
        assert!(is_found("a*b", "a~*b", true));
        assert!(!is_found("axb", "a~*b", true));
        assert!(is_found("abc", "a?c", true));
    }

    #[test]
    fn replacement_ignores_case_when_asked() {
        assert_eq!(swapped("Год и год", "ГОД", "месяц", false), "месяц и месяц");
        assert_eq!(swapped("Год и год", "год", "месяц", true), "Год и месяц");
    }
}
