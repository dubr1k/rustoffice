//! Слайды, фигуры и таблицы целиком: добавление, порядок, вид.

use ro_i18n::{Language, Phrase, tr};
use ro_slides::figures::{DiagramKind, FigureChange};
use ro_slides::shapes::{Backdrop, Line, LookChange};
use ro_slides::{
    EditError, LayoutId, Media, Order, Placeholder, Presentation, Shape, ShapeKind,
    SlidesTransaction, TextPlace,
};
use serde_json::Value;

use super::super::message;
use super::address::{Spot, shape, slide, spot};
use crate::edit::LayerOrder;
use crate::editors::look;
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, ErrorCode};

pub(super) type Deck = Scratch<Presentation>;

/// Выполняет правку состава или вида. `None` — такой операции у слайдов нет.
pub(super) fn edit(
    scratch: &mut Deck,
    edit: &Edit,
    language: Language,
) -> Result<Option<Vec<Change>>, CommandError> {
    let changes = match edit {
        Edit::AddSlide {
            after,
            layout,
            title,
            text,
        } => {
            let content = [title.as_deref(), text.as_deref()];
            add_slide(scratch, after.as_deref(), layout.as_deref(), content)
        }
        Edit::TransferSlides {
            slides,
            gap,
            copy,
            section,
        } => super::group::transfer(scratch, slides, *gap, *copy, section.as_deref()),
        Edit::ImportSlides { after, clip, .. } => {
            super::group::import(scratch, clip.as_deref(), after.as_deref(), language)
        }
        Edit::Duplicate { at } => duplicate(scratch, at),
        Edit::Delete { at } => delete(scratch, at, language),
        Edit::MoveSlide { at, to, section } => move_slide(scratch, at, *to, section.as_deref()),
        Edit::SetLayer { at, order } => {
            let (slide, shape) = shape(scratch.model(), at)?;
            let order = match order {
                LayerOrder::Front => Order::Front,
                LayerOrder::Forward => Order::Forward,
                LayerOrder::Backward => Order::Backward,
                LayerOrder::Back => Order::Back,
            };
            let place = |deck: &Presentation| {
                let shapes = deck.slide(slide).map(|slide| &slide.shapes);
                let found = shapes.ok().and_then(|shapes| {
                    let at = shapes.iter().position(|known| known.id == shape)?;
                    Some(format!("{}/{}", at + 1, shapes.len()))
                });
                found.unwrap_or_default()
            };
            step(scratch, at, place, |deck| {
                deck.reorder_shape(slide, shape, order)
            })
        }
        Edit::AddShape {
            at,
            shape,
            rect,
            text,
        } => add_shape(scratch, at, shape, *rect, text, language),
        Edit::AddTable { at, values, rect } => add_table(scratch, at, values, *rect, language),
        Edit::AddImage {
            page,
            rect,
            text,
            picture,
            ..
        } => {
            let picture = picture.as_ref().ok_or_else(|| {
                CommandError::invalid(&Phrase::new(
                    "изображение не прочитано",
                    "the image was not read",
                ))
            })?;
            let deck = scratch.model();
            let slide = slide(deck, &format!("#{page}"))?;
            let area = rect.map(|rect| look::frame(rect.map(f64::from)));
            let size = (picture.width, picture.height);
            let frame = deck.picture_frame(size, picture.orientation, area);
            let media = Media {
                extension: match picture.data.starts_with(b"\x89PNG") {
                    true => "png",
                    false => "jpeg",
                },
                bytes: picture.data.clone(),
            };
            let name = free_name(deck, slide, language.pick("Рисунок", "Picture"));
            let edit = deck.add_picture(slide, &name, frame, media, text);
            added(scratch, edit)
        }
        Edit::MergeCells { discard: true, .. } => Err(super::super::no_discard()),
        Edit::MergeCells { at, to, .. } => {
            let cell = |address: &str| match spot(scratch.model(), address)? {
                Spot::Cell(place) => Ok(place),
                _ => Err(CommandError::unknown_address(address)),
            };
            let (from, last) = (cell(at)?, cell(to)?);
            let (Some(start), Some(end)) = (from.cell, last.cell) else {
                return Err(CommandError::unknown_address(at));
            };
            if (from.slide, from.shape) != (last.slide, last.shape) {
                return Err(CommandError::unknown_address(to));
            }
            let text = |deck: &Presentation| cell_text(deck, from);
            step(scratch, at, text, |deck| {
                deck.merge_cells(from.slide, from.shape, start, end)
            })
        }
        Edit::SplitCell { at } => {
            let Spot::Cell(place) = spot(scratch.model(), at)? else {
                return Err(CommandError::unknown_address(at));
            };
            let cell = place.cell.unwrap_or_default();
            let text = |deck: &Presentation| cell_text(deck, place);
            step(scratch, at, text, |deck| {
                deck.split_cell(place.slide, place.shape, cell)
            })
        }
        Edit::AddMedia {
            at,
            media,
            rect,
            text,
            recording,
        } => {
            let recording = recording.as_ref().ok_or_else(|| {
                CommandError::invalid(&Phrase::new(
                    "запись не прочитана",
                    "the recording was not read",
                ))
            })?;
            let deck = scratch.model();
            let slide = slide(deck, at)?;
            let frame = rect.map_or_else(|| deck.recording_frame(recording), look::frame);
            let name = std::path::Path::new(media).file_stem();
            let name = name.map(|name| name.to_string_lossy().into_owned());
            let name = name.unwrap_or_default();
            let edit = deck.add_recording(slide, &name, frame, recording, text);
            added(scratch, edit)
        }
        Edit::SetLook {
            at,
            shape,
            fill,
            line,
            width,
            dash,
            shadow,
        } => set_look(
            scratch,
            at,
            Wanted {
                geometry: shape.as_deref(),
                fill: fill.as_deref(),
                line: line.as_deref(),
                width: *width,
                dash: dash.as_deref(),
                shadow: *shadow,
            },
            language,
        ),
        Edit::SetLayout { at, layout } => {
            let slide = slide(scratch.model(), at)?;
            let id = find_layout(scratch.model(), layout)?;
            let name = |deck: &Presentation| {
                let slide = deck.slide(slide);
                slide.map_or(String::new(), |slide| deck.layout_name(slide).to_owned())
            };
            step(scratch, at, name, |deck| deck.set_layout(slide, id))
        }
        Edit::SetBackground { at, fill } => {
            let slide = slide(scratch.model(), at)?;
            let background = match fill.as_str() {
                "none" => None,
                text => Some(Backdrop::solid(look::color(text)?)),
            };
            let tone = |deck: &Presentation| {
                let Ok(slide) = deck.slide(slide) else {
                    return String::new();
                };
                deck.background(slide).map_or(String::new(), |known| {
                    let [r, g, b] = known.tone(&deck.theme(slide));
                    format!("#{r:02X}{g:02X}{b:02X}")
                })
            };
            step(scratch, at, tone, |deck| {
                deck.set_background(slide, background)
            })
        }
        Edit::AddEffect { .. } | Edit::ClearEffects { .. } | Edit::SetTransition { .. } => {
            super::motion::apply(scratch, edit, language)
        }
        Edit::SetTheme { at, theme } => {
            let slide = slide(scratch.model(), at)?;
            let mut known = ro_slides::themes().into_iter();
            let found = known.find(|(id, ..)| id == theme);
            let (_, _, theme) = found.ok_or_else(|| {
                CommandError::with(ErrorCode::InvalidRequest, |language| {
                    let known = ro_slides::themes();
                    let names: Vec<&str> = known.iter().map(|(id, ..)| *id).collect();
                    let names = names.join(", ");
                    tr!(
                        language,
                        "нет темы «{theme}». Доступны: {names}",
                        "there is no theme \"{theme}\". Available: {names}"
                    )
                })
            })?;
            let name = |deck: &Presentation| {
                let slide = deck.slide(slide);
                slide.map_or(String::new(), |slide| deck.theme(slide).name.clone())
            };
            step(scratch, at, name, |deck| {
                let master = deck.master_index(deck.slide(slide)?);
                deck.set_theme(master.unwrap_or(0), &theme)
            })
        }
        Edit::SetShapeEffects(wanted) => super::depth::apply(scratch, wanted, language),
        Edit::SetNotes { at, text } => {
            let slide = slide(scratch.model(), at)?;
            let notes = |deck: &Presentation| {
                deck.slide(slide)
                    .map(|slide| slide.notes.clone())
                    .unwrap_or_default()
            };
            step(scratch, at, notes, |deck| deck.set_notes(slide, text))
        }
        Edit::InsertRows { at } | Edit::DeleteRows { at } => {
            let Spot::Row(slide, shape, row) = spot(scratch.model(), at)? else {
                return Err(CommandError::unknown_address(at));
            };
            let is_new = matches!(edit, Edit::InsertRows { .. });
            step(
                scratch,
                at,
                |deck| size(deck, slide, shape),
                |deck| match is_new {
                    true => deck.insert_row(slide, shape, row),
                    false => deck.remove_row(slide, shape, row),
                },
            )
        }
        Edit::InsertColumns { at } | Edit::DeleteColumns { at } => {
            let Spot::Column(slide, shape, column) = spot(scratch.model(), at)? else {
                return Err(CommandError::unknown_address(at));
            };
            let is_new = matches!(edit, Edit::InsertColumns { .. });
            step(
                scratch,
                at,
                |deck| size(deck, slide, shape),
                |deck| match is_new {
                    true => deck.insert_column(slide, shape, column),
                    false => deck.remove_column(slide, shape, column),
                },
            )
        }
        _ => return Ok(None),
    };
    changes.map(Some)
}

