//! Применение отметок к удалению: содержимое под ними исчезает из файла.
//!
//! Проход работает с уже записанной копией, поэтому видит страницы такими,
//! какими их откроет другая программа.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::{
    Array, Dict, MaybeRef, Name, Object, Rect as Sides, Stream,
};
use hayro_interpret::hayro_syntax::page::Page as Source;
use hayro_interpret::kurbo::{Affine, Point, Rect};
use ro_i18n::Phrase;

use super::catalog::Catalog;
use super::copier::links;
use super::{STRUCTURE, compact, list, ocr, set_list, start};
use crate::PdfError;
use crate::content::{self, Area, Obstacle};
use crate::read::annotations::rgb;
use crate::read::geometry::to_page;
use crate::syntax::{Entries, ObjectId, operators, plain_name};

/// Вложенность рисунков, в которых ищутся общие изображения.
const MAX_DEPTH: usize = 12;
const MAX_LEVELS: usize = 64;

/// Буквы страницы, которые остаются: их сверяют после записи.
type Letters = BTreeMap<String, usize>;

/// Убирает содержимое под отметками и сами отметки. `None` — отметок нет.
pub(crate) fn redact(bytes: &[u8], whiteout: bool) -> Result<Option<Vec<u8>>, PdfError> {
    let unsupported = || PdfError::Unsupported(STRUCTURE);
    let data: Arc<[u8]> = bytes.into();
    let pdf = Pdf::new(Arc::new(data)).map_err(|_| PdfError::malformed("invalid structure"))?;
    let pages = pdf.pages();
    let mut areas: Vec<Vec<Area>> = pages.iter().map(areas).collect();
    if whiteout {
        for area in areas.iter_mut().flatten() {
            area.color = [255; 3];
        }
    }
    if areas.iter().all(Vec::is_empty) {
        return Ok(None);
    }
    let (mut update, trailer) = start(bytes, &pdf)?;
    let mut leaving = HashSet::new();
    let mut forbidden = HashSet::new();
    let (mut before, mut after) = (HashSet::new(), HashSet::new());
    let mut left: Vec<Option<Letters>> = Vec::with_capacity(areas.len());
    for (index, (page, areas)) in pages.iter().zip(&areas).enumerate() {
        let raw = page.raw();
        if areas.is_empty() {
            left.push(None);
            let resources = ocr::resources(raw);
            let content = page.page_stream().unwrap_or_default();
            shown(&resources, content, &mut after, 0);
            looks(page, &HashSet::new(), &mut after);
            continue;
        }
        let known = ocr::resources(raw);
        let mut own = content::unfolded(&known).ok_or_else(unsupported)?;
        if let Some(plain) = content::plain_properties(&known) {
            own.set("Properties", plain.to_bytes());
        }
        let erased = content::redact(page, known, areas, index, &mut update)?;
        ocr::refresh(page, &mut own, erased.ocr, &mut forbidden, &mut update).ok_or_else(|| {
            PdfError::Unsupported(Phrase::new(
                "невозможно безопасно обновить таблицу распознанных символов",
                "cannot safely rebuild the recognized character map",
            ))
        })?;
        left.push(Some(erased.letters));
        before.extend(erased.before);
        after.extend(erased.after);

        let (annotations, gone) = annotations(page, areas, index)?;
        looks(page, &gone, &mut after);
        leaving.extend(gone);
        let mut entries = Entries::parse(raw.data()).ok_or_else(unsupported)?;
        // Миниатюра, данные других программ и связь со структурой тоже хранят
        // прежний вид страницы.
        for key in ["Thumb", "PieceInfo", "Metadata", "B", "StructParents"] {
            entries.remove(key);
        }
        set_list(&mut entries, "Annots", &annotations);
        erased
            .changed
            .added
            .write(&mut own)
            .ok_or_else(unsupported)?;
        entries.set("Resources", own.to_bytes());
        let link = update.add_stream(Entries::default(), &erased.changed.content);
        entries.set("Contents", link);
        let id = raw.obj_id().ok_or_else(unsupported)?;
        let generation = u16::try_from(id.gen_number).map_err(|_| unsupported())?;
        update.replace((id.obj_number, generation), entries.to_bytes());
    }
    // Изображение, которого больше нет ни на одной странице, не должно
    // остаться и там, где на него только ссылаются.
    leaving.extend(before.difference(&after).copied());
    let mut catalog = Catalog::open(&pdf)?;
    // Структура для программ чтения с экрана повторяет текст страниц.
    for key in ["StructTreeRoot", "MarkInfo", "PieceInfo"] {
        catalog.remove(key);
    }
    catalog.write(&mut update);
    let bytes = update.append(bytes, &trailer);
    let bytes = compact::without_maps(&bytes, &leaving, &forbidden)?;
    verify(&bytes, &areas, &left)?;
    Ok(Some(bytes))
}

