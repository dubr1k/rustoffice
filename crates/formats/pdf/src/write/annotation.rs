//! Пометки: новые, изменённые и удалённые.

use hayro_interpret::hayro_syntax::object::{Dict, ObjectIdentifier};
use hayro_interpret::hayro_syntax::page::Page as Source;
use hayro_interpret::kurbo::Affine;
use ro_pdf::{Annotation, AnnotationKind, Body, Rect};

use super::look::{self, OWN_TEXT, Paper};
use super::page::{Sheet, Space};
use super::{STRUCTURE, picture};
use crate::PdfError;
use crate::read::geometry::corners;
use crate::syntax::{Entries, Update, text_string};

/// Изменения списка пометок страницы.
#[derive(Default)]
pub(super) struct Changes {
    pub added: Vec<Vec<u8>>,
    removed: Vec<Vec<u8>>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }

    /// Прежний список без удалённых пометок.
    pub fn keep(&self, list: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
        self.keep_indexed(list).map(|(_, value)| value).collect()
    }

    /// Индексы в исходном массиве нужны для правки ссылок вместе с пометками.
    pub fn keep_indexed(&self, list: Vec<Vec<u8>>) -> impl Iterator<Item = (usize, Vec<u8>)> {
        let words = |value: &[u8]| -> Vec<Vec<u8>> {
            let parts = value.split(u8::is_ascii_whitespace);
            parts
                .filter(|part| !part.is_empty())
                .map(<[u8]>::to_vec)
                .collect()
        };
        let removed: Vec<_> = self.removed.iter().map(|value| words(value)).collect();
        list.into_iter()
            .enumerate()
            .filter(move |(_, value)| removed.is_empty() || !removed.contains(&words(value)))
    }
}

pub(super) fn write(
    sheet: &Sheet<'_, '_>,
    place: Affine,
    space: &mut Space<'_, '_>,
    update: &mut Update,
) -> Result<Changes, PdfError> {
    let (origin, page) = (sheet.origin, sheet.page);
    let xref = sheet.source.map(Source::xref);
    let mut changes = Changes::default();
    let dict = |(number, generation): (u32, u16)| {
        let id = ObjectIdentifier::new(number, i32::from(generation));
        xref?.get::<Dict<'_>>(id)
    };
    for annotation in &page.annotations {
        let Some(id) = annotation.origin else {
            if annotation.kind != AnnotationKind::Other {
                let created = create(place, sheet, annotation, update)?;
                changes.added.push(created.into_bytes());
            }
            continue;
        };
        let known = origin
            .annotations
            .iter()
            .find(|known| known.origin == Some(id));
        let Some(known) = known else { continue };
        let is_moved = is_moved(sheet, known, annotation);
        let is_retold = known.contents != annotation.contents;
        if is_moved || is_retold {
            let mut entries = dict(id)
                .and_then(|dict| Entries::parse(dict.data()))
                .ok_or(PdfError::Unsupported(STRUCTURE))?;
            if is_moved {
                // Рисунок пометки программы растягивают по её рамке.
                entries.set("Rect", frame(place, &annotation.rect).0);
                if annotation.kind == AnnotationKind::Redaction {
                    // Отметка другой программы удаляет по прежним углам.
                    entries.remove("QuadPoints");
                }
            }
            if is_retold {
                entries.set("Contents", text_string(&annotation.contents));
                // Форматированная копия текста больше не соответствует
                // содержимому.
                entries.remove("RC");
            }
            space.change(id, entries.to_bytes(), update);
        }
    }
    for known in &origin.annotations {
        let Some(id) = known.origin else { continue };
        if page
            .annotations
            .iter()
            .any(|annotation| annotation.origin == Some(id))
        {
            continue;
        }
        changes
            .removed
            .push(format!("{} {} R", id.0, id.1).into_bytes());
        space.leave((id.0, i32::from(id.1)));
        if let Some(popup) = dict(id).and_then(|dict| dict.get_ref("Popup")) {
            space.leave((popup.obj_number, popup.gen_number));
            let popup = format!("{} {} R", popup.obj_number, popup.gen_number);
            changes.removed.push(popup.into_bytes());
        }
    }
    Ok(changes)
}

