//! Заполненные поля: значение и новый вид каждого места на странице.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::hayro_syntax::object::{
    Array, Dict, Name, Object, ObjectIdentifier, String as Text,
};
use ro_pdf::{Document, Field, FieldKind, Widget};

use super::STRUCTURE;
use super::catalog::Catalog;
use super::field_look::{Border, Row, Shown, Style, draw, first_row};
use super::look::Paper;
use super::page::transform;
use crate::PdfError;
use crate::read::{field_text, flag, name_text, text_style, to_rgb};
use crate::syntax::{Entries, Update, name, reference, text_string};

const MAX_LEVELS: usize = 64;

type Id = (u32, u16);

struct Writer<'a> {
    pdf: &'a Pdf,
    /// Поле и его место часто записаны одним объектом.
    objects: BTreeMap<Id, Entries>,
}

pub(super) fn is_changed(origin: &Document, document: &Document) -> bool {
    origin.fields != document.fields
}

pub(super) fn write(
    pdf: &Pdf,
    origin: &Document,
    fields: &[Field],
    update: &mut Update,
) -> Result<(), PdfError> {
    let unsupported = || PdfError::Unsupported(STRUCTURE);
    let changed: Vec<&Field> = fields
        .iter()
        .filter(|field| origin.field(field.id).is_none_or(|known| known != *field))
        .collect();
    if changed.is_empty() {
        return Ok(());
    }
    let mut writer = Writer {
        pdf,
        objects: BTreeMap::new(),
    };
    for field in &changed {
        writer.value(field)?;
    }
    for (index, page) in origin.pages.iter().enumerate() {
        for widget in &page.widgets {
            let known = changed.binary_search_by_key(&widget.field, |field| field.id);
            let Ok(at) = known else { continue };
            let source = pdf.pages().get(index).ok_or_else(unsupported)?;
            let paper = Paper::new(transform(Some(source), page, 0));
            writer.place(changed[at], widget, &paper, update)?;
        }
    }
    for (id, entries) in writer.objects {
        update.replace(id, entries.to_bytes());
    }
    Ok(())
}

/// С `NeedAppearances` просмотрщик рисует поля сам шрифтом формы. Букв, которых
/// в этом шрифте нет, не видно, хотя рисунок поля готов. Флаг снимается, если
/// рисунки есть у всех полей со значением.
pub(super) fn keep_looks(pdf: &Pdf, catalog: &mut Catalog<'_>, update: &mut Update) {
    let Some(raw) = catalog.get("AcroForm") else {
        return;
    };
    let own = reference(raw);
    let entries = match own {
        Some((number, generation)) => {
            let id = ObjectIdentifier::new(number, generation);
            let form = pdf.xref().get::<Dict<'_>>(id);
            form.and_then(|form| Entries::parse(form.data()))
        }
        None => Entries::parse(raw),
    };
    let Some(mut entries) = entries else { return };
    if entries.get("NeedAppearances") != Some(b"true") || !has_all_looks(pdf, update) {
        return;
    }
    entries.set("NeedAppearances", "false");
    match own {
        Some((number, generation)) => {
            let Ok(generation) = u16::try_from(generation) else {
                return;
            };
            update.replace((number, generation), entries.to_bytes());
        }
        None => catalog.set("AcroForm", entries.to_bytes()),
    }
}

