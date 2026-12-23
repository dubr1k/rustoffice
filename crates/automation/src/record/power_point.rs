//! Действия в презентации: слайды по номерам, фигуры по именам.

mod shape;
mod text;

use ro_session::{Played, Tape};
use ro_slides::{Operation, PageKind, Presentation, Shape, ShapeKind, Slide, SlideId};

use super::script::{Script, literal, number};
use crate::power_point::figure_number;
use shape::points;

type Step<'a> = Played<'a, Presentation>;

/// `None` — историю не удалось отмотать к началу.
pub(super) fn record(mut tape: Tape<Presentation>) -> Option<Script> {
    if !tape.rewind() {
        return None;
    }
    let mut script = Script::default();
    while let Some(step) = tape.play() {
        let size = script.size();
        if steps(&mut script, &step).is_none() {
            script.settle(size, step.label);
        }
    }
    Some(script)
}

/// Слайд по номеру. У образцов и макетов номера среди слайдов нет.
fn slide_name(model: &Presentation, slide: SlideId) -> Option<String> {
    if slide.kind() != PageKind::Slide {
        return None;
    }
    let at = model.slides.iter().position(|own| own.id == slide)?;
    Some(format!("ActivePresentation.Slides({})", at + 1))
}

/// Фигура по имени, а при одинаковых именах — по номеру.
fn shape_name(slide: &Slide, shape: ro_slides::ShapeId) -> Option<String> {
    let at = slide.shapes.iter().position(|own| own.id == shape)?;
    let name = &slide.shapes[at].name;
    let same = slide.shapes.iter().filter(|own| own.name == *name).count();
    Some(match same == 1 && !name.is_empty() {
        true => format!("Shapes({})", literal(name)),
        false => format!("Shapes({})", at + 1),
    })
}

fn slide_of(model: &Presentation, slide: SlideId) -> Option<&Slide> {
    model.slides.iter().find(|own| own.id == slide)
}

fn shape_of(slide: &Slide, shape: ro_slides::ShapeId) -> Option<&Shape> {
    slide.shapes.iter().find(|own| own.id == shape)
}

/// `None` — шаг целиком кодом не выразить.
fn steps(script: &mut Script, step: &Step<'_>) -> Option<()> {
    // Фигура, к которой шаг обращался не раз, описывается однажды.
    let mut seen: Vec<(SlideId, ro_slides::ShapeId)> = Vec::new();
    let mut cleared: Vec<SlideId> = Vec::new();
    for operation in step.operations {
        match operation {
            Operation::SetMacros(_) => {}
            Operation::SetFrame { slide, shape, .. } => {
                changed(script, step, &mut seen, (*slide, *shape))?;
            }
            Operation::ReplaceParagraphs { place, .. } => {
                changed(script, step, &mut seen, (place.slide, place.shape))?;
            }
            Operation::ReplaceShape { slide, shape } => {
                changed(script, step, &mut seen, (*slide, shape.id))?;
            }
            Operation::InsertShapes { slide, shapes, .. } => {
                let page = slide_of(step.now, *slide)?;
                let target = slide_name(step.now, *slide)?;
                for own in shapes {
                    // Дальше в том же шаге фигура могла измениться.
                    let own = shape_of(page, own.id)?;
                    let known = slide_of(&step.was, *slide);
                    if known.is_some_and(|known| shape_of(known, own.id).is_some()) {
                        return None;
                    }
                    seen.push((*slide, own.id));
                    added(script, &target, own)?;
                }
            }
            Operation::RemoveShapes { slide, .. } => {
                if cleared.contains(slide) {
                    continue;
                }
                cleared.push(*slide);
                let (page, left) = (slide_of(&step.was, *slide)?, slide_of(step.now, *slide)?);
                let target = slide_name(&step.was, *slide)?;
                // Верхние удаляются первыми, тогда номера нижних не меняются.
                let gone = page.shapes.iter().rev();
                for own in gone.filter(|own| shape_of(left, own.id).is_none()) {
                    let shape = shape_name(page, own.id)?;
                    script.code(format!("{target}.{shape}.Delete"));
                }
            }
            Operation::MoveShape { slide, from, to } => {
                let page = slide_of(&step.was, *slide)?;
                let shape = shape_name(page, page.shapes.get(*from)?.id)?;
                let target = slide_name(&step.was, *slide)?;
                let order = match (*from, *to) {
                    (_, 0) => "msoSendToBack",
                    (_, to) if to + 1 == page.shapes.len() => "msoBringToFront",
                    (from, to) if to == from + 1 => "msoBringForward",
                    (from, to) if to + 1 == from => "msoSendBackward",
                    _ => return None,
                };
                script.code(format!("{target}.{shape}.ZOrder {order}"));
            }
            Operation::SetHidden { slide, hidden } => {
                let target = slide_name(step.now, *slide)?;
                let own = shape::state(*hidden);
                script.code(format!("{target}.SlideShowTransition.Hidden = {own}"));
            }
            Operation::InsertSlides { at, slides, .. } => {
                for (gap, own) in slides.iter().enumerate() {
                    new_slide(script, step, at + gap, own)?;
                }
            }
            // Первый удалённый освобождает номер следующему.
            Operation::RemoveSlides { at, count, .. } => {
                for _ in 0..*count {
                    script.code(format!("ActivePresentation.Slides({}).Delete", at + 1));
                }
            }
            Operation::MoveSlide { from, to, .. } => script.code(format!(
                "ActivePresentation.Slides({}).MoveTo {}",
                from + 1,
                to + 1
            )),
            _ => return None,
        }
    }
    Some(())
}

