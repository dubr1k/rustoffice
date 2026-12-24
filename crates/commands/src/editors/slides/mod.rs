//! Фигуры PPTX. Адрес — `s256`, `s256/o3`, `s256/title` или `#2` по порядку.
//! Образцы и макеты — `master1` и `layout3`, фигуры на них — `layout3/o2`.

use std::ops::Range;

use ro_documents::DocumentKind;
use ro_i18n::{Language, Phrase};
use ro_slides::figures::FigureChange;
use ro_slides::{
    Align, Bullet, Frame, Placeholder, Presentation, Shape, ShapeKind, Slide, TextPlace, TextSpan,
};
use serde_json::{Map, json};

use super::look::{self, emu, points};
use super::{choose, message, occurrences, on_off, unsuitable};
use crate::scratch::Scratch;
use crate::surface::Surface;
use crate::{
    Change, CommandError, Edit, Formatting, Item, ListStyle, Overview, ShapeEffects, TextAlign,
};
use address::{Spot, shape, slide, spot};

mod address;
mod charts;
mod comments;
mod depth;
mod diagrams;
mod group;
mod motion;
mod objects;
mod pages;
mod sections;
mod shows;

/// Поворот хранится в шестидесятитысячных долях градуса.
const DEGREE: f64 = 60_000.0;

fn kind_name(shape: &Shape) -> &'static str {
    match shape.kind {
        ShapeKind::Diagram => "diagram",
        ShapeKind::Figure => match shape.geometry.name() {
            Some("rect") => "rectangle",
            Some("roundRect") => "round_rectangle",
            Some("ellipse") => "ellipse",
            _ => "shape",
        },
        ShapeKind::Line => "line",
        ShapeKind::Picture => "picture",
        ShapeKind::Chart => "chart",
        ShapeKind::Table => "table",
        ShapeKind::Group => "group",
        ShapeKind::Unknown => "unknown",
    }
}

fn placeholder_name(kind: Placeholder) -> &'static str {
    match kind {
        Placeholder::Title => "title",
        Placeholder::Subtitle => "subtitle",
        Placeholder::Body => "body",
        Placeholder::Footer => "footer",
        Placeholder::Date => "date",
        Placeholder::SlideNumber => "slide_number",
        Placeholder::Other => "other",
    }
}

fn describe_shape(slide: &Slide, shape: &Shape) -> Item {
    let frame = shape.frame;
    let table = shape.table.as_ref().map(|table| json!(table.plain()));
    let chart = shape.chart.as_ref().map(|chart| {
        let series = chart.series.iter().map(
            |series| json!({"formula": series.values.formula, "values": series.values.points}),
        );
        json!(series.collect::<Vec<_>>())
    });
    Item::new(
        format!("{}/{}", slide.id, shape.id),
        kind_name(shape),
        shape.plain_text(),
    )
    .with("name", shape.name.clone())
    .maybe("placeholder", shape.placeholder().map(placeholder_name))
    .with(
        "frame",
        json!([
            points(frame.x),
            points(frame.y),
            points(frame.width),
            points(frame.height)
        ]),
    )
    .maybe(
        "geometry",
        (kind_name(shape) == "shape")
            .then(|| shape.geometry.name())
            .flatten()
            .map(str::to_owned),
    )
    .maybe("diagram", shape.diagram.as_deref().map(diagrams::kind))
    .maybe(
        "description",
        (!shape.description.is_empty()).then(|| shape.description.clone()),
    )
    .maybe(
        "editable",
        (shape.text.is_none() && shape.table.is_none() && shape.diagram.is_none()).then_some(false),
    )
    .maybe("shape_effects", look::effects_value(&shape.look))
    .maybe(
        "image_crop",
        (shape.crop != Default::default()).then(|| crop_percent(shape)),
    )
    .maybe(
        "image_correction",
        (shape.tone.correction != Default::default()).then(|| shape.tone.correction.percent()),
    )
    .maybe("table", table)
    .maybe("series", chart)
    .maybe(
        "chart",
        shape.chart.as_ref().map(super::chart_data::describe),
    )
    .maybe(
        "media",
        shape.track.as_ref().map(|track| {
            let kind = if track.is_video { "video" } else { "audio" };
            let mut own = json!({"kind": kind, "external": track.is_external});
            if track.is_narration {
                own["narration"] = true.into();
            }
            own
        }),
    )
}

