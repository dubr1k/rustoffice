//! Списки слайдов документа и текст, который хранится в них.

use ro_odraw::Record;

use super::passage::{self, Passage};
use super::tagged;
use crate::ids;

/// Слайд, образец или заметка в списке.
#[derive(Debug, Clone, Default)]
pub(super) struct Entry<'a> {
    /// Номер объекта в файле.
    pub object: u32,
    /// Номер, на который ссылаются остальные.
    pub id: u32,
    /// Тексты заполнителей: фигура слайда ссылается на них по порядку.
    pub texts: Vec<Passage<'a>>,
}

pub(super) fn entries<'a>(document: &Record<'a>, instance: u16) -> Vec<Entry<'a>> {
    let is_own = |own: &Record| own.kind == ids::SLIDES && own.instance == instance;
    let mut output: Vec<Entry> = Vec::new();
    let mut texts = Vec::new();
    for record in document
        .children()
        .filter(is_own)
        .flat_map(|own| own.children())
    {
        if record.kind != ids::PERSIST {
            texts.push(record);
            continue;
        }
        if let Some(last) = output.last_mut() {
            last.texts = passage::list(std::mem::take(&mut texts));
        }
        let mut input = record.input();
        let object = input.u32().unwrap_or_default();
        let id = input.skip(8).and_then(|()| input.u32());
        output.push(Entry {
            object,
            id: id.unwrap_or_default(),
            texts: Vec::new(),
        });
    }
    if let Some(last) = output.last_mut() {
        last.texts = passage::list(texts);
    }
    number(document, &mut output);
    output
}

/// Раздаёт текстам нумерацию: PowerPoint 2000 дописал её отдельным списком, где
/// стоят номер слайда, вид текста и описания.
fn number<'a>(document: &Record<'a>, entries: &mut [Entry<'a>]) {
    let lists = document.children().filter(|own| own.kind == ids::LIST);
    let tags = lists.filter_map(|own| tagged(&own, "___PPT9"));
    let own = tags.filter_map(|own| own.child(ids::OUTLINE_NUMBERING));
    let mut place = None;
    for record in own.flat_map(|own| own.children()) {
        match record.kind {
            ids::OUTLINE_NUMBERING_HEAD => {
                let mut input = record.input();
                place = input.u32().zip(input.u32());
            }
            ids::NUMBERING => {
                let Some((slide, kind)) = place.take() else {
                    continue;
                };
                let entry = entries.iter_mut().find(|own| own.id == slide);
                let mut texts = entry.into_iter().flat_map(|own| &mut own.texts);
                let text = texts.find(|own| u32::from(own.kind) == kind && own.numbering.is_none());
                if let Some(text) = text {
                    text.numbering = Some(record);
                }
            }
            _ => {}
        }
    }
}