/// Читает готовый файл заново: под отметками букв нет, остальные на месте.
fn verify(bytes: &[u8], areas: &[Vec<Area>], left: &[Option<Letters>]) -> Result<(), PdfError> {
    let data: Arc<[u8]> = bytes.into();
    let pdf = Pdf::new(Arc::new(data)).map_err(|_| PdfError::malformed("invalid structure"))?;
    let pages = pdf.pages();
    if pages.len() != areas.len() {
        return Err(PdfError::Verification { page: pages.len() });
    }
    for (index, (page, (areas, left))) in pages.iter().zip(areas.iter().zip(left)).enumerate() {
        let Some(left) = left else { continue };
        let resources = ocr::resources(page.raw());
        if content::left(page, resources, areas).as_ref() != Some(left) {
            return Err(PdfError::Verification { page: index });
        }
    }
    Ok(())
}

fn subtype(dict: &Dict<'_>) -> String {
    let name = dict.get::<Name<'_>>("Subtype");
    name.map(|name| name.as_str().to_owned())
        .unwrap_or_default()
}

/// Пометки страницы: ссылка на объект и словарь.
fn marks<'a>(page: &Source<'a>) -> Vec<(Option<ObjectId>, Vec<u8>, Option<Dict<'a>>)> {
    let Some(known) = page.raw().get::<Array<'a>>("Annots") else {
        return Vec::new();
    };
    let written = list(page.raw(), "Annots");
    let dicts = known.iter::<Object<'a>>().map(Object::into_dict);
    let ids = known.raw_iter().map(|raw| match raw {
        MaybeRef::Ref(id) => Some((id.obj_number, id.gen_number)),
        MaybeRef::NotRef(_) => None,
    });
    let parts = ids.zip(written).zip(dicts);
    parts.map(|((id, raw), dict)| (id, raw, dict)).collect()
}

/// Рамка пометки на странице.
fn frame(place: Affine, dict: &Dict<'_>) -> Rect {
    let rect = dict.get::<Sides>("Rect").unwrap_or(Sides::ZERO);
    place.transform_rect_bbox(Rect::new(rect.x0, rect.y0, rect.x1, rect.y1))
}

/// Отмеченные области страницы. Одна отметка может состоять из нескольких.
fn areas(page: &Source<'_>) -> Vec<Area> {
    let place = to_page(page);
    let mut output = Vec::new();
    for (_, _, dict) in marks(page) {
        let Some(dict) = dict.filter(|dict| subtype(dict) == "Redact") else {
            continue;
        };
        let numbers = |key: &str| -> Vec<f32> {
            let list = dict.get::<Array<'_>>(key);
            list.map(|list| list.iter::<f32>().collect())
                .unwrap_or_default()
        };
        let color = rgb(&numbers("IC")).unwrap_or([0; 3]);
        let quads = numbers("QuadPoints");
        let quads = quads.as_chunks::<8>().0.iter().map(|quad| {
            let points = quad.as_chunks::<2>().0.iter();
            let points = points.map(|[x, y]| place * Point::new(f64::from(*x), f64::from(*y)));
            let rects = points.map(|point| Rect::from_points(point, point));
            rects
                .reduce(|all, rect| all.union(rect))
                .unwrap_or_default()
        });
        let mut rects: Vec<Rect> = quads.collect();
        if rects.is_empty() {
            rects.push(frame(place, &dict));
        }
        let rects = rects.into_iter().filter(|rect| rect.area() > 0.0);
        output.extend(rects.map(|rect| Area { rect, color }));
    }
    output
}

/// Записи списка `Annots`, которые остаются, и объекты, которые уходят.
type Kept = (Vec<Vec<u8>>, HashSet<ObjectId>);