fn describe_slide(deck: &Presentation, index: usize, slide: &Slide) -> Item {
    Item::new(slide.id.to_string(), "slide", slide.title())
        .with("number", index + 1)
        .maybe("section", sections::of_slide(deck, index))
        .with("layout", deck.layout_name(slide).to_owned())
        .with("shapes", slide.shapes.len())
        .maybe(
            "notes",
            (!slide.notes.is_empty()).then(|| slide.notes.clone()),
        )
        .maybe("comments", comments::value(slide))
        .maybe("hidden", slide.hidden.then_some(true))
        .maybe(
            "animation_steps",
            Some(slide.animation_steps()).filter(|steps| *steps > 0),
        )
        .maybe("effects", motion::effects_value(deck, slide))
        .maybe("transition", motion::transition_value(slide))
}

fn visit_slide(
    deck: &Presentation,
    index: usize,
    slide: &Slide,
    sink: &mut dyn FnMut(Item) -> bool,
) -> bool {
    sink(describe_slide(deck, index, slide))
        && slide
            .shapes
            .iter()
            .all(|shape| sink(describe_shape(slide, shape)))
}

enum Part {
    Section(usize),
    Slide(usize),
    Show(u32),
}

/// Слайды по порядку. Перед первым слайдом секции стоит она сама, после всех —
/// произвольные показы.
fn parts(deck: &Presentation) -> impl Iterator<Item = Part> {
    let sections = (0..deck.sections.len()).flat_map(|index| {
        let slides = deck.section_range(index).unwrap_or_default();
        std::iter::once(Part::Section(index)).chain(slides.map(Part::Slide))
    });
    let whole = match deck.sections.is_empty() {
        true => 0..deck.slides.len(),
        false => 0..0,
    };
    let shows = deck.custom_shows.iter().map(|show| Part::Show(show.id));
    sections.chain(whole.map(Part::Slide)).chain(shows)
}

impl Surface for Presentation {
    fn program(&self) -> Option<ro_macros::Program> {
        Some(ro_macros::Program::PowerPoint)
    }

    fn project(&self) -> Option<&std::sync::Arc<ro_macros::Project>> {
        self.macros.as_ref()
    }

    fn set_project(
        &self,
        project: Option<std::sync::Arc<ro_macros::Project>>,
    ) -> Option<Self::Operation> {
        Some(ro_slides::Operation::SetMacros(project))
    }

    fn visit(&self, _: Language, sink: &mut dyn FnMut(Item) -> bool) {
        let _ = parts(self).all(|part| match part {
            Part::Section(index) => sink(sections::describe(self, index)),
            Part::Slide(index) => visit_slide(self, index, &self.slides[index], sink),
            Part::Show(id) => shows::describe(self, id).is_none_or(&mut *sink),
        });
    }