/// Выполняет одну правку и показывает, что было и что стало.
pub(super) fn step(
    scratch: &mut Deck,
    at: &str,
    show: impl Fn(&Presentation) -> String,
    edit: impl FnOnce(&Presentation) -> Result<SlidesTransaction, EditError>,
) -> Result<Vec<Change>, CommandError> {
    let before = show(scratch.model());
    let edit = edit(scratch.model()).map_err(|error| message(&error))?;
    scratch.commit(edit)?;
    Ok(vec![Change {
        at: at.to_owned(),
        before,
        after: show(scratch.model()),
        ..Change::default()
    }])
}

fn cell_text(deck: &Presentation, place: ro_slides::TextPlace) -> String {
    let whole = deck.whole(place);
    whole.map_or(String::new(), |whole| deck.selected_text(place, &whole))
}

/// Записывает новую фигуру и сообщает её адрес.
pub(super) fn added(
    scratch: &mut Deck,
    edit: Result<SlidesTransaction, EditError>,
) -> Result<Vec<Change>, CommandError> {
    let edit = edit.map_err(|error| message(&error))?;
    let selection = edit.selection.clone();
    scratch.commit(edit)?;
    let selection = selection.unwrap_or_default();
    let shape = selection
        .shape
        .and_then(|shape| scratch.model().shape(selection.slide, shape).ok());
    Ok(vec![Change {
        at: match selection.shape {
            Some(shape) => format!("{}/{shape}", selection.slide),
            None => selection.slide.to_string(),
        },
        before: String::new(),
        after: shape.map_or(String::new(), |shape| shape.name.clone()),
        ..Change::default()
    }])
}

