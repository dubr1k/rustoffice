//! Библиотека рисунков живёт в Shared до завершения приложения.
//! Храним геометрию, цвет, данные картинок и введённые пользователем подписи.
//! Ссылок на документ, автора, описание и пути к файлам в ней нет.

mod imprint;
mod panel;
#[cfg(test)]
mod tests;

use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize, Phrase, tr};
use ro_pdf::{Annotation, AnnotationKind, Body, Ink, Page, Picture, Rect};
use ro_shell::actions::{self, PenLine, PicturePlace};
use ro_shell::{Action, Target, Window};

const LIMIT: usize = 12;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_IMAGE: usize = 4 * 1024 * 1024;
const MAX_PIXELS: u64 = 12_000_000;
const BLOCKED: Phrase = Phrase::new(
    "Рисунок пересекает отметку удаления или область, которая может скрывать данные.",
    "The drawing overlaps a redaction or an area that may hide data.",
);
const INVALID: Phrase = Phrase::new(
    "Выберите целиком видимый рисунок RustOffice или добавленную картинку.",
    "Select a fully visible RustOffice drawing or an inserted picture.",
);
const TOO_LARGE: Phrase = Phrase::new(
    "Предел для рисунка — 50 000 точек, для картинки — 4 МиБ и 12 млн пикселей.",
    "Limit per drawing: 50,000 points. Limit per image: 4 MiB and 12 million pixels.",
);
const SMALL: Phrase = Phrase::new(
    "Мало места для рисунка. Выделите область побольше.",
    "There is too little space for this drawing. Select a larger area.",
);

#[derive(Default)]
pub(crate) struct Stamps {
    next: u64,
    saved: Vec<Entry>,
    /// Последний готовый оттиск можно использовать повторно без отрисовки.
    prepared: Option<Entry>,
    typed: String,
    warning: Option<Phrase>,
}

struct Entry {
    id: u64,
    name: String,
    size: (f32, f32),
    graphic: Graphic,
    bytes: usize,
}

enum Graphic {
    Ink(Ink, [u8; 3]),
    Image(Picture),
    Signature(Picture, String),
}

fn visible(rect: Rect, page: &Page) -> bool {
    rect.is_finite()
        && rect.width > 0.
        && rect.height > 0.
        && rect.x >= -0.01
        && rect.y >= -0.01
        && rect.right() <= page.width + 0.01
        && rect.bottom() <= page.height + 0.01
}

fn owned(mark: &Annotation) -> bool {
    // При повторном чтении только собственные проверенные Ink получают точки.
    // У штампа из чужого PDF есть только внешнее представление Body::Plain.
    matches!((mark.kind, &mark.body), (AnnotationKind::Ink, Body::Ink(_)))
        || (mark.origin.is_none()
            && matches!(
                (mark.kind, &mark.body),
                (AnnotationKind::Stamp, Body::Picture(_))
            ))
}

impl Stamps {
    fn remember(&mut self, page: &Page, mark: &Annotation, l: Language) -> Result<(), Phrase> {
        if !owned(mark) || !visible(mark.rect, page) {
            return Err(INVALID);
        }
        if page.may_hide_data(&mark.rect) {
            return Err(BLOCKED);
        }
        let (graphic, bounds, bytes) = match &mark.body {
            Body::Ink(ink) => {
                if ink.strokes.len() > Ink::MAX_POINTS {
                    return Err(TOO_LARGE);
                }
                let count = ink.strokes.iter().map(Vec::len).sum::<usize>();
                if count > Ink::MAX_POINTS {
                    return Err(TOO_LARGE);
                }
                if !(0.25..=40.).contains(&ink.width)
                    || ink.strokes.iter().any(Vec::is_empty)
                    || ink
                        .strokes
                        .iter()
                        .flatten()
                        .any(|pt| !pt.x.is_finite() || !pt.y.is_finite())
                {
                    return Err(INVALID);
                }
                let bounds = ink.bounds().ok_or(INVALID)?;
                if !visible(bounds, page) {
                    return Err(INVALID);
                }
                if page.may_hide_data(&bounds) {
                    return Err(BLOCKED);
                }
                let bytes = count * size_of::<ro_pdf::Point>()
                    + ink.strokes.len() * size_of::<Vec<ro_pdf::Point>>();
                // Координаты храним относительно левого верхнего угла.
                let mut ink = ink.clone();
                for point in ink.strokes.iter_mut().flatten() {
                    point.x -= bounds.x;
                    point.y -= bounds.y;
                }
                (Graphic::Ink(ink, mark.color), bounds, bytes)
            }
            Body::Picture(picture) => {
                let bytes = picture.data.len();
                let pixels = u64::from(picture.width) * u64::from(picture.height);
                if bytes > MAX_IMAGE || pixels > MAX_PIXELS {
                    return Err(TOO_LARGE);
                }
                if bytes == 0 || pixels == 0 || !(1..=8).contains(&picture.orientation) {
                    return Err(INVALID);
                }
                (Graphic::Image(picture.clone()), mark.rect, bytes)
            }
            _ => return Err(INVALID),
        };
        let id = self.next + 1;
        let name = match &graphic {
            Graphic::Ink(..) => tr!(l, "Подпись {id}", "Signature {id}"),
            _ => tr!(l, "Штамп {id}", "Stamp {id}"),
        };
        self.save(Entry {
            id,
            name,
            size: (bounds.width, bounds.height),
            graphic,
            bytes,
        })
    }