    fn select(
        &self,
        at: &str,
        _: Language,
        sink: &mut dyn FnMut(Item) -> bool,
    ) -> Result<(), CommandError> {
        let unknown = |_| CommandError::unknown_address(at);
        if let Ok(Spot::Comment(id, comment)) = spot(self, at) {
            let slide = self.slide(id).map_err(unknown)?;
            sink(
                comments::describe(slide, comment)
                    .ok_or_else(|| CommandError::unknown_address(at))?,
            );
            return Ok(());
        }
        if at.contains('/') {
            let (slide, shape) = shape(self, at)?;
            let slide = self.slide(slide).map_err(unknown)?;
            sink(describe_shape(slide, slide.shape(shape).map_err(unknown)?));
            return Ok(());
        }
        if let Some(index) = sections::find(self, at) {
            sink(sections::describe(self, index));
            return Ok(());
        }
        if let Some(show) = shows::find(self, at).and_then(|id| shows::describe(self, id)) {
            sink(show);
            return Ok(());
        }
        if at == "layouts" {
            let _ = self
                .pages()
                .into_iter()
                .all(|page| sink(pages::describe(self, page)));
            return Ok(());
        }
        let id = slide(self, at)?;
        if id.is_page() {
            let page = self.slide(id).map_err(unknown)?;
            let _ = sink(pages::describe(self, id))
                && page
                    .shapes
                    .iter()
                    .all(|shape| sink(describe_shape(page, shape)));
            return Ok(());
        }
        let index = self.index_of(id).map_err(unknown)?;
        visit_slide(self, index, &self.slides[index], sink);
        Ok(())
    }

    fn selected(&self, selection: &ro_slides::Selection) -> Vec<String> {
        if self.slide(selection.slide).is_err() {
            return Vec::new();
        }
        vec![match selection.shape {
            Some(shape) => format!("{}/{shape}", selection.slide),
            None => selection.slide.to_string(),
        }]
    }

    fn place(&self, at: &str) -> Option<ro_slides::Selection> {
        Some(match spot(self, at).ok()? {
            Spot::Slide(slide) | Spot::Comment(slide, _) => ro_slides::Selection::slide(slide),
            Spot::Shape(slide, shape)
            | Spot::Row(slide, shape, _)
            | Spot::Column(slide, shape, _) => TextPlace::new(slide, shape).selection(None),
            Spot::Cell(place) => place.selection(None),
        })
    }

    fn covers(&self, scope: &str, edit: &Edit) -> bool {
        match edit {
            Edit::SetText { at, .. }
            | Edit::Format(Formatting { at, .. })
            | Edit::ReplacePicture { at, .. }
            | Edit::SetFrame { at, .. }
            | Edit::SetLook { at, .. }
            | Edit::SetShapeEffects(ShapeEffects { at, .. })
            | Edit::ReplaceText { at: Some(at), .. } => is_inside(self, scope, at),
            Edit::SetChart(fields) => is_inside(self, scope, &fields.at),
            // Новый слайд и заметки относятся к слайду целиком, а не к фигуре.
            Edit::AddSlide {
                after: Some(at), ..
            }
            | Edit::SetNotes { at, .. } => {
                let known = slide(self, scope);
                known.is_ok() && known == slide(self, at)
            }
            _ => false,
        }
    }

    fn overview(&self, _: Language) -> Overview {
        let mut counts = Map::new();
        counts.insert("slides".into(), self.slides.len().into());
        let shapes: usize = self.slides.iter().map(|slide| slide.shapes.len()).sum();
        counts.insert("shapes".into(), shapes.into());
        counts.insert(
            "size".into(),
            json!([points(self.width), points(self.height)]),
        );
        if !self.sections.is_empty() {
            counts.insert("sections".into(), self.sections.len().into());
        }
        if let Some(settings) = shows::settings(self) {
            counts.insert("show_options".into(), settings);
        }
        Overview {
            counts,
            outline: parts(self)
                .filter_map(|part| match part {
                    Part::Section(index) => Some(sections::describe(self, index)),
                    Part::Slide(index) => Some(describe_slide(self, index, &self.slides[index])),
                    Part::Show(id) => shows::describe(self, id),
                })
                .collect(),
        }
    }

