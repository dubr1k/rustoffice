//! Копия данных сводных таблиц: описание полей и записи.

use ro_calc::Value;
use ro_calc::datetime::{OFFSET_1904, from_serial, split_time};
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_i18n::Language;
use ro_opc::{Package, ns};
use ro_sheets::{
    DatePart, GroupBy, NumberFormat, PivotField, PivotRecords, PivotSource, SharedItems, Workbook,
};

use super::cell::file_value;
use super::parts::{HEAD, free_part};
use crate::XlsxError;
use crate::text::escape_marks;

const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DEFINITION: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml";
const RECORDS: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheRecords+xml";

/// Длиннее этого текст Excel отмечает особо.
const LONG: usize = 255;

/// Данные группы сводных, которые обновляются вместе.
pub(super) struct Cache<'a> {
    pub records: &'a PivotRecords,
    /// Общие значения полей, стоящих на осях хотя бы одной сводной.
    pub shared: Vec<Option<SharedItems>>,
    pub source: &'a PivotSource,
    /// Поля сводной: за столбцами источника идут группы дат.
    pub fields: &'a [PivotField],
    pub language: Language,
    pub date_1904: bool,
}

impl Cache<'_> {
    /// Создаёт части новой копии данных и возвращает имя описания.
    pub fn create(&self, package: &mut Package, workbook: &Workbook) -> Result<String, XlsxError> {
        let part = free_part(package, "xl/pivotCache/pivotCacheDefinition", "xml");
        let source = source(self.source, workbook, "");
        let body = format!(
            "{HEAD}<pivotCacheDefinition xmlns=\"{}\" xmlns:r=\"{RELATIONS}\" refreshOnLoad=\"1\" refreshedBy=\"RustOffice\" createdVersion=\"6\" refreshedVersion=\"6\" minRefreshableVersion=\"3\" recordCount=\"{}\"><cacheSource type=\"worksheet\">{source}</cacheSource>{}</pivotCacheDefinition>",
            ns::SHEET,
            self.records.len(),
            self.fields("", &[]),
        );
        package.add_part(&part, DEFINITION, body.into_bytes())?;
        self.add_records(package, &part)?;
        Ok(part)
    }

    /// Обновляет известную копию данных. Незнакомые свойства остаются.
    pub fn update(
        &self,
        package: &mut Package,
        part: &str,
        workbook: &Workbook,
    ) -> Result<(), XlsxError> {
        let tree = package.xml(part)?;
        let root = tree.root();
        let mut patch = Patch::new();
        let count = self.records.len().to_string();
        patch.set_attribute(&tree, root, "recordCount", Some(&count));
        // Без источника Excel обновить данные не сможет, ему хватит копии.
        if *self.source != PivotSource::Outside {
            patch.set_attribute(&tree, root, "refreshOnLoad", Some("1"));
            if let Some(node) = tree.child(root, ns::SHEET, "cacheSource") {
                let p = tree.prefix(root);
                let xml = source(self.source, workbook, p);
                let xml = format!("<{p}cacheSource type=\"worksheet\">{xml}</{p}cacheSource>");
                patch.replace(tree.span(node), xml);
            }
        }
        if let Some(list) = tree.child(root, ns::SHEET, "cacheFields") {
            let known: Vec<(String, String)> = tree
                .children_named(list, ns::SHEET, "cacheField")
                .filter_map(|node| known_format(&tree, node))
                .collect();
            patch.replace(tree.span(list), self.fields(tree.prefix(root), &known));
        }
        let records = package.related(part, "pivotCacheRecords")?;
        let is_stored = tree.attribute(root, "saveData").as_deref() != Some("0");
        package.patch(part, patch)?;
        match records.filter(|name| package.contains(name)) {
            Some(records) => package.replace(&records, self.rows().into_bytes())?,
            None if is_stored => self.add_records(package, part)?,
            None => {}
        }
        Ok(())
    }

    fn add_records(&self, package: &mut Package, part: &str) -> Result<(), XlsxError> {
        let name = free_part(package, "xl/pivotCache/pivotCacheRecords", "xml");
        package.add_part(&name, RECORDS, self.rows().into_bytes())?;
        let id =
            package.add_relationship(part, &format!("{RELATIONS}/pivotCacheRecords"), &name)?;
        let tree = package.xml(part)?;
        let root = tree.root();
        let at = tree.span(root).start + 1 + tree.qualified_name(root).len();
        let mut patch = Patch::new();
        match tree.prefix_for(root, ns::REL) {
            Some(p) => patch.insert(at, format!(" {p}id=\"{id}\"")),
            None => patch.insert(at, format!(" xmlns:r=\"{RELATIONS}\" r:id=\"{id}\"")),
        }
        package.patch(part, patch)?;
        Ok(())
    }

    fn fields(&self, p: &str, known: &[(String, String)]) -> String {
        let mut output = format!("<{p}cacheFields count=\"{}\">", self.fields.len());
        for (index, name) in self.records.names.iter().enumerate() {
            let is_date = self.records.dates[index];
            let own = known.iter().find(|(known, _)| known == name);
            let format = match own {
                Some((_, id)) => id.as_str(),
                None if is_date => "14",
                None => "0",
            };
            output.push_str(&format!(
                "<{p}cacheField name=\"{}\" numFmtId=\"{format}\">{}{}</{p}cacheField>",
                escape_attribute(&escape_marks(name)),
                self.shared_items(p, index),
                self.group(p, index),
            ));
        }
        for (index, field) in self
            .fields
            .iter()
            .enumerate()
            .skip(self.records.names.len())
        {
            if let Some(formula) = &field.formula {
                output.push_str(&format!(
                    "<{p}cacheField name=\"{}\" numFmtId=\"0\" formula=\"{}\" databaseField=\"0\"/>",
                    escape_attribute(&escape_marks(&field.name)),
                    escape_attribute(&escape_marks(formula)),
                ));
                continue;
            }
            output.push_str(&format!(
                "<{p}cacheField name=\"{}\" numFmtId=\"0\" databaseField=\"0\">{}</{p}cacheField>",
                escape_attribute(&escape_marks(&field.name)),
                self.group(p, index),
            ));
        }
        output + &format!("</{p}cacheFields>")
    }

    /// Группы поля: ссылка на последнее поле с группами этого столбца и
    /// перечень самих групп.
    fn group(&self, p: &str, index: usize) -> String {
        let name = self.fields[index].name.to_lowercase();
        let is_over = |own: &PivotField| {
            let group = own.group.as_ref();
            group.is_some_and(|group| group.base.to_lowercase() == name)
        };
        let parent = self.fields.iter().rposition(is_over);
        let parent = parent.filter(|at| *at != index);
        let parent = parent.map_or_else(String::new, |at| format!(" par=\"{at}\""));
        let Some(group) = &self.fields[index].group else {
            return match parent.is_empty() {
                true => String::new(),
                false => format!("<{p}fieldGroup{parent}/>"),
            };
        };
        let wanted = group.base.to_lowercase();
        let mut names = self.records.names.iter();
        let Some(base) = names.position(|own| own.to_lowercase() == wanted) else {
            return String::new();
        };
        let column = &self.records.columns[base];
        let domain = group.domain(column, self.date_1904);
        let described = match &group.by {
            GroupBy::Date { part, bounds } => self.dates(p, column, *part, *bounds),
            GroupBy::Numbers(steps) => {
                let keeps = [
                    ("autoStart", steps.keeps_start),
                    ("autoEnd", steps.keeps_end),
                ];
                let keeps = keeps.into_iter().filter(|(_, keeps)| *keeps);
                let keeps: String = keeps.map(|(name, _)| format!(" {name}=\"0\"")).collect();
                if steps.is_date {
                    let edge = |serial| date(serial, self.date_1904).unwrap_or_default();
                    several_days(
                        p,
                        &keeps,
                        (&edge(steps.start), &edge(steps.stop())),
                        steps.step,
                    )
                } else {
                    format!(
                        "<{p}rangePr{keeps} startNum=\"{}\" endNum=\"{}\" groupInterval=\"{}\"/>",
                        steps.start, steps.end, steps.step
                    )
                }
            }
            GroupBy::Items { .. } => {
                let known = SharedItems::new(&domain);
                let shared = self.shared[base].as_ref();
                let shared = shared.map_or(&[][..], |own| own.values.as_slice());
                let places = group.values(shared, self.date_1904).into_iter();
                let places: String = places
                    .map(|own| {
                        let place = known.place(&own).unwrap_or_default();
                        format!("<{p}x v=\"{place}\"/>")
                    })
                    .collect();
                let count = shared.len();
                format!("<{p}discretePr count=\"{count}\">{places}</{p}discretePr>")
            }
        };
        let (low, high) = span(column);
        let has_blank = column.iter().any(|own| !matches!(own, Value::Number(_)));
        let items: String = domain
            .iter()
            .map(|own| {
                let label = group.label(own, self.language, self.date_1904);
                let text = match (label, own, &group.by) {
                    (_, _, GroupBy::Items { .. }) => return self.item(p, own, false),
                    (Some(text), ..) => text,
                    (None, Value::Blank, _) if has_blank => "(blank)".to_owned(),
                    (None, Value::Blank, GroupBy::Numbers(steps)) if !steps.is_date => {
                        format!("<{}", steps.start)
                    }
                    (None, Value::Blank, _) => format!("<{}", self.day(low)),
                    _ => format!(">{}", self.day(high)),
                };
                format!("<{p}s v=\"{}\"/>", escape_attribute(&text))
            })
            .collect();
        format!(
            "<{p}fieldGroup{parent} base=\"{base}\">{described}<{p}groupItems count=\"{}\">{items}</{p}groupItems></{p}fieldGroup>",
            domain.len(),
        )
    }

    fn day(&self, serial: f64) -> String {
        let code = self.language.pick("dd.mm.yyyy", "m/d/yyyy");
        let format = NumberFormat::new(code);
        let value = Value::Number(serial);
        format.render(&value, self.language, self.date_1904).text
    }

    fn dates(
        &self,
        p: &str,
        column: &[Value],
        part: DatePart,
        bounds: Option<(f64, f64)>,
    ) -> String {
        let keeps = match bounds {
            Some(_) => " autoStart=\"0\" autoEnd=\"0\"",
            None => "",
        };
        let (low, high) = bounds.unwrap_or_else(|| span(column));
        let edge = |serial| date(serial, self.date_1904).unwrap_or_default();
        format!(
            "<{p}rangePr{keeps} groupBy=\"{}\" startDate=\"{}\" endDate=\"{}\"/>",
            part.name(),
            edge(low),
            edge(high),
        )
    }

    fn shared_items(&self, p: &str, index: usize) -> String {
        let is_date = self.records.dates[index];
        let mut attributes = Kinds::new(&self.records.columns[index])
            .attributes(is_date, |day| date(day, self.date_1904).unwrap_or_default());
        let Some(shared) = &self.shared[index] else {
            return format!("<{p}sharedItems{attributes}/>");
        };
        attributes.push_str(&format!(" count=\"{}\"", shared.values.len()));
        let items = shared.values.iter();
        let items: String = items.map(|value| self.item(p, value, is_date)).collect();
        format!("<{p}sharedItems{attributes}>{items}</{p}sharedItems>")
    }

    fn item(&self, p: &str, value: &Value, is_date: bool) -> String {
        match file_value(value) {
            Value::Number(number) => match date(number, self.date_1904).filter(|_| is_date) {
                Some(date) => format!("<{p}d v=\"{date}\"/>"),
                None => format!("<{p}n v=\"{number}\"/>"),
            },
            Value::Text(text) => {
                format!("<{p}s v=\"{}\"/>", escape_attribute(&escape_marks(&text)))
            }
            Value::Bool(flag) => format!("<{p}b v=\"{}\"/>", u8::from(flag)),
            Value::Error(kind) => format!("<{p}e v=\"{}\"/>", kind.code()),
            _ => format!("<{p}m/>"),
        }
    }

    fn rows(&self) -> String {
        let count = self.records.len();
        let mut output = format!(
            "{HEAD}<pivotCacheRecords xmlns=\"{}\" xmlns:r=\"{RELATIONS}\" count=\"{count}\">",
            ns::SHEET
        );
        for row in 0..count {
            output.push_str("<r>");
            for (index, column) in self.records.columns.iter().enumerate() {
                let value = &column[row];
                let place = self.shared[index].as_ref();
                match place.and_then(|shared| shared.place(value)) {
                    Some(place) => output.push_str(&format!("<x v=\"{place}\"/>")),
                    None => output.push_str(&self.item("", value, self.records.dates[index])),
                }
            }
            output.push_str("</r>");
        }
        output.push_str("</pivotCacheRecords>");
        output
    }
}