    fn text_entry(&self, text: &str, color: [u8; 3], framed: bool) -> Result<Entry, Phrase> {
        let picture = imprint::render(text, color, framed)?;
        let text = text.trim();
        let bytes = picture.data.len();
        if bytes > MAX_IMAGE {
            return Err(TOO_LARGE);
        }
        // При обычной вставке надпись соответствует кеглю 18 пт.
        let scale = (18.0_f32 / 64.).min(240. / picture.width as f32);
        let size = (picture.width as f32 * scale, picture.height as f32 * scale);
        let graphic = if framed {
            Graphic::Image(picture)
        } else {
            Graphic::Signature(picture, text.to_owned())
        };
        Ok(Entry {
            id: self.next + 1,
            name: text.to_owned(),
            size,
            graphic,
            bytes,
        })
    }

    fn prepare(&mut self, title: &str, color: [u8; 3]) -> Result<u64, Phrase> {
        let name = title.to_uppercase();
        if let Some(entry) = &self.prepared
            && entry.name == name
        {
            return Ok(entry.id);
        }
        let entry = self.text_entry(&name, color, true)?;
        self.next = entry.id;
        self.prepared = Some(entry);
        Ok(self.next)
    }

    fn save_signature(&mut self) -> Result<(), Phrase> {
        let entry = self.text_entry(&self.typed, imprint::SIGNATURE, false)?;
        self.save(entry)?;
        self.typed.clear();
        Ok(())
    }

    fn save(&mut self, entry: Entry) -> Result<(), Phrase> {
        let used: usize = self.saved.iter().map(|item| item.bytes).sum();
        if self.saved.len() >= LIMIT || entry.bytes + used > MAX_BYTES {
            return Err(Phrase::new(
                "В списке помещается 12 рисунков до 16 МиБ суммарно. Удалите ненужные рисунки.",
                "The list holds 12 drawings and up to 16 MiB in total. Remove unused drawings.",
            ));
        }
        self.next = entry.id;
        self.saved.push(entry);
        Ok(())
    }

    pub(crate) fn insert(
        &self,
        window: &mut Window,
        target: Target,
        index: usize,
        id: u64,
        l: Language,
        author: &str,
    ) -> Result<(), String> {
        let stale = || {
            l.pick(
                "Документ или список рисунков изменился. Повторите вставку.",
                "The document or drawing list changed. Insert again.",
            )
            .to_owned()
        };
        if window.active_id() != Some(target.tab) {
            return Err(stale());
        }
        let entry = self
            .saved
            .iter()
            .chain(&self.prepared)
            .find(|item| item.id == id)
            .ok_or_else(stale)?;
        let tab = window.resolve(&target).map_err(|_| stale())?;
        if let Some(reason) = tab.document.read_only() {
            return Err(reason.localize(l));
        }
        let OpenDocument::Pdf(opened) = &tab.document else {
            return Err(stale());
        };
        let session = &opened.session;
        let page = session.model().pages.get(index).ok_or_else(stale)?;
        let selection = session.selection();
        let region = selection.region.filter(|_| selection.page == index);
        let (w, h) = entry.size;
        let area = match region {
            Some(rect) => rect
                .intersection(&page.bounds())
                .ok_or_else(|| SMALL.localize(l))?
                .fitted(w, h),
            None => {
                // На другой странице пытаемся сохранить физический размер оригинала.
                let (width, height) = (page.width.min(w), page.height.min(h));
                Rect::new(
                    (page.width - width) / 2.,
                    (page.height - height) / 2.,
                    width,
                    height,
                )
                .fitted(w, h)
            }
        };
        if !visible(area, page) || area.width < 2. || area.height < 2. {
            return Err(SMALL.localize(l));
        }
        if page.may_hide_data(&area) {
            return Err(BLOCKED.localize(l));
        }
        match &entry.graphic {
            Graphic::Image(picture) | Graphic::Signature(picture, _) => actions::insert_picture(
                &mut tab.document,
                PicturePlace::Page(index, Some(area)),
                picture.clone(),
                "",
                author,
                l,
            ),
            Graphic::Ink(ink, color) => {
                // Один пункт запаса вокруг пера входит в рамку с каждой стороны.
                let factor = ((area.width - 2.) / (w - 2.)).min((area.height - 2.) / (h - 2.));
                if !factor.is_finite() || factor <= 0.0 {
                    return Err(SMALL.localize(l));
                }
                let mut ink = ink.clone();
                ink.width = (ink.width * factor).clamp(0.25, 40.);
                for pt in ink.strokes.iter_mut().flatten() {
                    pt.x = area.x + area.width / 2. + (pt.x - w / 2.) * factor;
                    pt.y = area.y + area.height / 2. + (pt.y - h / 2.) * factor;
                }
                let bounds = ink.bounds().ok_or_else(|| INVALID.localize(l))?;
                if !visible(bounds, page) {
                    return Err(SMALL.localize(l));
                }
                if page.may_hide_data(&bounds) {
                    return Err(BLOCKED.localize(l));
                }
                let line = PenLine {
                    page: index,
                    ink,
                    color: *color,
                    is_more: false,
                };
                actions::run_as(&mut tab.document, &Action::Draw(line), l, None, author)
            }
        }
    }
}
