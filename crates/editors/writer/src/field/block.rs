//! Поля из нескольких абзацев. Готовые строки ложатся на прежние абзацы:
//! меняется только то, что изменилось.

use std::collections::HashMap;
use std::ops::Range;

use ro_session::Model;

use super::{Code, PageNumbers, bibliography, contents, index};
use crate::{
    Document, EditError, FieldPart, Fragment, OBJECT, Operation, Paragraph, ParagraphId, TabStop,
};

/// Поле между двумя границами. Номера абзацев и места в них.
pub(super) struct Block {
    pub code: Code,
    open: usize,
    /// Место сразу за началом поля.
    from: usize,
    close: usize,
    /// Место перед концом поля.
    to: usize,
}

/// Строка оглавления или указателя.
pub(super) struct Line {
    pub style: String,
    pub tabs: Vec<TabStop>,
    pub content: Fragment,
}

/// Подготовка полей: правки закладок и стилей, а за ними строки.
pub(super) type Draft = (Vec<Operation>, Vec<Line>);

/// Часть абзаца, которую занимает строка.
struct Slot<'a> {
    paragraph: &'a Paragraph,
    range: Range<usize>,
}

impl Block {
    /// Внутри ли поля абзац с этим номером.
    pub(super) fn contains(&self, index: usize) -> bool {
        (self.open..=self.close).contains(&index)
    }

    pub(super) fn start(&self, document: &Document) -> Option<ParagraphId> {
        Some(document.paragraphs().get(self.open)?.id)
    }

    /// Ширина колонки, в которой стоят строки.
    pub(super) fn width(&self, document: &Document) -> u32 {
        let last = document.paragraphs().get(self.close - 1);
        last.map_or(0, |own| document.text_width(own.id))
    }

    /// Прежние значения полей внутри: новый номер страницы даст вёрстка.
    pub(super) fn labels(&self, document: &Document) -> HashMap<String, String> {
        let paragraphs = document.paragraphs().get(self.open..=self.close);
        let objects = paragraphs.unwrap_or_default().iter();
        let objects = objects.flat_map(|paragraph| paragraph.content.objects());
        objects
            .filter_map(|object| Some((object.code()?.to_owned(), object.label.clone())))
            .collect()
    }

    /// Места строк и признак того, что последнее из них стоит перед концом
    /// поля. `None` — внутри есть то, что нельзя заменить строками.
    fn slots<'a>(&self, document: &'a Document) -> Option<(Vec<Slot<'a>>, bool)> {
        let paragraphs = document.paragraphs();
        let (first, last) = (paragraphs.get(self.open)?, paragraphs.get(self.close)?);
        let mut slots = Vec::new();
        // Пустой абзац с разрывом раздела отделяет указатель в колонках.
        if first.section.is_none() {
            slots.push(Slot {
                paragraph: first,
                range: self.from..first.len(),
            });
        }
        let middle = paragraphs.get(self.open + 1..self.close)?;
        let ends_section = |own: &Paragraph| own.section.is_some() && own.is_empty();
        let count = match middle.last().is_some_and(ends_section) {
            true => middle.len() - 1,
            false => middle.len(),
        };
        slots.extend(middle[..count].iter().map(|paragraph| Slot {
            paragraph,
            range: 0..paragraph.len(),
        }));
        let has_tail = self.to > 0;
        if has_tail {
            slots.push(Slot {
                paragraph: last,
                range: 0..self.to,
            });
        }
        let is_free = |slot: &Slot<'_>| {
            let own = slot.paragraph;
            let mut runs = own.content.runs().iter();
            own.place == first.place
                && (own.section.is_none() || own.id == last.id)
                && own.mark.is_none()
                && runs.all(|run| run.format.revision.is_none())
                && own.content.objects().iter().all(|own| own.is_removable())
        };
        let is_plain = last.place == first.place && slots.iter().all(is_free);
        is_plain.then_some((slots, has_tail))
    }

    /// Операции, после которых в поле стоят именно эти строки.
    fn fill(&self, document: &Document, lines: &[Line]) -> Option<Vec<Operation>> {
        let (mut slots, has_tail) = self.slots(document)?;
        let mut steps = Vec::new();
        let tail = has_tail.then(|| slots.pop()).flatten();
        let (heads, end) = match lines.split_last() {
            Some((last, heads)) if tail.is_some() && !heads.is_empty() => (heads, Some(last)),
            _ => (lines, None),
        };
        if let Some(slot) = &tail {
            match end {
                Some(line) => put(slot, line, &mut steps),
                None if slot.range.is_empty() => {}
                None => steps.push(Operation::Replace {
                    paragraph: slot.paragraph.id,
                    range: slot.range.clone(),
                    with: Fragment::default(),
                }),
            }
        }
        for (slot, line) in slots.iter().zip(heads) {
            put(slot, line, &mut steps);
        }
        for slot in slots.iter().skip(heads.len()) {
            steps.push(Operation::Remove {
                paragraph: slot.paragraph.id,
            });
        }
        let first = document.paragraphs().get(self.open)?;
        let after = self.open + 1 + slots.len() - usize::from(first.section.is_none());
        let added = heads.iter().skip(slots.len()).enumerate();
        for (number, line) in added {
            let shift = u32::try_from(number).ok()?;
            let mut paragraph = Paragraph::new(ParagraphId(document.next_id + shift), "");
            paragraph.place = first.place;
            paragraph.style = Some(line.style.clone());
            paragraph.format.tabs = line.tabs.clone();
            paragraph.content = line.content.clone();
            steps.push(Operation::Insert {
                index: after + number,
                paragraph: Box::new(paragraph),
            });
        }
        Some(steps)
    }
}