/// Описание групп по несколько дней.
fn several_days(p: &str, keeps: &str, (start, end): (&str, &str), step: f64) -> String {
    format!(
        "<{p}rangePr{keeps} groupBy=\"days\" startDate=\"{start}\" endDate=\"{end}\" groupInterval=\"{step}\"/>"
    )
}

/// Первый день столбца и день после последнего.
fn span(column: &[Value]) -> (f64, f64) {
    let numbers = column.iter().filter_map(|own| match own {
        Value::Number(number) => Some(*number),
        _ => None,
    });
    let (low, high) = numbers.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), own| {
        (low.min(own), high.max(own))
    });
    (low.floor(), high.floor() + 1.0)
}

/// Имя поля и номер его числового формата.
fn known_format(tree: &XmlTree, node: NodeId) -> Option<(String, String)> {
    let name = tree.attribute(node, "name")?;
    let format = tree.attribute(node, "numFmtId")?;
    Some((
        crate::text::decode(&name).into_owned(),
        escape_attribute(&format),
    ))
}

fn source(source: &PivotSource, workbook: &Workbook, p: &str) -> String {
    match source {
        PivotSource::Cells { sheet, range } => {
            let sheet = workbook.book.sheet(*sheet);
            let name = escape_attribute(sheet.map_or("", |sheet| &sheet.name));
            format!("<{p}worksheetSource ref=\"{range}\" sheet=\"{name}\"/>")
        }
        PivotSource::Table(name) => {
            format!("<{p}worksheetSource name=\"{}\"/>", escape_attribute(name))
        }
        PivotSource::Model | PivotSource::Outside => format!("<{p}worksheetSource/>"),
    }
}

