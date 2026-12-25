//! Одна страница: пометки, распознанный текст, поворот и свойства, которые
//! она наследовала от дерева.

use hayro_interpret::hayro_syntax::object::Dict;
use hayro_interpret::hayro_syntax::page::Page as Source;
use hayro_interpret::kurbo::Affine;
use ro_pdf::Page;

use super::copier::Copier;
use super::{STRUCTURE, annotation, list, ocr, set_list};
use crate::PdfError;
use crate::content;
use crate::read::geometry::{to_page, turned};
use crate::syntax::{Entries, Update, elements};

/// Свойства, которые страница берёт у узлов дерева.
const INHERITED: [&str; 4] = ["Resources", "MediaBox", "CropBox", "Rotate"];
/// Связи с прежним файлом, которые в новом ни к чему не ведут.
const FOREIGN: [&str; 3] = ["StructParents", "B", "Metadata"];
const MAX_LEVELS: usize = 64;

/// Как номера объектов страницы переходят в записываемый файл.
pub(super) enum Space<'c, 'a> {
    /// Страница этого же файла.
    Own,
    Import(&'c mut Copier<'a>),
}

impl Space<'_, '_> {
    /// Меняет содержимое пометки файла.
    pub fn change(&mut self, id: (u32, u16), body: Vec<u8>, update: &mut Update) {
        match self {
            Self::Own => update.replace(id, body),
            Self::Import(copier) => copier.change((id.0, i32::from(id.1)), body),
        }
    }

    /// Значение исходника в записываемом файле.
    pub(super) fn value(&mut self, raw: &[u8], update: &mut Update) -> Result<Vec<u8>, PdfError> {
        match self {
            Self::Own => Ok(raw.to_vec()),
            Self::Import(copier) => copier.value(raw, update),
        }
    }

    /// Пометку удалили со страницы.
    pub fn leave(&mut self, id: (u32, i32)) {
        if let Self::Import(copier) = self {
            copier.leave(id);
        }
    }
}

/// Страница документа и то, откуда она взята.
pub(super) struct Sheet<'s, 'a> {
    /// У пустой страницы исходника нет.
    pub source: Option<&'s Source<'a>>,
    pub origin: &'s Page,
    pub page: &'s Page,
    /// Ссылка на записываемую страницу.
    pub link: &'s str,
    /// Страница попадает в новое дерево и должна хранить всё сама.
    pub is_whole: bool,
    /// Общий шрифт создаваемых в этой редакции надписей.
    pub text_font: &'s super::text_look::TextFont,
    /// None при подготовке растра для окна. Его переходы обрабатывает модель.
    pub targets: Option<super::links::Targets<'s>>,
}