fn size(deck: &Presentation, slide: ro_slides::SlideId, shape: ro_slides::ShapeId) -> String {
    let shape = deck.shape(slide, shape).ok();
    let table = shape.and_then(|shape| shape.table.as_ref());
    table.map_or(String::new(), |table| {
        format!("{} × {}", table.rows.len(), table.widths.len())
    })
}

/// Макет по названию, виду или номеру с единицы.
fn find_layout(deck: &Presentation, name: &str) -> Result<LayoutId, CommandError> {
    let layouts = &deck.layouts;
    let by_number = name
        .strip_prefix('#')
        .and_then(|number| number.parse::<usize>().ok()?.checked_sub(1))
        .filter(|index| *index < layouts.len());
    let found = by_number
        .or_else(|| layouts.iter().position(|known| known.name == name))
        .or_else(|| layouts.iter().position(|known| known.kind == name));
    let found = found.ok_or_else(|| {
        let names: Vec<&str> = layouts.iter().map(|known| known.name.as_str()).collect();
        let names = names.join(", ");
        CommandError::with(ErrorCode::NotFound, |language| {
            tr!(
                language,
                "в презентации нет макета «{name}». Есть: {names}",
                "the presentation has no layout \"{name}\". Available: {names}"
            )
        })
    })?;
    Ok(LayoutId(found as u32))
}

