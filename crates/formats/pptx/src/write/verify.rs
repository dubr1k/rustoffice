//! Сравнение записанной презентации с презентацией в памяти.

use ro_slides::{
    Effect, Layout, Level, Link, Presentation, Shape, Signature, Slide, Table, TextParagraph,
    TextStyle, Transition,
};

use crate::PptxError;

/// `layouts` — часть, в которую записан каждый макет.
pub(crate) fn verify(
    (expected, origin): (&Presentation, &Presentation),
    actual: &Presentation,
    layouts: &[String],
) -> Result<(), PptxError> {
    let (a, b) = (&expected.slides, &actual.slides);
    let different = a
        .iter()
        .zip(b)
        .position(|(a, b)| !same((expected, a), (actual, b), layouts))
        .or((a.len() != b.len()).then(|| a.len().min(b.len())));
    if let Some(index) = different {
        return Err(PptxError::Verification { slide: index + 1 });
    }
    let plain = |deck: &Presentation| -> Vec<(String, String, usize)> {
        let known = deck.sections.iter();
        known
            .map(|known| (known.id.clone(), known.name.clone(), known.count))
            .collect()
    };
    if plain(expected) != plain(actual) {
        return Err(PptxError::Sections);
    }
    let shows = |deck: &Presentation| (deck.custom_shows.clone(), super::shows::settled(deck));
    if shows(expected) != shows(actual) {
        return Err(PptxError::Shows);
    }
    if expected.properties != actual.properties {
        return Err(PptxError::Properties);
    }
    if !ro_macros::says_same(expected.macros.as_ref(), actual.macros.as_ref()) {
        return Err(PptxError::Macros);
    }
    let mut themes = expected.masters.iter().zip(&actual.masters);
    let is_same = themes.all(|(a, b)| a.theme == b.theme)
        && same_masters(expected, origin, actual)
        && same_layouts(expected, origin, actual, layouts);
    match is_same {
        true => Ok(()),
        false => Err(PptxError::Pages),
    }
}

/// Нетронутые страницы остаются в файле байт в байт, сверяются только
/// изменённые.
fn same_masters(expected: &Presentation, origin: &Presentation, actual: &Presentation) -> bool {
    let known = expected.masters.iter().zip(&origin.masters);
    let mut all = known.zip(&actual.masters);
    expected.masters.len() == actual.masters.len()
        && all.all(|((new, old), read)| {
            new.page == old.page || same_page(expected, &new.page, &read.page)
        })
}

fn same_layouts(
    expected: &Presentation,
    origin: &Presentation,
    actual: &Presentation,
    parts: &[String],
) -> bool {
    let is_known = |layout: &Layout| parts.contains(&layout.part);
    let mut all = expected.layouts.iter().zip(parts);
    actual.layouts.iter().all(is_known)
        && all.all(|(new, part)| {
            let read = actual.layouts.iter().find(|known| known.part == *part);
            let Some(read) = read else {
                return false;
            };
            let old = origin.layouts.iter().find(|known| known.part == *part);
            let is_kept = old.is_some_and(|old| {
                let (old, new) = (&old.page, &new.page);
                old.shapes == new.shapes
                    && old.background == new.background
                    && old.shows_master == new.shows_master
            });
            new.name == read.name
                && new.master == read.master
                && new.page.map == read.page.map
                && (is_kept || same_page(expected, &new.page, &read.page))
        })
}

fn same_page(deck: &Presentation, a: &Slide, b: &Slide) -> bool {
    // Уровни заполнителя наследуют все слайды, поэтому сверяются и они.
    let levels = |shape: &Shape| {
        let mut own = shape.body.levels.clone();
        while own.last() == Some(&Level::default()) {
            own.pop();
        }
        own
    };
    let mut shapes = a.shapes.iter().zip(&b.shapes);
    a.shows_master == b.shows_master
        && same_fill(
            a.background.as_ref().map(|known| &known.fill),
            b.background.as_ref().map(|known| &known.fill),
        )
        && same_shapes(deck, &a.shapes, &b.shapes)
        && shapes.all(|(a, b)| a.holder.is_none() || levels(a) == levels(b))
}