    fn edit(
        scratch: &mut Scratch<Self>,
        edit: &Edit,
        language: Language,
    ) -> Result<Vec<Change>, CommandError> {
        match edit {
            Edit::SetText { at, text }
                if !matches!(spot(scratch.model(), at)?, Spot::Comment(..)) =>
            {
                if let Some((slide, shape)) = diagrams::find(scratch.model(), at)? {
                    let change = FigureChange {
                        text: Some(text.clone()),
                        ..FigureChange::default()
                    };
                    return diagrams::change(scratch, (at, slide, shape), &change);
                }
                let place = spot(scratch.model(), at)?.text(at)?;
                changed(scratch, place, |deck| deck.set_text(place, text))
            }
            Edit::ReplaceText {
                at,
                find,
                with,
                occurrence,
            } => {
                let found = search(scratch.model(), at.as_deref(), find)?;
                let found = choose(&found, *occurrence, |found| address::name(found.place))?;
                changed(scratch, found.place, |deck| {
                    deck.replace_text(found.place, found.paragraph, found.range.clone(), with)
                })
            }
            Edit::Format(formatting) => format(scratch, formatting, language),
            Edit::ReplacePicture {
                at,
                image,
                fit,
                occurrence,
                picture,
            } => {
                if occurrence.is_some() {
                    return Err(CommandError::invalid(&Phrase::new(
                        "На слайде укажите адрес фигуры без occurrence",
                        "Use a shape address without occurrence on slides",
                    )));
                }
                let p = picture.as_ref().ok_or_else(|| {
                    CommandError::invalid(&Phrase::new("Рисунок не прочитан", "Picture not loaded"))
                })?;
                let (slide, id) = shape(scratch.model(), at)?;
                let before = scratch
                    .model()
                    .shape(slide, id)
                    .map_err(|e| message(&e))?
                    .name
                    .clone();
                let edit = scratch
                    .model()
                    .replace_picture(
                        slide,
                        id,
                        p.data.clone(),
                        ro_documents::stored_pixels(p),
                        *fit,
                    )
                    .map_err(|e| message(&e))?;
                scratch.commit(edit)?;
                Ok(vec![Change {
                    at: at.clone(),
                    before,
                    after: image.clone(),
                    ..Change::default()
                }])
            }
            Edit::SetFrame {
                at,
                x,
                y,
                width,
                height,
                rotation,
            } => {
                let (slide, id) = shape(scratch.model(), at)?;
                let read = |deck: &Presentation| {
                    deck.shape(slide, id)
                        .map(|shape| shape.frame)
                        .unwrap_or_default()
                };
                let show = |frame: Frame| {
                    let sides = [frame.x, frame.y, frame.width, frame.height];
                    let sides = sides.map(|side| points(side).to_string()).join(", ");
                    match frame.rotation {
                        0 => sides,
                        angle => format!("{sides}, {}°", angle as f64 / DEGREE),
                    }
                };
                let old = read(scratch.model());
                let side = |value: &Option<f64>, old: i64| value.map_or(old, emu);
                let frame = Frame {
                    x: side(x, old.x),
                    y: side(y, old.y),
                    width: side(width, old.width),
                    height: side(height, old.height),
                    rotation: rotation.map_or(old.rotation, |angle| {
                        (angle.rem_euclid(360.0) * DEGREE).round() as i64
                    }),
                    ..old
                };
                let edit = scratch.model().set_frame(slide, id, frame);
                scratch.commit(edit.map_err(|e| message(&e))?)?;
                Ok(vec![Change {
                    at: at.clone(),
                    before: show(old),
                    after: show(read(scratch.model())),
                    ..Change::default()
                }])
            }
            Edit::SetHidden { at, hidden } => {
                let id = slide(scratch.model(), at)?;
                let known = scratch.model().index_of(id);
                known.map_err(|error| message(&error))?;
                let before = scratch.model().slide(id).is_ok_and(|slide| slide.hidden);
                let edit = scratch.model().set_hidden(id, *hidden);
                scratch.commit(edit)?;
                Ok(vec![Change {
                    at: at.clone(),
                    before: on_off(before, language),
                    after: on_off(*hidden, language),
                    ..Change::default()
                }])
            }
            Edit::InsertChart(fields) => charts::insert(scratch, fields, language),
            Edit::SetChart(fields) => charts::change(scratch, fields, language),
            other => {
                if let Some(changes) = comments::edit(scratch, other, language)? {
                    return Ok(changes);
                }
                if let Some(changes) = sections::edit(scratch, other, language)? {
                    return Ok(changes);
                }
                if let Some(changes) = shows::edit(scratch, other, language)? {
                    return Ok(changes);
                }
                if let Some(changes) = pages::edit(scratch, other, language)? {
                    return Ok(changes);
                }
                let changes = objects::edit(scratch, other, language)?;
                changes.ok_or_else(|| unsuitable(other, DocumentKind::Slides.name()))
            }
        }
    }
}