fn has_all_looks(pdf: &Pdf, update: &Update) -> bool {
    let pages = pdf.pages().iter();
    let marks = pages.filter_map(|page| page.raw().get::<Array<'_>>("Annots"));
    let mut marks = marks.flat_map(|list| list.iter::<Dict<'_>>().collect::<Vec<_>>());
    marks.all(|mark| {
        let kind = mark.get::<Name<'_>>("Subtype");
        if kind.is_none_or(|kind| kind.as_str() != "Widget") {
            return true;
        }
        let has_look = |look: Dict<'_>| look.get::<Object<'_>>("N").is_some();
        let is_written = mark
            .obj_id()
            .is_some_and(|id| update.replaces(id.obj_number));
        is_written || mark.get::<Dict<'_>>("AP").is_some_and(has_look) || is_empty(&mark)
    })
}

/// У поля нет значения, поэтому рисовать в нём нечего.
fn is_empty(mark: &Dict<'_>) -> bool {
    match inherited(mark, "V") {
        None | Some(Object::Null(_)) => true,
        Some(Object::String(text)) => field_text(text.as_bytes()).is_empty(),
        Some(Object::Name(name)) => name.as_str() == "Off",
        Some(_) => false,
    }
}

impl<'a> Writer<'a> {
    fn dict(&self, id: Id) -> Result<Dict<'a>, PdfError> {
        let id = ObjectIdentifier::new(id.0, i32::from(id.1));
        let found = self.pdf.xref().get::<Dict<'a>>(id);
        found.ok_or(PdfError::Unsupported(STRUCTURE))
    }

    fn entries(&mut self, id: Id) -> Result<&mut Entries, PdfError> {
        let dict = self.dict(id)?;
        match self.objects.entry(id) {
            Entry::Occupied(known) => Ok(known.into_mut()),
            Entry::Vacant(slot) => {
                let entries = Entries::parse(dict.data());
                Ok(slot.insert(entries.ok_or(PdfError::Unsupported(STRUCTURE))?))
            }
        }
    }

    fn value(&mut self, field: &Field) -> Result<(), PdfError> {
        let id = field.origin.ok_or(PdfError::Unsupported(STRUCTURE))?;
        let texts: Vec<String> = field.value.iter().map(|part| text_string(part)).collect();
        let value = match field.kind {
            FieldKind::Check | FieldKind::Radio { .. } => {
                let state = field.value.first();
                let raw = state.and_then(|state| self.raw_state(field, state));
                raw.unwrap_or_else(|| "/Off".to_owned())
            }
            _ => match texts.as_slice() {
                // Пустая строка закрывает значение, унаследованное от группы.
                [] => "()".to_owned(),
                [one] => one.clone(),
                many => format!("[{}]", many.join(" ")),
            },
        };
        let entries = self.entries(id)?;
        entries.set("V", value);
        // Форматированная копия и номера вариантов больше не соответствуют
        // значению.
        entries.remove("RV");
        entries.remove("I");
        if matches!(field.kind, FieldKind::Choice { .. }) {
            let place = |value: &String| field.options.iter().position(|one| one.value == *value);
            let known: Option<Vec<usize>> = field.value.iter().map(place).collect();
            if let Some(known) = known.filter(|known| !known.is_empty()) {
                let known: Vec<String> = known.iter().map(usize::to_string).collect();
                entries.set("I", format!("[{}]", known.join(" ")));
            }
        }
        Ok(())
    }

    /// Имя состояния теми же байтами, что и в рисунках кнопки.
    fn raw_state(&self, field: &Field, state: &str) -> Option<String> {
        let own = self.dict(field.origin?).ok()?;
        let kids = own.get::<Array<'a>>("Kids");
        let kids = kids.map(|list| list.iter::<Dict<'a>>().collect::<Vec<_>>());
        let widgets = kids.unwrap_or_default().into_iter().chain([own]);
        widgets
            .into_iter()
            .find_map(|widget| known_state(&widget, state))
    }

    fn place(
        &mut self,
        field: &Field,
        widget: &Widget,
        paper: &Paper,
        update: &mut Update,
    ) -> Result<(), PdfError> {
        let id = widget.origin.ok_or(PdfError::Unsupported(STRUCTURE))?;
        let dict = self.dict(id)?;
        if matches!(field.kind, FieldKind::Check | FieldKind::Radio { .. }) {
            let is_on = field.is_on(widget.state.as_deref());
            let state = widget.state.as_deref().filter(|_| is_on);
            let state = state.and_then(|state| known_state(&dict, state));
            let state = state.unwrap_or_else(|| "/Off".to_owned());
            self.entries(id)?.set("AS", state);
            return Ok(());
        }
        let style = self.style(&dict, paper);
        let text = field.text();
        let shown = match field.kind {
            FieldKind::Text {
                is_multiline,
                limit,
            } => {
                let is_comb = style.flags & flag::COMB != 0 && !is_multiline;
                match limit.filter(|limit| is_comb && *limit > 0) {
                    Some(limit) => Shown::Comb(&text, limit),
                    None if is_multiline => Shown::Paragraph(&text),
                    None => Shown::Line(&text),
                }
            }
            FieldKind::Choice { is_list: true, .. } => {
                let rows = field.options.iter().map(|option| Row {
                    text: &option.label,
                    is_chosen: field.value.contains(&option.value),
                });
                let rows: Vec<Row<'_>> = rows.collect();
                let top = inherited(&dict, "TI").and_then(Object::into_i32);
                let top = top.and_then(|top| usize::try_from(top).ok()).unwrap_or(0);
                let top = first_row(&widget.rect, widget.turns, &style, &rows, top);
                if let Some(owner) = field.origin {
                    self.entries(owner)?.set("TI", top.to_string());
                }
                Shown::List(rows, top)
            }
            _ => Shown::Line(&text),
        };
        let content = draw(paper, &widget.rect, widget.turns, &style, &shown);
        let mut form = Entries::default();
        form.set("Type", "/XObject");
        form.set("Subtype", "/Form");
        form.set("BBox", paper.frame(&widget.rect));
        form.set("Resources", "<<>>");
        let look = update.add_stream(form, content.as_bytes());
        // Рисунки при наведении и нажатии заданы автором формы. У нескольких
        // полей может быть один словарь AP, поэтому меняем локальную копию.
        let mut appearances = match dict.get::<Dict<'_>>("AP") {
            Some(existing) => {
                Entries::parse(existing.data()).ok_or(PdfError::Unsupported(STRUCTURE))?
            }
            None => Entries::default(),
        };
        appearances.set("N", look);
        let entries = self.entries(id)?;
        entries.set("AP", appearances.to_bytes());
        Ok(())
    }

    fn style(&self, dict: &Dict<'a>, paper: &Paper) -> Style {
        let form = self.pdf.xref().get::<Dict<'a>>(self.pdf.xref().root_id());
        let form = form.and_then(|root| root.get::<Dict<'a>>("AcroForm"));
        let form = form.unwrap_or_default();
        let letters = inherited(dict, "DA").and_then(Object::into_string);
        let letters = letters.or_else(|| form.get::<Text<'a>>("DA"));
        let letters = letters.map_or_else(String::new, |text| field_text(text.as_bytes()));
        let (color, size) = text_style(&letters);
        let unit = paper.unit() as f32;
        let look = dict.get::<Dict<'a>>("MK").unwrap_or_default();
        let paint = |key: &str| {
            let parts = look.get::<Array<'a>>(key)?;
            to_rgb(&parts.iter::<f32>().take(4).collect::<Vec<_>>())
        };
        let line = dict.get::<Dict<'a>>("BS").unwrap_or_default();
        let kind = line.get::<Name<'a>>("S");
        let width = line.get::<f32>("W").or_else(|| {
            let old = dict.get::<Array<'a>>("Border")?;
            old.iter::<f32>().nth(2)
        });
        let width = width.unwrap_or(1.0).clamp(0.0, 20.0) / unit;
        let number = |key: &str| inherited(dict, key).and_then(Object::into_i32);
        Style {
            color,
            size: size.map(|size| size / unit),
            align: number("Q").or_else(|| form.get("Q")).unwrap_or(0),
            flags: number("Ff").unwrap_or(0),
            fill: paint("BG"),
            border: paint("BC").filter(|_| width > 0.0).map(|color| Border {
                color,
                width,
                is_dashed: kind.as_ref().is_some_and(|kind| kind.as_str() == "D"),
                is_under: kind.as_ref().is_some_and(|kind| kind.as_str() == "U"),
            }),
        }
    }
}

/// Состояние кнопки именем из файла.
fn known_state(widget: &Dict<'_>, state: &str) -> Option<String> {
    let looks = widget.get::<Dict<'_>>("AP")?;
    let states = looks.get::<Dict<'_>>("N")?;
    let known = states.keys().find(|known| name_text(known) == state)?;
    Some(name(known.as_ref()))
}

/// Свойство поля или ближайшей группы, у которой оно есть.
fn inherited<'a>(dict: &Dict<'a>, key: &str) -> Option<Object<'a>> {
    let mut node = dict.clone();
    for _ in 0..MAX_LEVELS {
        if let Some(value) = node.get::<Object<'a>>(key) {
            return Some(value);
        }
        node = node.get::<Dict<'a>>("Parent")?;
    }
    None
}
