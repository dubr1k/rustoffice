//! Значения полей, которые стоят в строке.

use std::collections::HashMap;

use ro_i18n::Language;
use ro_properties::Property;

use super::date::Moment;
use super::{Code, PageNumbers};
use crate::numbering::number;
use crate::{
    Bookmark, Document, Fragment, InlineObject, NumberStyle, Operation, Paragraph, Position,
};

/// Поля, значение которых считает приложение.
pub(super) const KNOWN: [&str; 20] = [
    "PAGE",
    "NUMPAGES",
    "PAGEREF",
    "REF",
    "SEQ",
    "STYLEREF",
    "TITLE",
    "SUBJECT",
    "AUTHOR",
    "KEYWORDS",
    "COMMENTS",
    "LASTSAVEDBY",
    "DOCPROPERTY",
    "FILENAME",
    "DATE",
    "TIME",
    "CREATEDATE",
    "SAVEDATE",
    "NUMWORDS",
    "NUMCHARS",
];

/// Поле ссылается на то, чего в документе нет.
const LOST: (&str, &str) = (
    "Ошибка! Источник ссылки не найден.",
    "Error! Reference source not found.",
);

/// Счётчики и закладки одного прохода по документу.
struct Pass<'a> {
    document: &'a Document,
    pages: Option<&'a PageNumbers>,
    bookmarks: HashMap<String, Bookmark>,
    counters: HashMap<String, u32>,
    /// Последние заголовки каждого уровня.
    headings: [Option<usize>; 9],
    /// Счётчики, которые начинаются заново после заголовка, и число
    /// заголовков при последнем номере.
    restarts: HashMap<String, usize>,
    /// Сколько заголовков такого уровня или выше уже было.
    seen: [usize; 9],
}

/// Правки полей, значение которых изменилось.
pub(super) fn updates(document: &Document, pages: Option<&PageNumbers>) -> Vec<Operation> {
    let bookmarks = document.bookmarks().into_iter();
    let mut pass = Pass {
        document,
        pages,
        bookmarks: bookmarks
            .map(|own| (own.name.to_lowercase(), own))
            .collect(),
        counters: HashMap::new(),
        headings: [None; 9],
        restarts: HashMap::new(),
        seen: [0; 9],
    };
    let mut output = Vec::new();
    for (index, paragraph) in document.paragraphs().iter().enumerate() {
        if let Some(level) = document.heading_level(paragraph) {
            let level = usize::from(level.clamp(1, 9)) - 1;
            pass.headings[level] = Some(index);
            pass.headings[level + 1..].fill(None);
            pass.seen[level..].iter_mut().for_each(|count| *count += 1);
        }
        let content = &paragraph.content;
        let mut places = content.text().match_indices(crate::OBJECT);
        for (object, format) in content.styled_objects() {
            let Some((at, sign)) = places.next() else {
                break;
            };
            let code = object.code();
            let Some(code) = code.filter(|_| !crate::review::is_deleted(format)) else {
                continue;
            };
            let value = pass.value(paragraph, index, &Code::parse(code));
            let Some(label) = value.filter(|value| *value != object.label) else {
                continue;
            };
            let mut with = Fragment::default();
            let object = InlineObject {
                label,
                ..object.clone()
            };
            with.push_object(object, format.clone());
            output.push(Operation::Replace {
                paragraph: paragraph.id,
                range: at..at + sign.len(),
                with,
            });
        }
    }
    output
}

/// Есть ли поля, которым нужна вёрстка: она дороже остального.
pub(super) fn needs_pages(document: &Document) -> bool {
    let objects = document.paragraphs().iter();
    let mut codes = objects
        .flat_map(|paragraph| paragraph.content.objects())
        .filter_map(|object| Some(Code::parse(object.code()?)));
    let is_paged = codes.any(|code| ["PAGE", "NUMPAGES", "PAGEREF"].contains(&code.name.as_str()));
    let mut blocks = super::block::blocks(document).into_iter();
    is_paged || blocks.any(|block| block.code.name == "INDEX")
}

