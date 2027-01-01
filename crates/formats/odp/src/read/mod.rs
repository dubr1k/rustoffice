//! Чтение презентации.

mod look;
mod media;
mod page;
mod shape;
mod shows;
mod style;
mod table;
mod text;
mod timing;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ro_codecs::xml::NodeId;
use ro_i18n::Phrase;
use ro_odf::{OdfError, OdfFile, Part, Scope};
use ro_slides::{LayoutId, Presentation, SlideId};

/// Номер первого слайда в файле PPTX.
const FIRST: u32 = 256;
/// Больше слайдов и образцов настоящие презентации не содержат.
const MAX_PAGES: usize = 5000;

/// Где лежит читаемое: содержимое и образцы хранятся в разных частях.
#[derive(Clone, Copy)]
struct Place<'a> {
    part: &'a Part,
    scope: Scope,
}

struct Reader<'a> {
    file: &'a OdfFile,
    deck: Presentation,
    /// Имена добавленных рисунков по содержимому.
    media: HashMap<Arc<[u8]>, String>,
    /// Слайды по имени страницы: на них ведут ссылки.
    slides: HashMap<String, SlideId>,
    /// Макеты по имени образца.
    layouts: HashMap<String, LayoutId>,
    notices: Vec<Phrase>,
}

/// Читает презентацию. Номера слайдов идут подряд с 256, макеты принадлежат
/// единственному образцу.
pub fn read(file: &OdfFile) -> Result<(Presentation, Vec<Phrase>), OdfError> {
    let content = Place {
        part: &file.content,
        scope: Scope::Content,
    };
    let part = content.part;
    let body = part.child(part.root(), "office:body");
    let show = body.and_then(|body| {
        let own = part.child(body, "office:presentation");
        own.or_else(|| part.child(body, "office:drawing"))
    });
    let show = show.ok_or(OdfError::NotOdf)?;
    let mut reader = Reader {
        file,
        deck: Presentation {
            properties: file.properties(),
            ..Presentation::default()
        },
        media: HashMap::new(),
        slides: HashMap::new(),
        layouts: HashMap::new(),
        notices: Vec::new(),
    };
    let pages = part.children(show, "draw:page").take(MAX_PAGES);
    let pages: Vec<NodeId> = pages.collect();
    let mut duplicates = HashSet::new();
    for (node, id) in pages.iter().zip(FIRST..) {
        let name = part.attribute(*node, "draw:name");
        // Безымянные страницы LibreOffice зовёт по порядку.
        let name = name.unwrap_or_else(|| format!("page{}", id - FIRST + 1));
        if reader.slides.insert(name.clone(), SlideId(id)).is_some() {
            duplicates.insert(name);
        }
    }
    reader
        .slides
        .retain(|name, _| !name.is_empty() && !duplicates.contains(name));
    reader.shows(part, show);
    let scope = file.styles.common_scope();
    let common = Place {
        part: file.styles.part(scope),
        scope,
    };
    reader.size(common, content, pages.first().copied());
    reader.masters(common);
    let declared = page::Declared::read(part, show);
    for (node, id) in pages.into_iter().zip(FIRST..) {
        let slide = reader.slide(content, node, SlideId(id), &declared);
        reader.deck.slides.push(slide);
    }
    if file.has_macros() {
        reader.notice(Phrase::new(
            "Макросы не перенесены",
            "Macros were not carried over",
        ));
    }
    Ok((reader.deck, reader.notices))
}

impl Reader<'_> {
    fn notice(&mut self, notice: Phrase) {
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }
}