fn changed(
    script: &mut Script,
    step: &Step<'_>,
    seen: &mut Vec<(SlideId, ro_slides::ShapeId)>,
    own: (SlideId, ro_slides::ShapeId),
) -> Option<()> {
    if seen.contains(&own) {
        return Some(());
    }
    seen.push(own);
    let (slide, shape) = own;
    let page = slide_of(step.now, slide)?;
    let now = shape_of(page, shape)?;
    // Фигуру удалили и вернули с другим номером: сравнивать не с чем.
    let before = slide_of(&step.was, slide)?;
    let was = shape_of(before, shape)?;
    let members = shape::changes(was, now)?;
    let target = slide_name(step.now, slide)?;
    let name = shape_name(before, shape)?;
    script.with(&format!("{target}.{name}"), &members);
    Some(())
}

/// Новая фигура и её отличия от обычной.
fn added(script: &mut Script, slide: &str, own: &Shape) -> Option<()> {
    if own.holder.is_some() {
        return None;
    }
    let frame = own.frame;
    let place = format!(
        "{}, {}, {}, {}",
        points(frame.x),
        points(frame.y),
        points(frame.width),
        points(frame.height)
    );
    let (call, usual) = match own.kind {
        ShapeKind::Figure if own.is_text_box => (
            format!("AddTextbox(msoTextOrientationHorizontal, {place})"),
            Shape::text_box(&own.name, frame, ""),
        ),
        ShapeKind::Figure => {
            let kind = match figure_number(own) {
                1 => "msoShapeRectangle".to_owned(),
                5 => "msoShapeRoundedRectangle".to_owned(),
                9 => "msoShapeOval".to_owned(),
                own if own > 0 => own.to_string(),
                _ => return None,
            };
            (
                format!("AddShape({kind}, {place})"),
                Shape::figure(own.geometry.clone(), &own.name, frame),
            )
        }
        ShapeKind::Line => {
            let ends = |start: i64, size: i64, is_flipped: bool| match is_flipped {
                true => (points(start + size), points(start)),
                false => (points(start), points(start + size)),
            };
            let (x, to_x) = ends(frame.x, frame.width, frame.flips.0);
            let (y, to_y) = ends(frame.y, frame.height, frame.flips.1);
            (
                format!("AddLine({x}, {y}, {to_x}, {to_y})"),
                Shape::figure(own.geometry.clone(), &own.name, frame),
            )
        }
        ShapeKind::Table => {
            let table = own.table.as_ref()?;
            let (rows, columns) = (table.rows.len(), table.widths.len());
            (
                format!("AddTable({rows}, {columns}, {place})"),
                Shape::new_table(&own.name, rows, columns, frame, &table.style),
            )
        }
        _ => return None,
    };
    let mut members = vec![format!(".Name = {}", literal(&own.name))];
    if frame.rotation != 0 {
        members.push(shape::turned(&frame));
    }
    if !shape::is_plain(&usual, own) {
        return None;
    }
    members.extend(shape::common(&usual, own)?);
    script.with(&format!("{slide}.Shapes.{call}"), &members);
    Some(())
}

/// Пустой слайд с макетом или копия.
fn new_slide(script: &mut Script, step: &Step<'_>, at: usize, own: &Slide) -> Option<()> {
    let is_blank = own.shapes.iter().all(Shape::is_empty_holder)
        && own.notes.is_empty()
        && own.background.is_none();
    if is_blank {
        let layouts = &step.now.layouts;
        let layout = layouts.get(own.layout.0 as usize)?;
        let same = layouts[..=own.layout.0 as usize].iter();
        let place = same.filter(|known| known.master == layout.master).count();
        let master = match layout.master {
            0 => "ActivePresentation.SlideMaster".to_owned(),
            own => format!("ActivePresentation.Designs({}).SlideMaster", own + 1),
        };
        script.code(format!(
            "ActivePresentation.Slides.AddSlide {}, {master}.CustomLayouts({place})",
            at + 1
        ));
        return Some(());
    }
    let same = |known: &&Slide| {
        let look = |own: &Slide| -> Vec<_> {
            let shapes = own.shapes.iter();
            shapes
                .map(|own| (own.name.clone(), own.frame, own.plain_text()))
                .collect()
        };
        known.layout == own.layout
            && known.notes == own.notes
            && known.background == own.background
            && look(known) == look(own)
    };
    let mut slides = step.was.slides.iter();
    // Копия встаёт сразу за источником, поэтому сначала проверяется сосед.
    let near = at.checked_sub(1).and_then(|own| step.was.slides.get(own));
    let source = near.filter(same).or_else(|| slides.find(same))?;
    let from = step
        .was
        .slides
        .iter()
        .position(|known| known.id == source.id)?;
    script.code(format!("ActivePresentation.Slides({}).Duplicate", from + 1));
    if from + 1 != at {
        script.code(format!(
            "ActivePresentation.Slides({}).MoveTo {}",
            from + 2,
            at + 1
        ));
    }
    Some(())
}

fn rounded(value: f64) -> String {
    number((value * 1_000.0).round() / 1_000.0)
}