/// Значение поля в этом месте, если его надо поменять.
pub(super) fn at(document: &Document, place: Position) -> Option<String> {
    let content = &document.paragraph(place.paragraph).ok()?.content;
    let object = content.slice(place.offset..place.offset + crate::OBJECT.len_utf8());
    let object = object.ok()?;
    let name = Code::parse(object.objects().first()?.code()?).name;
    // В колонтитуле номер свой у каждого листа.
    let is_body = document.open_band().is_none();
    let is_paged = is_body && ["PAGE", "NUMPAGES", "PAGEREF"].contains(&name.as_str());
    let pages = is_paged.then(|| document.count_pages()).flatten();
    let updates = updates(document, pages.as_ref());
    updates.into_iter().find_map(|operation| match operation {
        Operation::Replace {
            paragraph,
            range,
            with,
        } if paragraph == place.paragraph && range.start == place.offset => {
            with.objects().first().map(|object| object.label.clone())
        }
        _ => None,
    })
}

impl Pass<'_> {
    /// Новое значение. `None` — поле остаётся как есть: его значение знает
    /// только Word или оно не меняется.
    fn value(&mut self, paragraph: &Paragraph, index: usize, code: &Code) -> Option<String> {
        let document = self.document;
        let properties = &document.properties;
        let around = &document.surroundings;
        let property = |property: Property| properties.get(property).to_owned();
        let value = match code.name.as_str() {
            "PAGE" => self.count(code, *self.pages?.pages.get(&paragraph.id)?),
            "NUMPAGES" => self.count(code, self.pages?.total),
            "PAGEREF" => match self.bookmark(code) {
                Some(own) => self.count(code, *self.pages?.pages.get(&own.from.paragraph)?),
                None => self.lost(),
            },
            "REF" => self.reference(code),
            "SEQ" => self.sequence(code)?,
            "STYLEREF" => self.heading(code, index)?,
            "TITLE" => property(Property::Title),
            "SUBJECT" => property(Property::Subject),
            "AUTHOR" => property(Property::Author),
            "KEYWORDS" => property(Property::Keywords),
            "COMMENTS" => property(Property::Description),
            "LASTSAVEDBY" => property(Property::LastAuthor),
            "DOCPROPERTY" => self.property(code)?,
            "FILENAME" if !around.file.is_empty() && !code.has("p") => around.file.clone(),
            "DATE" => self.date(code, &around.now, "dd.MM.yyyy")?,
            "TIME" => self.date(code, &around.now, "HH:mm")?,
            "CREATEDATE" => self.date(code, &properties.created, "dd.MM.yyyy HH:mm")?,
            "SAVEDATE" => self.date(code, &properties.modified, "dd.MM.yyyy HH:mm")?,
            "CITATION" => super::bibliography::citation(document, code)?,
            "NUMWORDS" => self.words(|text| text.split_whitespace().count()),
            "NUMCHARS" => self.words(|text| {
                let symbols = text.chars();
                symbols.filter(|symbol| !symbol.is_whitespace()).count()
            }),
            _ => return None,
        };
        Some(recased(code, value))
    }

    fn words(&self, count: impl Fn(&str) -> usize) -> String {
        let texts = self.document.paragraphs().iter();
        texts
            .map(|paragraph| count(&paragraph.current_text()))
            .sum::<usize>()
            .to_string()
    }

    fn language(&self) -> Language {
        self.document.surroundings.language
    }

    fn lost(&self) -> String {
        self.language().pick(LOST.0, LOST.1).to_owned()
    }

    fn bookmark(&self, code: &Code) -> Option<&Bookmark> {
        self.bookmarks.get(&code.first()?.to_lowercase())
    }

    fn reference(&self, code: &Code) -> String {
        let Some(own) = self.bookmark(code) else {
            return self.lost();
        };
        if !["n", "r", "w"].iter().any(|key| code.has(key)) {
            return self.document.text_between(own.from, own.to);
        }
        let paragraph = self.document.paragraph(own.from.paragraph).ok();
        let list = paragraph.and_then(|paragraph| paragraph.list.as_ref());
        // Word показывает номер без последней точки, а без номера — ноль.
        list.map_or_else(
            || "0".to_owned(),
            |mark| mark.label.trim_end_matches('.').to_owned(),
        )
    }

    /// Номер рисунка или таблицы.
    fn sequence(&mut self, code: &Code) -> Option<String> {
        let name = code.words.first()?.to_lowercase();
        let restart = code
            .value("s")
            .and_then(|level| level.parse::<usize>().ok());
        if let Some(level) = restart.filter(|level| (1..=9).contains(level)) {
            let seen = self.seen[level - 1];
            if self.restarts.insert(name.clone(), seen) != Some(seen) {
                self.counters.remove(&name);
            }
        }
        let counter = self.counters.entry(name).or_insert(0);
        match code.value("r").and_then(|start| start.parse().ok()) {
            Some(start) => *counter = start,
            None if code.has("c") => {}
            None => *counter = counter.saturating_add(1),
        }
        let value = *counter;
        match code.has("h") && code.values("*").next().is_none() {
            true => Some(String::new()),
            false => Some(self.count(code, value)),
        }
    }

    /// Номер или текст ближайшего заголовка, например номер главы в подписи.
    fn heading(&self, code: &Code, index: usize) -> Option<String> {
        let level: usize = code.words.first()?.parse().ok()?;
        let at = (*self.headings.get(level.checked_sub(1)?)?)?;
        let own = self.document.paragraphs().get(at.min(index))?;
        let is_number = ["s", "n", "r", "w"].iter().any(|key| code.has(key));
        Some(match &own.list {
            Some(mark) if is_number => mark.label.trim_end_matches('.').to_owned(),
            None if is_number => "0".to_owned(),
            _ => own.content.line(),
        })
    }

    fn property(&self, code: &Code) -> Option<String> {
        let name = code.words.first()?.to_lowercase();
        let mut all = self.document.properties.custom.iter();
        all.find(|(known, _)| known.to_lowercase() == name)
            .map(|(_, value)| value.clone())
    }

    fn date(&self, code: &Code, stamp: &str, usual: &str) -> Option<String> {
        let pattern = code.value("@").unwrap_or(usual);
        Some(Moment::parse(stamp)?.format(pattern, self.language()))
    }

    /// Число в виде, который просит код поля.
    fn count(&self, code: &Code, value: u32) -> String {
        let style = code.values("*").find_map(|name| {
            Some(match name {
                "roman" => NumberStyle::LowerRoman,
                "ROMAN" | "Roman" => NumberStyle::UpperRoman,
                "alphabetic" => NumberStyle::LowerLetter,
                "ALPHABETIC" | "Alphabetic" => NumberStyle::UpperLetter,
                _ => return None,
            })
        });
        number(value, style.unwrap_or_default())
    }
}

/// Регистр по ключам `\* Upper`, `\* Lower`, `\* FirstCap` и `\* Caps`.
pub(super) fn recased(code: &Code, value: String) -> String {
    let capital = |word: &str| {
        let mut symbols = word.chars();
        let first = symbols.next().map(char::to_uppercase);
        first
            .into_iter()
            .flatten()
            .chain(symbols)
            .collect::<String>()
    };
    let mut output = value;
    for name in code.values("*") {
        output = match name.to_lowercase().as_str() {
            "upper" => output.to_uppercase(),
            "lower" => output.to_lowercase(),
            "firstcap" => capital(&output),
            "caps" => {
                let words: Vec<String> = output.split(' ').map(capital).collect();
                words.join(" ")
            }
            _ => output,
        };
    }
    output
}