/// Сдвинули ли пометку файла. Поворот страницы сдвигом не считается.
fn is_moved(sheet: &Sheet<'_, '_>, known: &Annotation, annotation: &Annotation) -> bool {
    let size = (sheet.origin.width, sheet.origin.height);
    let a = known.rect.turned_by(sheet.page.turns, size);
    let b = annotation.rect;
    let shifts = [a.x - b.x, a.y - b.y, a.width - b.width, a.height - b.height];
    shifts.iter().any(|shift| shift.abs() > 0.02)
}

/// Рамка в координатах файла: готовая запись и крайние значения.
pub(super) fn frame(place: Affine, rect: &Rect) -> (String, [f64; 4]) {
    let points = corners(place, rect);
    let xs = points.map(|point| point.x);
    let ys = points.map(|point| point.y);
    let least = |values: [f64; 4]| values.into_iter().fold(f64::INFINITY, f64::min);
    let most = |values: [f64; 4]| values.into_iter().fold(f64::NEG_INFINITY, f64::max);
    let sides = [least(xs), least(ys), most(xs), most(ys)];
    let [x0, y0, x1, y1] = sides;
    (format!("[{x0:.3} {y0:.3} {x1:.3} {y1:.3}]"), sides)
}

/// Создаёт пометку вместе с готовым внешним видом: без него часть программ
/// ничего не рисует.
fn create(
    place: Affine,
    sheet: &Sheet<'_, '_>,
    annotation: &Annotation,
    update: &mut Update,
) -> Result<String, PdfError> {
    let points = corners(place, &annotation.rect);
    let (rect, [x0, y0, x1, y1]) = frame(place, &annotation.rect);
    let (width, height) = (x1 - x0, y1 - y0);
    let [r, g, b] = annotation.color.map(|part| f32::from(part) / 255.0);
    let color = format!("{r:.4} {g:.4} {b:.4}");

    let mut entries = Entries::default();
    entries.set("Type", "/Annot");
    let mut resources = "<<>>".to_owned();
    let paper = Paper::new(place);
    let look = match annotation.kind {
        AnnotationKind::Underline | AnnotationKind::Strikeout => {
            let Body::Lines(lines) = &annotation.body else {
                return Err(PdfError::Unsupported(STRUCTURE));
            };
            let is_under = annotation.kind == AnnotationKind::Underline;
            let subtype = if is_under { "/Underline" } else { "/StrikeOut" };
            entries.set("Subtype", subtype);
            entries.set("QuadPoints", look::quads(&paper, lines));
            look::strips(&paper, lines, is_under, &color)
        }
        AnnotationKind::Ink => {
            let Body::Ink(ink) = &annotation.body else {
                return Err(PdfError::Unsupported(STRUCTURE));
            };
            entries.set("Subtype", "/Ink");
            let path = look::ink(&paper, ink, &color, &mut entries);
            if ink.opacity == 100 {
                path
            } else {
                if !(1..=100).contains(&ink.opacity) {
                    return Err(PdfError::Unsupported(STRUCTURE));
                }
                // CA аннотации сохраняет параметр для редакторов. Для печати и
                // сведения пометок непрозрачность нужна и в потоке внешнего вида.
                let alpha = format!("{:.2}", f32::from(ink.opacity) / 100.);
                entries.set("CA", alpha.as_str());
                resources =
                    format!("<</ExtGState<</G<</Type/ExtGState/CA {alpha}/ca {alpha}>>>>>>");
                format!("/G gs {path}")
            }
        }
        AnnotationKind::TextBox => {
            let Body::Text(text) = &annotation.body else {
                return Err(PdfError::Unsupported(STRUCTURE));
            };
            entries.set("Subtype", "/FreeText");
            resources = sheet.text_font.resources();
            sheet
                .text_font
                .draw(&paper, annotation, text, &color, &mut entries)?
        }
        AnnotationKind::Highlight => {
            let quad: Vec<String> = points
                .iter()
                .map(|point| format!("{:.3} {:.3}", point.x, point.y))
                .collect();
            entries.set("Subtype", "/Highlight");
            entries.set("QuadPoints", format!("[{}]", quad.join(" ")));
            // Умножение оставляет текст под выделением читаемым.
            resources = "<</ExtGState<</G<</Type/ExtGState/BM/Multiply>>>>>>".into();
            format!("/G gs {color} rg {x0:.3} {y0:.3} {width:.3} {height:.3} re f")
        }
        AnnotationKind::Note => {
            entries.set("Subtype", "/Text");
            entries.set("Name", "/Comment");
            let line = |share: f64| {
                let y = y0 + height * share;
                let (from, to) = (x0 + width * 0.2, x1 - width * 0.2);
                format!("{from:.3} {y:.3} m {to:.3} {y:.3} l S ")
            };
            format!(
                "{color} rg 0.2 G 1 w {:.3} {:.3} {:.3} {:.3} re B {}{}{}",
                x0 + 0.5,
                y0 + 0.5,
                (width - 1.0).max(0.0),
                (height - 1.0).max(0.0),
                line(0.3),
                line(0.5),
                line(0.7)
            )
        }
        AnnotationKind::Stamp => {
            let Body::Picture(shown) = &annotation.body else {
                return Err(PdfError::Unsupported(STRUCTURE));
            };
            let image = picture::write(shown, update)?;
            resources = format!("<</XObject<</I {image}>>>>");
            entries.set("Subtype", "/Stamp");
            entries.set("Name", "/Image");
            let place = picture::place(shown, points).as_coeffs();
            let place = place.map(|value| format!("{value:.3}")).join(" ");
            format!("q {place} cm /I Do Q")
        }
        AnnotationKind::Redaction => {
            entries.set("Subtype", "/Redact");
            // Цвет, которым место закроется после удаления.
            entries.set("IC", "[0 0 0]");
            resources = "<</ExtGState<</G<</Type/ExtGState/ca 0.25>>>>>>".into();
            format!(
                "/G gs {color} rg {color} RG 1.5 w {:.3} {:.3} {:.3} {:.3} re B",
                x0 + 0.75,
                y0 + 0.75,
                (width - 1.5).max(0.0),
                (height - 1.5).max(0.0)
            )
        }
        AnnotationKind::Rectangle | AnnotationKind::Other => {
            entries.set("Subtype", "/Square");
            entries.set("BS", "<</W 2>>");
            format!(
                "{color} RG 2 w {:.3} {:.3} {:.3} {:.3} re S",
                x0 + 1.0,
                y0 + 1.0,
                (width - 2.0).max(0.0),
                (height - 2.0).max(0.0)
            )
        }
    };
    let mut form = Entries::default();
    form.set("Type", "/XObject");
    form.set("Subtype", "/Form");
    form.set("BBox", rect.as_str());
    form.set("Resources", resources);
    let look = update.add_stream(form, look.as_bytes());

    entries.set("Rect", rect);
    entries.set("P", sheet.link);
    if annotation.kind == AnnotationKind::TextBox {
        // Для надписи ключ C означал бы заливку, цвет букв хранит DA.
        entries.set("NM", text_string(&format!("{OWN_TEXT}{look}")));
        if let Body::Text(text) = &annotation.body
            && let Some(number) = text.page_number
        {
            entries.set("RustOfficePageNumber", text_string(&number.to_string()));
        }
    } else {
        if annotation.kind == AnnotationKind::Ink {
            entries.set("NM", text_string(&format!("{}{look}", look::OWN_INK)));
        }
        entries.set("C", format!("[{color}]"));
    }
    entries.set("F", "4");
    entries.set("Contents", text_string(&annotation.contents));
    if !annotation.author.is_empty() {
        entries.set("T", text_string(&annotation.author));
    }
    entries.set("AP", format!("<</N {look}>>"));
    Ok(update.add(entries.to_bytes()))
}