#[derive(Clone)]
struct Found {
    place: TextPlace,
    paragraph: usize,
    range: Range<usize>,
}

fn search(deck: &Presentation, at: Option<&str>, find: &str) -> Result<Vec<Found>, CommandError> {
    let only = at.map(|at| spot(deck, at)).transpose()?;
    let is_wanted = |place: &TextPlace| match only {
        None => true,
        Some(Spot::Slide(slide)) => place.slide == slide,
        Some(Spot::Shape(slide, shape)) => (place.slide, place.shape) == (slide, shape),
        Some(Spot::Cell(wanted)) => *place == wanted,
        Some(Spot::Row(..) | Spot::Column(..) | Spot::Comment(..)) => false,
    };
    let mut output = Vec::new();
    // Образец и макет просматриваются, только если названы прямо.
    let page = match only {
        Some(Spot::Slide(id) | Spot::Shape(id, _)) if id.is_page() => deck.slide(id).ok(),
        Some(Spot::Cell(place)) if place.slide.is_page() => deck.slide(place.slide).ok(),
        _ => None,
    };
    for slide in deck.slides.iter().chain(page) {
        for (place, text) in slide.texts().filter(|(place, _)| is_wanted(place)) {
            for (paragraph, line) in text.iter().enumerate() {
                let found = occurrences(&line.text(), find).into_iter();
                output.extend(found.map(|range| Found {
                    place,
                    paragraph,
                    range,
                }));
            }
        }
    }
    Ok(output)
}

fn changed(
    scratch: &mut Scratch<Presentation>,
    place: TextPlace,
    edit: impl FnOnce(&Presentation) -> Result<ro_slides::SlidesTransaction, ro_slides::EditError>,
) -> Result<Vec<Change>, CommandError> {
    let text = |deck: &Presentation| {
        let whole = deck.whole(place).unwrap_or_default();
        deck.selected_text(place, &whole)
    };
    let before = text(scratch.model());
    let edit = edit(scratch.model()).map_err(|e| message(&e))?;
    scratch.commit(edit)?;
    Ok(vec![Change {
        at: address::name(place),
        before,
        after: text(scratch.model()),
        ..Change::default()
    }])
}

fn crop_percent(shape: &Shape) -> [f64; 4] {
    let c = shape.crop;
    [c.left, c.top, c.right, c.bottom].map(|n| f64::from(n) / 1000.)
}