fn add_slide(
    scratch: &mut Deck,
    after: Option<&str>,
    layout: Option<&str>,
    [title, text]: [Option<&str>; 2],
) -> Result<Vec<Change>, CommandError> {
    let deck = scratch.model();
    let after = match after {
        Some(at) => Some(slide(deck, at)?),
        None => deck.slides.last().map(|slide| slide.id),
    };
    let layout = match layout {
        Some(name) => find_layout(deck, name)?,
        // Для текста нужен макет, где он помещается.
        None if text.is_some() => {
            find_layout(deck, "obj").unwrap_or_else(|_| deck.next_layout(after))
        }
        None => deck.next_layout(after),
    };
    let edit = deck.add_slide(after, layout);
    let mut changes = added(scratch, edit)?;
    let deck = scratch.model();
    changes[0].after = deck.layouts[layout.0 as usize].name.clone();
    let id = slide(deck, &changes[0].at)?;
    for (text, kinds) in [
        (title, &[Placeholder::Title][..]),
        (text, &[Placeholder::Body, Placeholder::Subtitle][..]),
    ] {
        let Some(text) = text else { continue };
        let slide = scratch.model().slide(id).map_err(|error| message(&error))?;
        let mut shapes = slide.shapes.iter();
        let holder = shapes.find(|own| own.placeholder().is_some_and(|own| kinds.contains(&own)));
        let place = holder.map(|own| TextPlace::new(id, own.id));
        let place = place.ok_or_else(|| {
            CommandError::new(
                ErrorCode::Unsupported,
                &Phrase::new(
                    "в этом макете нет места для такого текста, выберите другой макет",
                    "this layout has no place for the text, choose another layout",
                ),
            )
        })?;
        changes.extend(super::changed(scratch, place, |deck| {
            deck.set_text(place, text)
        })?);
    }
    Ok(changes)
}

fn duplicate(scratch: &mut Deck, at: &str) -> Result<Vec<Change>, CommandError> {
    let deck = scratch.model();
    let edit = match spot(deck, at)? {
        Spot::Slide(slide) => deck.duplicate_slide(slide),
        Spot::Shape(slide, shape) => deck.duplicate_shape(slide, shape),
        _ => return Err(CommandError::unknown_address(at)),
    };
    let mut changes = added(scratch, edit)?;
    if changes[0].after.is_empty() {
        at.clone_into(&mut changes[0].before);
        changes[0].after = changes[0].at.clone();
    }
    Ok(changes)
}

fn delete(scratch: &mut Deck, at: &str, language: Language) -> Result<Vec<Change>, CommandError> {
    let deck = scratch.model();
    let (edit, before) = match spot(deck, at)? {
        Spot::Slide(id) => {
            let slide = deck.slide(id).map_err(|error| message(&error))?;
            (deck.remove_slide(id), slide.title())
        }
        Spot::Shape(slide, id) => {
            let shape = deck.shape(slide, id).map_err(|error| message(&error))?;
            let text = match shape.plain_text() {
                text if text.is_empty() => shape.name.clone(),
                text => text,
            };
            (deck.remove_shape(slide, id), text)
        }
        _ => return Err(CommandError::unknown_address(at)),
    };
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(vec![Change {
        at: at.to_owned(),
        before,
        after: language.pick("удалено", "deleted").to_owned(),
        ..Change::default()
    }])
}

/// Место в списке по номеру с единицы.
pub(super) fn place(to: usize, count: usize) -> Result<usize, CommandError> {
    let index = to.checked_sub(1).filter(|index| *index < count);
    index.ok_or_else(|| {
        CommandError::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "номер места от 1 до {count}",
                "the position must be between 1 and {count}"
            )
        })
    })
}