fn same(
    (first, a): (&Presentation, &Slide),
    (second, b): (&Presentation, &Slide),
    layouts: &[String],
) -> bool {
    let layout = layouts.get(a.layout.0 as usize);
    a.id == b.id
        && a.hidden == b.hidden
        && a.shows_master == b.shows_master
        && a.map == b.map
        && a.notes.trim_end() == b.notes.trim_end()
        && layout == second.layout(b).map(|known| &known.part)
        && same_fill(
            a.background.as_ref().map(|known| &known.fill),
            b.background.as_ref().map(|known| &known.fill),
        )
        && same_transition(a.transition.as_ref(), b.transition.as_ref())
        && same_effects(a, b)
        && same_comments(a, b)
        && same_shapes(first, &a.shapes, &b.shapes)
}

/// Без эффекта длительность ничего не значит.
fn same_transition(a: Option<&Transition>, b: Option<&Transition>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) if a.kind.is_none() && b.kind.is_none() => {
            (a.on_click, a.after, &a.steps) == (b.on_click, b.after, &b.steps)
        }
        (a, b) => a == b,
    }
}

/// Номера и места в файле при записи раздаются заново.
fn same_comments(a: &Slide, b: &Slide) -> bool {
    let plain = |slide: &Slide| -> Vec<_> {
        let all = slide.comments.iter().map(|comment| {
            let remarks = comment.thread.remarks();
            let remarks: Vec<(Signature, String)> = remarks
                .map(|remark| (remark.signature.clone(), remark.text.clone()))
                .collect();
            let shape = comment.anchor(slide).map(|shape| shape.id);
            (comment.thread.is_resolved, shape, remarks)
        });
        all.collect()
    };
    plain(a) == plain(b)
}

/// Номера эффектов и сборок при записи раздаются заново.
fn same_effects(a: &Slide, b: &Slide) -> bool {
    let plain = |slide: &Slide| -> Vec<Effect> {
        let own = super::timing::alive(slide, &slide.effects).into_iter();
        let own = own.map(|effect| Effect {
            origin: None,
            group: None,
            ..effect
        });
        // В файле общая последовательность стоит раньше остальных.
        let (mut main, rest): (Vec<Effect>, Vec<Effect>) =
            own.partition(|effect| effect.trigger.is_none());
        // Эффекты, которые запускает одна фигура, записаны вместе.
        let mut triggers: Vec<_> = Vec::new();
        for effect in &rest {
            if !triggers.contains(&effect.trigger) {
                triggers.push(effect.trigger);
            }
        }
        for trigger in triggers {
            let own = rest.iter().filter(|effect| effect.trigger == trigger);
            main.extend(own.cloned());
        }
        main
    };
    plain(a) == plain(b)
}

fn same_shapes(deck: &Presentation, a: &[Shape], b: &[Shape]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_shape(deck, a, b))
}

/// Ссылка на слайд, который удалили, исчезает из файла вместе с ним.
fn is_alive(deck: &Presentation, link: &Link) -> bool {
    match link {
        Link::Slide(slide) => deck.index_of(*slide).is_ok(),
        _ => true,
    }
}

type Fill = ro_slides::shapes::Fill;

/// Имя добавленного изображения меняется при записи.
fn same_fill(a: Option<&Fill>, b: Option<&Fill>) -> bool {
    match (a, b) {
        (
            Some(Fill::Picture { resource, crop, .. }),
            Some(Fill::Picture {
                resource: other,
                crop: known,
                ..
            }),
        ) => crop == known && same_resource(Some(resource), Some(other)),
        (a, b) => a == b,
    }
}

fn same_resource(a: Option<&String>, b: Option<&String>) -> bool {
    match (a, b) {
        (Some(name), Some(_)) if name.starts_with('?') => true,
        // Копия диаграммы получает собственную часть.
        (Some(a), Some(b)) => {
            let stem = |name: &str| {
                let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
                stem.trim_end_matches(|c: char| c.is_ascii_digit())
                    .to_owned()
            };
            stem(a) == stem(b)
        }
        (a, b) => a == b,
    }
}