impl Sheet<'_, '_> {
    /// Словарь страницы без `Parent`, если она переносится целиком. `None` —
    /// изменений нет.
    pub fn write(
        &self,
        space: &mut Space<'_, '_>,
        update: &mut Update,
    ) -> Result<Option<Entries>, PdfError> {
        let unsupported = || PdfError::Unsupported(STRUCTURE);
        let (page, raw) = (self.page, self.source.map(Source::raw));
        let mut entries = match raw {
            Some(raw) => Entries::parse(raw.data()).ok_or_else(unsupported)?,
            None => self.blank(),
        };
        let mut changed = self.is_whole;
        if let Some(raw) = raw.filter(|_| self.is_whole) {
            for key in INHERITED {
                if entries.get(key).is_none()
                    && let Some(value) = inherited(raw, key)
                {
                    entries.set(key, value);
                }
            }
            entries.remove("Parent");
        }
        let mut added = Vec::new();
        let links = self.targets.filter(|_| super::links::changed(self));
        if page.annotations != self.origin.annotations || links.is_some() {
            let place = self.place(page.turns);
            let changes = annotation::write(self, place, space, update)?;
            if let Some(targets) = links {
                added = super::links::write(self, targets, place, &changes, space, update)?;
                added.extend(changes.added);
                // Ссылки уже содержат номера объектов конечного файла.
                entries.remove("Annots");
                changed = true;
            } else if !changes.is_empty() {
                let known = raw.map(|raw| list(raw, "Annots")).unwrap_or_default();
                set_list(&mut entries, "Annots", &changes.keep(known));
                added = changes.added;
                changed = true;
            }
        }
        let previous = !self.origin.ocr.is_empty();
        let replace = page.ocr != self.origin.ocr
            || previous && (page.has_content_edits() || page.turns != 0);
        if replace && let Some(source) = self.source {
            ocr::unfold(source.raw(), &mut entries).ok_or_else(unsupported)?;
            if previous {
                ocr::detach(source, &mut entries).ok_or_else(unsupported)?;
            }
            changed = true;
        }
        let edited = self.source.filter(|_| page.has_content_edits());
        let content = match edited {
            None => None,
            Some(source) => {
                let known = ocr::resources(source.raw());
                let own = content::unfolded(&known).ok_or_else(unsupported)?;
                entries.set("Resources", own.to_bytes());
                // Прежнее содержимое в новый файл не переносится.
                entries.remove("Contents");
                let mut adopt = |raw: &[u8], update: &mut Update| space.value(raw, update);
                let mut rewritten = content::rewrite(source, known, page, &mut adopt, update)?;
                if previous {
                    ocr::detach_merged(source, &mut rewritten.content).ok_or_else(unsupported)?;
                }
                Some(rewritten)
            }
        };
        if previous && replace {
            let source = self.source.ok_or_else(unsupported)?;
            ocr::clean(source, &mut entries).ok_or_else(unsupported)?;
        }
        if let Space::Import(copier) = space {
            FOREIGN.iter().for_each(|key| entries.remove(key));
            let body = copier.value(&entries.to_bytes(), update)?;
            entries = Entries::parse(&body).ok_or_else(unsupported)?;
        }
        if let Some(content) = content {
            let own = entries.get("Resources").and_then(Entries::parse);
            let mut own = own.ok_or_else(unsupported)?;
            content.added.write(&mut own).ok_or_else(unsupported)?;
            entries.set("Resources", own.to_bytes());
            let link = update.add_stream(Entries::default(), &content.content);
            entries.set("Contents", link);
            changed = true;
        }
        if !added.is_empty() {
            let known = entries.get("Annots").and_then(elements);
            let mut all = known.unwrap_or_default();
            all.append(&mut added);
            set_list(&mut entries, "Annots", &all);
        }
        if replace && !page.ocr.is_empty() {
            let place = |turns| self.place(turns);
            ocr::write(page, &place, &mut entries, update).ok_or_else(unsupported)?;
            changed = true;
        }
        if page.turns != 0 {
            entries.set("Rotate", page.rotation.to_string());
            changed = true;
        }
        Ok(changed.then_some(entries))
    }

    fn blank(&self) -> Entries {
        let (width, height) = size(self.page);
        let mut entries = Entries::default();
        entries.set("Type", "/Page");
        entries.set("MediaBox", format!("[0 0 {width} {height}]"));
        entries.set("Resources", "<<>>");
        entries
    }

    /// Перевод координат файла в координаты страницы, повёрнутой на `turns`.
    fn place(&self, turns: u8) -> Affine {
        transform(self.source, self.page, turns)
    }
}

/// Стороны страницы до добавленного поворота.
fn size(page: &Page) -> (f32, f32) {
    match page.turns % 2 {
        0 => (page.width, page.height),
        _ => (page.height, page.width),
    }
}

/// Тот же перевод для страницы документа и её исходника.
pub(super) fn transform(source: Option<&Source<'_>>, page: &Page, turns: u8) -> Affine {
    let size = size(page);
    let base = match source {
        Some(source) => to_page(source),
        None => Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, f64::from(size.1)]),
    };
    turned(base, size, turns)
}

/// Значение ближайшего узла дерева, у которого оно есть.
fn inherited(page: &Dict<'_>, key: &str) -> Option<Vec<u8>> {
    let mut node = page.get::<Dict<'_>>("Parent");
    for _ in 0..MAX_LEVELS {
        let current = node?;
        let entries = Entries::parse(current.data())?;
        if let Some(value) = entries.get(key) {
            return Some(value.to_vec());
        }
        node = current.get::<Dict<'_>>("Parent");
    }
    None
}