fn move_slide(
    scratch: &mut Deck,
    at: &str,
    to: usize,
    section: Option<&str>,
) -> Result<Vec<Change>, CommandError> {
    let deck = scratch.model();
    let id = slide(deck, at)?;
    let index = place(to, deck.slides.len())?;
    let section = section
        .map(|section| super::sections::section(deck, section))
        .transpose()?;
    let show = |deck: &Presentation| {
        let index = deck.index_of(id).unwrap_or(0);
        let home = deck.section_of(index);
        match home.filter(|_| section.is_some()) {
            Some(home) => format!("{} ({})", index + 1, deck.sections[home].name),
            None => (index + 1).to_string(),
        }
    };
    step(scratch, at, show, |deck| match section {
        Some(section) => deck.move_slide_into(id, index, section),
        None => deck.move_slide(id, index),
    })
}

/// Имя «Фигура 3»: номер следует за уже занятыми.
pub(super) fn free_name(deck: &Presentation, slide: ro_slides::SlideId, kind: &str) -> String {
    let id = deck
        .slide(slide)
        .map_or(1, |slide| slide.free_id(ro_session::Lane::HOST).0 - 1);
    format!("{kind} {id}")
}

fn add_shape(
    scratch: &mut Deck,
    at: &str,
    kind: &str,
    rect: [f64; 4],
    text: &str,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let deck = scratch.model();
    let id = slide(deck, at)?;
    let frame = look::frame(rect);
    if let Some(kind) = DiagramKind::parse(kind) {
        return super::diagrams::add(scratch, id, kind, (frame, text), language);
    }
    let name = |kind: Phrase| free_name(deck, id, kind.get(language));
    let shape = match kind {
        "text" => Shape::text_box(&name(Phrase::new("Надпись", "TextBox")), frame, text),
        "arrow" => Shape::arrow(&name(Phrase::new("Стрелка", "Arrow")), frame),
        kind => {
            let geometry = look::geometry(kind)?;
            Shape::figure(geometry, &name(Phrase::new("Фигура", "Shape")), frame)
        }
    };
    let has_text = shape.text.is_some() && kind != "text" && !text.is_empty();
    if shape.kind == ShapeKind::Line && !text.is_empty() {
        return Err(CommandError::invalid(&Phrase::new(
            "у линии нет текста",
            "a line has no text",
        )));
    }
    let edit = deck.add_shape(id, shape);
    let selection = edit.as_ref().ok().and_then(|edit| edit.selection.clone());
    let changes = added(scratch, edit)?;
    if let Some(place) = selection
        .and_then(|known| known.place())
        .filter(|_| has_text)
    {
        let edit = scratch.model().set_text(place, text);
        scratch.commit(edit.map_err(|error| message(&error))?)?;
    }
    Ok(changes)
}

fn add_table(
    scratch: &mut Deck,
    at: &str,
    values: &[Vec<Value>],
    rect: Option<[f64; 4]>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let deck = scratch.model();
    let id = slide(deck, at)?;
    let (rows, columns) = (values.len(), values.iter().map(Vec::len).max().unwrap_or(0));
    if !(1..=75).contains(&rows) || !(1..=75).contains(&columns) {
        return Err(CommandError::invalid(&Phrase::new(
            "в таблице слайда от 1 до 75 строк и столбцов",
            "a slide table has between 1 and 75 rows and columns",
        )));
    }
    let frame = match rect {
        Some(rect) => look::frame(rect),
        None => deck.middle(deck.width * 8 / 10, deck.height / 2),
    };
    let name = free_name(deck, id, language.pick("Таблица", "Table"));
    let mut shape = Shape::new_table(&name, rows, columns, frame, &deck.table_style);
    if let Some(table) = &mut shape.table {
        for (row, line) in table.rows.iter_mut().zip(values) {
            for (cell, value) in row.cells.iter_mut().zip(line) {
                let text = super::super::cell_text(value, language);
                *cell = ro_slides::Cell::new("");
                cell.text = text
                    .split('\n')
                    .map(ro_slides::TextParagraph::plain)
                    .collect();
            }
        }
    }
    let edit = deck.add_shape(id, shape);
    added(scratch, edit)
}