fn put(slot: &Slot<'_>, line: &Line, steps: &mut Vec<Operation>) {
    let own = slot.paragraph;
    let known = own.content.slice(slot.range.clone());
    if !known.is_ok_and(|known| is_same(&known, &line.content)) {
        steps.push(Operation::Replace {
            paragraph: own.id,
            range: slot.range.clone(),
            with: line.content.clone(),
        });
    }
    if own.style.as_ref() != Some(&line.style) {
        steps.push(Operation::SetStyle {
            paragraph: own.id,
            style: Some(line.style.clone()),
        });
    }
    if own.format.tabs != line.tabs && !own.format.custom_tabs {
        let mut format = own.format.clone();
        format.tabs = line.tabs.clone();
        steps.push(Operation::ParagraphLayout(own.id, Box::new(format)));
    }
}

/// Одинаковы ли строки для читателя. Номера из файла не сравниваются.
fn is_same(known: &Fragment, new: &Fragment) -> bool {
    let clean = |content: &Fragment| {
        content.clone().restyle(|format| {
            format.bookmarks.clear();
            format.control = None;
            if let Some(link) = &mut format.link {
                link.origin = None;
            }
        })
    };
    let (known, new) = (clean(known), clean(new));
    let mut objects = known.objects().iter().zip(new.objects());
    known.text() == new.text()
        && known.runs() == new.runs()
        && objects.all(|(a, b)| a.code() == b.code() && a.label == b.label)
}

/// Поля верхнего уровня. Поле с другим полем из нескольких абзацев внутри
/// пропускается целиком.
pub(super) fn blocks(document: &Document) -> Vec<Block> {
    struct Start {
        code: String,
        index: usize,
        from: usize,
        is_nested: bool,
    }
    let mut output = Vec::new();
    let mut open: Vec<Start> = Vec::new();
    for (index, paragraph) in document.paragraphs().iter().enumerate() {
        let objects = paragraph.content.objects();
        if objects.iter().all(|object| object.edge().is_none()) {
            continue;
        }
        let places = paragraph.text().match_indices(OBJECT);
        for (object, (at, sign)) in objects.iter().zip(places) {
            match (object.edge(), &object.field) {
                (Some(FieldPart::Open), Some(field)) => {
                    if let Some(outer) = open.last_mut() {
                        outer.is_nested = true;
                    }
                    open.push(Start {
                        code: field.code.clone(),
                        index,
                        from: at + sign.len(),
                        is_nested: false,
                    });
                }
                (Some(FieldPart::Close), _) => {
                    let Some(start) = open.pop() else { continue };
                    if open.is_empty() && !start.is_nested && start.index < index {
                        output.push(Block {
                            code: Code::parse(&start.code),
                            open: start.index,
                            from: start.from,
                            close: index,
                            to: at,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    output
}

/// Собирает поля заново и сразу применяет правки.
pub(super) fn rebuild(
    model: &mut Document,
    pages: Option<&PageNumbers>,
) -> Result<Vec<Operation>, EditError> {
    let mut output = Vec::new();
    for number in 0..blocks(model).len() {
        let all = blocks(model);
        let Some(block) = all.get(number) else { break };
        let draft = match block.code.name.as_str() {
            "TOC" => contents::lines(model, &all, block)?,
            // Номера страниц появятся в следующем проходе.
            "INDEX" if pages.is_none() && model.surroundings.pages.is_some() => None,
            "INDEX" => index::lines(model, &all, block, pages),
            "BIBLIOGRAPHY" => bibliography::lines(model, block),
            _ => None,
        };
        let Some((mut steps, lines)) = draft else {
            continue;
        };
        let Some(filled) = block.fill(model, &lines) else {
            continue;
        };
        steps.extend(filled);
        for step in &steps {
            model.apply(step)?;
        }
        if !steps.is_empty() {
            model.settle();
        }
        output.extend(steps);
    }
    Ok(output)
}