fn same_shape(deck: &Presentation, a: &Shape, b: &Shape) -> bool {
    let groups = match (&a.group, &b.group) {
        (Some(a), Some(b)) => a.space == b.space && same_shapes(deck, &a.shapes, &b.shapes),
        (a, b) => a.is_none() && b.is_none(),
    };
    let tables = match (&a.table, &b.table) {
        (Some(a), Some(b)) => same_table(deck, a, b),
        (a, b) => a.is_none() && b.is_none(),
    };
    a.id == b.id
        && a.frame == b.frame
        && a.kind == b.kind
        && a.holder == b.holder
        && a.name == b.name
        && a.description == b.description
        && a.geometry == b.geometry
        && a.crop == b.crop
        && a.tone.correction==b.tone.correction
        && match (&a.track, &b.track) {
            (Some(a), Some(b)) => {
                (a.is_video, a.is_narration) == (b.is_video, b.is_narration)
                    && a.playback == b.playback
                    // Две записи media1 и media2 могут отличаться только номером.
                    // Новое имя при записи получают лишь добавленные вложения.
                    && a.is_external == b.is_external
                    && (a.resource == b.resource
                        || (!a.is_external && deck.media.contains_key(&a.resource)))
            }
            (a, b) => a.is_none() && b.is_none(),
        }
        // Толщина невидимой линии значения не имеет.
        && (a.look.line == b.look.line || a.look.line.is_none() && b.look.line.is_none())
        && a.look.effects == b.look.effects
        && a.look.solid == b.look.solid
        && same_fill(Some(&a.look.fill), Some(&b.look.fill))
        && (a.text.is_none() || same_body(a, b))
        && a.chart_source == b.chart_source
        // Диаграмму уже сверила её запись: у новой и правленой своя часть.
        && (a.chart_source.is_some() || same_resource(a.resource.as_ref(), b.resource.as_ref()))
        && a.link.as_ref().filter(|link| is_alive(deck, link)) == b.link.as_ref()
        && same_text(deck, a.text.as_deref(), b.text.as_deref())
        && groups
        && tables
        && match (&a.diagram, &b.diagram) {
            (Some(a), Some(b)) => a.is_same(b) && a.kind() == b.kind() && a.color() == b.color(),
            (a, b) => a.is_none() && b.is_none(),
        }
}

/// Свойства тела важны, только если текст есть.
fn same_body(a: &Shape, b: &Shape) -> bool {
    a.anchor == b.anchor && a.insets == b.insets && a.flow == b.flow && a.wraps == b.wraps
}

fn same_table(deck: &Presentation, a: &Table, b: &Table) -> bool {
    a.widths == b.widths
        && a.style == b.style
        && a.parts == b.parts
        && a.rows.len() == b.rows.len()
        && a.rows.iter().zip(&b.rows).all(|(a, b)| {
            a.height == b.height
                && a.cells.len() == b.cells.len()
                && a.cells.iter().zip(&b.cells).all(|(a, b)| {
                    a.span == b.span
                        && a.is_covered == b.is_covered
                        && same_fill(a.fill.as_ref(), b.fill.as_ref())
                        && a.borders == b.borders
                        && a.anchor == b.anchor
                        && a.insets == b.insets
                        && same_text(deck, Some(&a.text), Some(&b.text))
                })
        })
}

fn same_text(
    deck: &Presentation,
    a: Option<&[TextParagraph]>,
    b: Option<&[TextParagraph]>,
) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return a.is_none() && b.is_none();
    };
    a.iter()
        .map(|own| line(deck, own))
        .eq(b.iter().map(|own| line(deck, own)))
}

/// Абзац без пустых участков и ссылок на удалённые слайды. Соседи с одинаковым
/// оформлением объединяются.
fn line(deck: &Presentation, paragraph: &TextParagraph) -> TextParagraph {
    let mut runs: Vec<ro_slides::TextRun> = Vec::new();
    for run in paragraph.runs.iter().filter(|run| !run.text.is_empty()) {
        let style = match run.locked {
            true => TextStyle::default(),
            false => run.style.clone(),
        };
        let link = run.link.clone().filter(|link| is_alive(deck, link));
        match runs.last_mut() {
            Some(known)
                if known.style == style
                    && known.locked == run.locked
                    && known.link == link
                    && known.date_format == run.date_format
                    && known.is_number == run.is_number =>
            {
                known.text.push_str(&run.text);
            }
            _ => runs.push(ro_slides::TextRun {
                text: run.text.clone(),
                style,
                origin: None,
                locked: run.locked,
                is_number: run.is_number,
                date_format: run.date_format,
                link,
            }),
        }
    }
    TextParagraph {
        runs,
        origin: None,
        ..paragraph.clone()
    }
}