fn annotations(page: &Source<'_>, areas: &[Area], index: usize) -> Result<Kept, PdfError> {
    let place = to_page(page);
    let (mut kept, mut gone) = (Vec::new(), HashSet::new());
    let mut popups = Vec::new();
    for (id, raw, dict) in marks(page) {
        let Some(dict) = dict else { continue };
        let own = frame(place, &dict);
        let is_under = areas.iter().any(|area| {
            let shared = own.intersect(area.rect);
            shared.width() > 0.5 && shared.height() > 0.5
        });
        let is_leaving = match subtype(&dict).as_str() {
            "Redact" => true,
            "Widget" if is_under && has_value(&dict) => {
                return Err(PdfError::Content {
                    what: (index + 1).to_string(),
                    obstacle: Obstacle::Reason(Phrase::new(
                        "под отметкой стоит заполненное поле формы, сначала очистите его",
                        "there is a filled form field under the mark, clear it first",
                    )),
                });
            }
            "Widget" | "Popup" => false,
            _ => is_under,
        };
        if !is_leaving {
            kept.push((id, raw));
            continue;
        }
        gone.extend(id);
        if let Some(popup) = dict.get_ref("Popup") {
            popups.push((popup.obj_number, popup.gen_number));
        }
    }
    gone.extend(popups);
    let kept = kept.into_iter();
    let kept = kept.filter(|(id, _)| id.is_none_or(|id| !gone.contains(&id)));
    Ok((kept.map(|(_, raw)| raw).collect(), gone))
}

/// Есть ли у поля значение. Оно может стоять на уровень выше.
fn has_value(widget: &Dict<'_>) -> bool {
    let mut node = Some(widget.clone());
    for _ in 0..MAX_LEVELS {
        let Some(current) = node else { return false };
        if let Some(value) = content::raw(&current, "V") {
            return !matches!(value.as_slice(), b"()" | b"<>" | b"null" | b"/Off" | b"[]");
        }
        node = current.get::<Dict<'_>>("Parent");
    }
    true
}

/// Изображения и рисунки, которые показывает содержимое.
fn shown(resources: &Dict<'_>, content: &[u8], output: &mut HashSet<ObjectId>, depth: usize) {
    let objects = resources.get::<Dict<'_>>("XObject").unwrap_or_default();
    let shown = operators(content);
    for operator in shown.iter().filter(|one| one.name(content) == b"Do") {
        let Some(name) = operator
            .operands(content)
            .first()
            .map(|name| plain_name(name))
        else {
            continue;
        };
        let Some(id) = objects.get_ref(&name) else {
            continue;
        };
        if !output.insert((id.obj_number, id.gen_number)) || depth >= MAX_DEPTH {
            continue;
        }
        if let Some(stream) = objects.get::<Stream<'_>>(&name) {
            nested(&stream, resources, output, depth + 1);
        }
    }
}

fn nested(stream: &Stream<'_>, outer: &Dict<'_>, output: &mut HashSet<ObjectId>, depth: usize) {
    if !stream.dict().contains_key("BBox") {
        return;
    }
    let own = stream.dict().get::<Dict<'_>>("Resources");
    if let Ok(content) = stream.decoded_data() {
        shown(own.as_ref().unwrap_or(outer), &content, output, depth);
    }
}

/// То же для видов пометок, которые остаются.
fn looks(page: &Source<'_>, gone: &HashSet<ObjectId>, output: &mut HashSet<ObjectId>) {
    for (id, _, dict) in marks(page) {
        let looks = dict.and_then(|dict| dict.get::<Dict<'_>>("AP"));
        let Some(looks) = looks.filter(|_| id.is_none_or(|id| !gone.contains(&id))) else {
            continue;
        };
        let empty = Dict::empty();
        for key in ["N", "D", "R"] {
            let ids = content::raw(&looks, key).unwrap_or_default();
            output.extend(links(&[ids]));
            if let Some(stream) = looks.get::<Stream<'_>>(key) {
                nested(&stream, &empty, output, 0);
            } else if let Some(states) = looks.get::<Dict<'_>>(key) {
                for state in states.keys() {
                    if let Some(stream) = states.get::<Stream<'_>>(state.as_ref()) {
                        nested(&stream, &empty, output, 0);
                    }
                }
            }
        }
    }
}