fn format(
    scratch: &mut Scratch<Presentation>,
    formatting: &Formatting,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    formatting.check(DocumentKind::Slides)?;
    if formatting.layout.is_some() || formatting.layout_value.is_some() {
        let invalid = || {
            CommandError::invalid(&ro_i18n::Phrase::new(
                "Укажите только image_crop (4 процента) или image_correction (яркость и контраст от −100 до 100) либо сбросьте значение через none",
                "Use image_crop (4 percentages) or image_correction (brightness and contrast from -100 to 100) alone, or none to reset",
            ))
        };
        let at = &formatting.at;
        let allowed = Formatting {
            at: at.clone(),
            layout: formatting.layout.clone(),
            layout_value: formatting.layout_value.clone(),
            ..Formatting::default()
        };
        if *formatting != allowed
            || !matches!(
                formatting.layout.as_deref(),
                Some("image_crop" | "image_correction")
            )
        {
            return Err(invalid());
        }
        if formatting.layout.as_deref() == Some("image_correction") {
            let value = formatting
                .layout_value
                .as_deref()
                .and_then(crate::formatting::image_correction)
                .ok_or_else(invalid)?;
            let (slide, id) = shape(scratch.model(), at)?;
            let deck = scratch.model();
            let known = deck
                .shape(slide, id)
                .map_err(|e| message(&e))?
                .tone
                .correction;
            let edit = deck
                .correct_picture(slide, id, value)
                .map_err(|e| message(&e))?;
            scratch.commit(edit)?;
            let show = |v: [f64; 2]| v.map(|n| n.to_string()).join(" ");
            return Ok(vec![Change {
                at: at.clone(),
                before: show(known.percent()),
                after: show(value.percent()),
                ..Change::default()
            }]);
        }
        let sides = formatting
            .layout_value
            .as_deref()
            .and_then(crate::formatting::image_crop)
            .ok_or_else(invalid)?;
        let (slide, id) = shape(scratch.model(), at)?;
        let deck = scratch.model();
        let before = crop_percent(deck.shape(slide, id).map_err(|e| message(&e))?);
        let edit = deck
            .crop_picture(slide, id, sides)
            .map_err(|e| message(&e))?;
        scratch.commit(edit)?;
        let show = |values: [f64; 4]| values.map(|n| n.to_string()).join(" ");
        return Ok(vec![Change {
            at: at.clone(),
            before: show(before),
            after: show(sides.map(|n| f64::from(n) / 1000.)),
            ..Change::default()
        }]);
    }
    let Formatting { at, find, .. } = formatting;
    let size = formatting.size(4000.0)?;
    let color = formatting.color.as_deref().map(look::color).transpose()?;
    let place = spot(scratch.model(), at)?.text(at)?;
    let span = match find {
        Some(find) => {
            let found = search(scratch.model(), Some(at), find)?;
            let found = choose(&found, None, |found| found.range.start.to_string())?;
            TextSpan::within(found.paragraph, found.range)
        }
        None => scratch.model().whole(place).map_err(|e| message(&e))?,
    };
    let mut changes = changed(scratch, place, |deck| {
        deck.restyle(place, &span, |style| {
            style.bold = formatting.bold.or(style.bold);
            style.italic = formatting.italic.or(style.italic);
            style.underline = formatting.underline.or(style.underline);
            style.strike = formatting.strike.or(style.strike);
            let size = size.map(|size| (size * 100.0).round() as u32);
            style.centipoints = size.or(style.centipoints);
            style.color = color.clone().or_else(|| style.color.take());
            style.font = formatting.font.clone().or_else(|| style.font.take());
        })
    })?;
    if formatting.align.is_some() || formatting.list.is_some() {
        changes = changed(scratch, place, |deck| {
            deck.reshape(place, &span, |line| {
                if let Some(align) = formatting.align {
                    line.align = Some(match align {
                        TextAlign::Start => Align::Start,
                        TextAlign::Center => Align::Center,
                        TextAlign::End => Align::End,
                        TextAlign::Justify => Align::Justify,
                    });
                }
                if let Some(list) = formatting.list {
                    line.set_bullet(match list {
                        ListStyle::None => None,
                        ListStyle::Bullets => Some(Bullet::Text("•".into())),
                        ListStyle::Numbers => Some(Bullet::Number("%.".into())),
                    });
                }
            })
        })?;
    }
    for change in &mut changes {
        change.after = formatting.summary(language);
    }
    Ok(changes)
}

/// Лежит ли фигура внутри разрешённого слайда или совпадает с разрешённой.
fn is_inside(deck: &Presentation, scope: &str, at: &str) -> bool {
    let Ok(target) = shape(deck, at) else {
        return false;
    };
    match scope.contains('/') {
        true => shape(deck, scope).is_ok_and(|scope| scope == target),
        false => slide(deck, scope).is_ok_and(|scope| scope == target.0),
    }
}