struct Wanted<'a> {
    geometry: Option<&'a str>,
    fill: Option<&'a str>,
    line: Option<&'a str>,
    width: Option<f64>,
    dash: Option<&'a str>,
    shadow: Option<bool>,
}

fn set_look(
    scratch: &mut Deck,
    at: &str,
    wanted: Wanted<'_>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let fill = wanted.fill.map(look::fill).transpose()?;
    if let Some((slide, shape)) = super::diagrams::find(scratch.model(), at)? {
        let is_plain = wanted.line.is_none() && wanted.width.is_none() && wanted.dash.is_none();
        if !is_plain || wanted.shadow.is_some() {
            return Err(CommandError::invalid(&Phrase::new(
                "у схемы меняются вид и цвет",
                "a diagram takes a kind and a color",
            )));
        }
        let change = FigureChange {
            fill,
            geometry: wanted.geometry.map(str::to_owned),
            ..FigureChange::default()
        };
        return super::diagrams::change(scratch, (at, slide, shape), &change);
    }
    let line = wanted.line.map(look::fill).transpose()?;
    let width = wanted.width.map(look::width).transpose()?;
    let dash = wanted.dash.map(look::dash).transpose()?;
    let geometry = wanted.geometry.map(look::geometry).transpose()?;
    let mut summary: Vec<String> = Vec::new();
    let mut note = |name: Phrase, value: Option<String>| {
        if let Some(value) = value {
            summary.push(format!("{}: {value}", name.get(language)));
        }
    };
    let text = |value: Option<&str>| value.map(str::to_owned);
    note(Phrase::new("форма", "shape"), text(wanted.geometry));
    note(Phrase::new("заливка", "fill"), text(wanted.fill));
    note(Phrase::new("линия", "line"), text(wanted.line));
    note(
        Phrase::new("толщина", "width"),
        wanted.width.map(|width| width.to_string()),
    );
    note(Phrase::new("штрих", "dash"), text(wanted.dash));
    note(
        Phrase::new("тень", "shadow"),
        wanted.shadow.map(|on| super::on_off(on, language)),
    );
    let deck = scratch.model();
    let edit = match spot(deck, at)? {
        Spot::Cell(TextPlace { slide, shape, cell }) => {
            let is_plain = geometry.is_none() && line.is_none() && wanted.shadow.is_none();
            if !is_plain || width.is_some() || dash.is_some() {
                return Err(CommandError::invalid(&Phrase::new(
                    "у ячейки меняется только заливка",
                    "only the fill of a cell can be changed",
                )));
            }
            deck.change_cell(slide, shape, cell.unwrap_or_default(), |cell| {
                cell.fill = fill.or_else(|| cell.fill.take());
            })
        }
        Spot::Shape(slide, shape) => {
            let mut edit = deck.set_look(slide, shape, |look| {
                if let Some(fill) = fill {
                    look.fill = fill;
                }
                if let Some(line) = line {
                    let is_new = look.line.is_none();
                    look.line.fill = line;
                    if is_new && width.is_none() {
                        look.line.width = Line::default().width;
                    }
                }
                if let Some(width) = width {
                    look.line.width = width;
                }
                if let Some(dash) = dash {
                    look.line.dash = dash;
                }
                if let Some(on) = wanted.shadow {
                    look.change(&LookChange::Shadow(on));
                }
            });
            if let Some(geometry) = geometry {
                if deck
                    .shape(slide, shape)
                    .is_ok_and(|shape| shape.kind != ShapeKind::Figure)
                {
                    return Err(CommandError::invalid(&Phrase::new(
                        "форму меняют только у фигуры",
                        "only a figure can change its shape",
                    )));
                }
                scratch.commit(edit.map_err(|error| message(&error))?)?;
                let label = Phrase::new("Форма", "Shape");
                let deck = scratch.model();
                edit = deck.change_shape(slide, shape, label, |shape| shape.geometry = geometry);
            }
            edit
        }
        _ => return Err(CommandError::unknown_address(at)),
    };
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(vec![Change {
        at: at.to_owned(),
        before: String::new(),
        after: summary.join(", "),
        ..Change::default()
    }])
}