/// Дата и время по ISO 8601 с точностью до тысячных секунды.
pub(super) fn date(serial: f64, date_1904: bool) -> Option<String> {
    let serial = match date_1904 {
        true => serial + OFFSET_1904,
        false => serial,
    };
    let serial = round_time(serial);
    let day = from_serial(serial)?;
    let (hours, minutes, seconds, rest) = split_time(serial);
    let (seconds, thousandths) = match (rest * 1000.0).round() as u32 {
        1000.. => (seconds + 1, 0),
        rest => (seconds, rest),
    };
    let tail = match thousandths {
        0 => String::new(),
        rest => format!(".{rest:03}"),
    };
    Some(format!(
        "{:04}-{:02}-{:02}T{hours:02}:{minutes:02}:{seconds:02}{tail}",
        day.year, day.month, day.day
    ))
}

/// Округляет время до тысячных секунды: точнее в файле его нет.
pub(super) fn round_time(serial: f64) -> f64 {
    const PARTS: f64 = 86_400_000.0;
    (serial * PARTS).round() / PARTS
}

/// Какие типы встречаются в столбце. Excel проверяет эти признаки.
#[derive(Default)]
struct Kinds {
    has_text: bool,
    has_blank: bool,
    has_long: bool,
    has_fraction: bool,
    range: Option<(f64, f64)>,
}

