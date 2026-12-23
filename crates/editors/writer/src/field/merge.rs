//! Поля рассылки `MERGEFIELD`: столбцы таблицы, из строк которой собираются
//! готовые документы.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::Code;
use super::value::recased;
use crate::{Document, EditError, Fragment, InlineObject, Paragraph, Place, Selection};
use crate::{OBJECT, WriterTransaction};

/// Строка таблицы: столбец в нижнем регистре и его значение.
pub type MergeRecord = BTreeMap<String, String>;

/// Имя столбца поля рассылки.
fn column(object: &InlineObject) -> Option<(Code, String)> {
    let code = Code::parse(object.code()?);
    let name = code.words.first()?.trim().to_owned();
    (code.name == "MERGEFIELD" && !name.is_empty()).then_some((code, name))
}

impl Document {
    /// Ставит поле рассылки вместо выделения.
    pub fn insert_merge_field(
        &self,
        selection: &Selection,
        name: &str,
    ) -> Result<WriterTransaction, EditError> {
        let name = name.trim();
        let is_known = !name.is_empty() && !name.contains(char::is_control);
        if !is_known || name.chars().count() > 255 {
            return Err(EditError::UnknownField);
        }
        let code = format!("MERGEFIELD {}", Code::quoted(name));
        self.put_field(selection, InlineObject::field(code, format!("«{name}»")))
    }

    /// Столбцы, которые нужны документу, в порядке первого появления.
    pub fn merge_fields(&self) -> Vec<String> {
        let whole = self.whole();
        let sections = whole
            .paragraphs()
            .iter()
            .filter_map(|own| own.section.as_deref());
        let bands = sections.chain([&whole.last_section]);
        let bands = bands.flat_map(|section| section.bands.iter().flatten());
        let bands = bands.flat_map(|band| &band.story.paragraphs);
        let mut output: Vec<String> = Vec::new();
        for paragraph in whole.paragraphs().iter().chain(bands) {
            for object in paragraph.content.objects() {
                let Some((_, name)) = column(object) else {
                    continue;
                };
                let lower = name.to_lowercase();
                if output.iter().all(|known| known.to_lowercase() != lower) {
                    output.push(name);
                }
            }
        }
        output
    }

    /// Готовый документ для одной строки таблицы. Поля без столбца остаются.
    pub fn merged(&self, record: &MergeRecord) -> Result<Document, EditError> {
        let mut document = self.whole().into_owned();
        // Одна и та же часть колонтитулов бывает у нескольких разделов.
        let mut stories = Vec::new();
        for paragraph in &mut document.paragraphs {
            if let Some(section) = &mut paragraph.section {
                fill_bands(section, record, &mut stories)?;
            }
        }
        fill_bands(&mut document.last_section, record, &mut stories)?;
        let mut hollow = Vec::new();
        for (index, paragraph) in document.paragraphs.iter_mut().enumerate() {
            if fill(paragraph, record)? {
                hollow.push(index);
            }
        }
        // Строка адреса без данных не оставляет пустого места, как в Word.
        for index in hollow.into_iter().rev() {
            let own = &document.paragraphs[index];
            let is_free = own.place == Place::Body && own.section.is_none() && own.mark.is_none();
            if is_free && document.paragraphs.len() > 1 {
                document.paragraphs.remove(index);
            }
        }
        document.renumber();
        Ok(document)
    }
}

type Stories = Vec<(Arc<crate::Story>, Arc<crate::Story>)>;

fn fill_bands(
    section: &mut crate::Section,
    record: &MergeRecord,
    stories: &mut Stories,
) -> Result<(), EditError> {
    for band in section.bands.iter_mut().flatten() {
        let known = stories
            .iter()
            .find(|(old, _)| Arc::ptr_eq(old, &band.story));
        if let Some((_, new)) = known {
            band.story = Arc::clone(new);
            continue;
        }
        let paragraphs = band.story.paragraphs.iter();
        let mut objects = paragraphs.flat_map(|own| own.content.objects());
        if !objects.any(|object| column(object).is_some()) {
            continue;
        }
        let mut story = (*band.story).clone();
        for paragraph in &mut story.paragraphs {
            fill(paragraph, record)?;
        }
        let new = Arc::new(story);
        stories.push((std::mem::replace(&mut band.story, Arc::clone(&new)), new));
    }
    Ok(())
}

/// Ставит значения. `true` — в абзаце были только поля, и все они пусты.
fn fill(paragraph: &mut Paragraph, record: &MergeRecord) -> Result<bool, EditError> {
    let places: Vec<usize> = paragraph
        .content
        .text()
        .match_indices(OBJECT)
        .map(|(at, _)| at)
        .collect();
    let found = paragraph.content.styled_objects().zip(places);
    let found: Vec<_> = found
        .filter_map(|((object, format), at)| {
            let (code, name) = column(object)?;
            let value = record.get(&name.to_lowercase())?;
            Some((at, around(&code, value), format.clone()))
        })
        .collect();
    if found.is_empty() {
        return Ok(false);
    }
    let rest = paragraph.content.text().replace(OBJECT, "");
    let has_other = paragraph.content.objects().len() != found.len();
    // С конца: места впереди не сдвигаются.
    for (at, value, format) in found.into_iter().rev() {
        let value = value.replace("\r\n", "\n").replace('\r', "\n");
        let with = Fragment::plain(&value, format);
        paragraph.content.splice(at..at + OBJECT.len_utf8(), with)?;
    }
    let is_empty = paragraph.content.text().trim().is_empty();
    Ok(is_empty && rest.trim().is_empty() && !has_other)
}

/// Значение с текстом из ключей `\b` и `\f`. Он нужен только рядом с данными.
fn around(code: &Code, value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    let (before, after) = (code.value("b"), code.value("f"));
    let value = recased(code, value.to_owned());
    format!(
        "{}{value}{}",
        before.unwrap_or_default(),
        after.unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ParagraphId, Position, WriterSession};

    #[test]
    fn a_record_fills_fields_and_drops_empty_lines() {
        let mut session = WriterSession::new(Document::from_lines(["Кому: ", "", "Текст"]));
        for (line, name) in [(0, "Имя"), (1, "Адрес")] {
            let id = ParagraphId(line);
            let end = session.model().paragraph(id).unwrap().len();
            let place = Selection::caret(Position::new(id, end));
            let edit = session.model().insert_merge_field(&place, name).unwrap();
            session.commit(edit).unwrap();
        }
        let model = session.model();
        assert_eq!(model.merge_fields(), ["Имя", "Адрес"]);
        let record = |name: &str, address: &str| {
            let pairs = [("имя", name), ("адрес", address)];
            let pairs = pairs.map(|(key, value)| (key.to_owned(), value.to_owned()));
            MergeRecord::from(pairs)
        };
        let lines = |record| {
            let document = model.merged(&record).unwrap();
            let lines = document
                .paragraphs()
                .iter()
                .map(|own| own.text().to_owned());
            lines.collect::<Vec<_>>()
        };
        assert_eq!(
            lines(record("Ира", "Дом 1")),
            ["Кому: Ира", "Дом 1", "Текст"]
        );
        assert_eq!(lines(record("Пётр", "")), ["Кому: Пётр", "Текст"]);
    }
}