impl Kinds {
    fn new(column: &[Value]) -> Self {
        let mut output = Self::default();
        for value in column {
            match value {
                Value::Number(number) => {
                    output.has_fraction |= number.fract() != 0.0;
                    let (low, high) = output.range.unwrap_or((*number, *number));
                    output.range = Some((low.min(*number), high.max(*number)));
                }
                Value::Text(text) if text.is_empty() => output.has_blank = true,
                Value::Text(text) => {
                    output.has_text = true;
                    output.has_long |= text.chars().count() > LONG;
                }
                Value::Bool(_) | Value::Error(_) => output.has_text = true,
                _ => output.has_blank = true,
            }
        }
        output
    }

    fn attributes(&self, is_date: bool, date: impl Fn(f64) -> String) -> String {
        let mut output = String::new();
        let mut set = |name: &str, value: &str| output.push_str(&format!(" {name}=\"{value}\""));
        let Some((low, high)) = self.range else {
            if self.has_blank {
                set("containsBlank", "1");
                if !self.has_text {
                    set("containsNonDate", "0");
                    set("containsString", "0");
                }
            }
            if self.has_long {
                set("longText", "1");
            }
            return output;
        };
        if !self.has_text {
            if !self.has_blank {
                set("containsSemiMixedTypes", "0");
            }
            if is_date {
                set("containsNonDate", "0");
            }
            set("containsString", "0");
        }
        if is_date {
            set("containsDate", "1");
        }
        if self.has_blank {
            set("containsBlank", "1");
        }
        if self.has_text {
            set("containsMixedTypes", "1");
        }
        if is_date {
            set("minDate", &date(low));
            // Правая граница в область не входит.
            set("maxDate", &date(high.floor() + 1.0));
        } else {
            set("containsNumber", "1");
            if !self.has_fraction {
                set("containsInteger", "1");
            }
            set("minValue", &low.to_string());
            set("maxValue", &high.to_string());
        }
        if self.has_long {
            set("longText", "1");
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_written_in_the_book_calendar() {
        assert_eq!(date(45_658.0, false).unwrap(), "2025-01-01T00:00:00");
        assert_eq!(date(45_658.5, false).unwrap(), "2025-01-01T12:00:00");
        assert_eq!(date(44_196.0, true).unwrap(), "2025-01-01T00:00:00");
    }

    #[test]
    fn mixed_column_is_described() {
        let column = [Value::Number(2.0), Value::text("нет"), Value::Blank];
        let text = Kinds::new(&column).attributes(false, |_| String::new());
        assert!(text.contains("containsMixedTypes=\"1\""));
        assert!(text.contains("containsBlank=\"1\""));
        assert!(text.contains("maxValue=\"2\""));
        assert!(!text.contains("containsString"));
    }
}
