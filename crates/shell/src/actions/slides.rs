//! Действия в презентации.

use std::collections::BTreeSet;

use ro_i18n::{Language, Localize, Phrase};
use ro_slides::figures::Diagram;
use ro_slides::shapes::{
    Arrow, ArrowKind, Backdrop, Color, Dash, Fill, Geometry, Look, LookChange, Slot, Theme,
};
use ro_slides::{
    Align as TextAlign, Anchor, Bullet, CommentEdit, EMU_PER_POINT, Edge, EditError, Frame,
    HolderKind, LayoutId, Lettering, Media, Operation, Order, PageKind, Placeholder, Presentation,
    Preset, Recording, Selection, Shape, ShapeId, ShapeKind, ShowOptions, Slide, SlideId,
    SlidesSession, SlidesTransaction, Start, TableParts, TextPlace, TextSpan, TextStyle, Timing,
    Transition,
};

use super::{Action, Align, ChartAction, FigureAction, Line, ListKind, TextState, unsuitable};

/// Действия, которые есть только у презентации.
#[derive(Debug, Clone, PartialEq)]
pub enum SlideAction {
    /// Новый слайд после выбранного. Без макета подбирается подходящий.
    Add(Option<LayoutId>),
    Duplicate,
    Remove,
    /// Переносит слайд на место с этим номером.
    Move(SlideId, usize),
    /// Переносит или копирует группу слайдов в промежуток.
    Transfer {
        slides: BTreeSet<usize>,
        slot: usize,
        section: Option<usize>,
        is_copy: bool,
    },
    /// Сдвигает выбранный слайд на столько мест.
    Shift(isize),
    /// Начинает секцию с выбранного слайда.
    AddSection,
    /// Убирает секцию, слайды остаются. `None` — секция выбранного слайда.
    RemoveSection(Option<usize>),
    /// Сдвигает секцию вместе со слайдами на столько мест.
    ShiftSection(Option<usize>, isize),
    Layout(LayoutId),
    /// Новый макет после выбранного.
    AddLayout,
    DuplicateLayout,
    RemoveLayout,
    RenameLayout(SlideId, String),
    /// Новый заполнитель на макете.
    Holder(HolderKind),
    /// `None` возвращает фон макета.
    Background(Option<Backdrop>),
    Theme(Box<Theme>),
    Notes(SlideId, String),
    /// Правка обсуждений слайда.
    Comment(SlideId, CommentEdit),
    /// Готовая фигура по имени DrawingML.
    Shape(&'static str),
    TextBox,
    Arrow,
    Table(usize, usize),
    Order(Order),
    CropPicture([i32; 4]),
    CorrectPicture(ro_slides::shapes::Correction),
    Align(Edge),
    /// Равные промежутки по горизонтали или по вертикали.
    Distribute(bool),
    Group,
    Ungroup,
    /// Меняет форму выбранной фигуры.
    Geometry(&'static str),
    Fill(Fill),
    Line(Fill),
    LineWidth(i64),
    Dash(Dash),
    /// Наконечники в начале и в конце линии.
    Arrows(Option<ArrowKind>, Option<ArrowKind>),
    /// Тень, свечение, отражение, края, скос, глубина или камера.
    Look(LookChange),
    Anchor(Anchor),
    Font(String),
    /// Цвет текста: из темы или свой.
    TextColor(Color),
    Description(String),
    TableStyle(String),
    TableParts(TableParts),
    /// Новая строка или столбец перед выбранной ячейкой или за ней.
    InsertLine(Line, bool),
    /// Объединяет ячейку с соседней справа или снизу.
    MergeCell(bool),
    SplitCell,
    /// Новый эффект выделенным фигурам. С признаком — по абзацам.
    AddEffect(&'static Preset, bool),
    ChangeEffect(usize, EffectChange),
    RemoveEffect(usize),
    /// Эффект начинается щелчком по фигуре. `None` — в общем порядке.
    Trigger(usize, Option<ShapeId>),
    MoveEffect(usize, usize),
    /// Переход к слайду. С признаком — ко всем слайдам.
    Transition(Option<Transition>, bool),
    Show(ShowAction),
}

/// Настройка показа и правка произвольных показов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShowAction {
    Options(ShowOptions),
    Add(String, Vec<SlideId>),
    Rename(u32, String),
    Slides(u32, Vec<SlideId>),
    Remove(u32),
    /// Время слайдов после репетиции и записанный голос.
    Record(Vec<Timing>, Vec<(SlideId, Recording)>),
    ClearTimings,
    ClearVoices,
}

/// Настройка эффекта.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectChange {
    Start(Start),
    /// Миллисекунды.
    Delay(u32),
    Duration(u32),
    Variant(u32),
    /// Текст по словам или буквам. `None` — целиком.
    Letters(Option<Lettering>),
}

/// Размер новой фигуры в пунктах.
const SIZE: (i64, i64) = (180, 120);

pub(super) fn run(
    session: &mut SlidesSession,
    action: &Action,
    language: Language,
    gesture: Option<ro_session::MergeKey>,
) -> Result<(), String> {
    if *action == Action::SelectAll {
        select_all(session);
        return Ok(());
    }
    if let Action::Chart(action) = action {
        let edit =
            chart_action(session, action, language).unwrap_or_else(|| Err(unsuitable(language)))?;
        return session
            .commit(edit)
            .map_err(|error| error.localize(language));
    }
    let edit = match action {
        Action::Figure(action) => diagram_action(session, action, language),
        Action::Slide(action) => slide_action(session, action, language),
        other => plain_action(session, other),
    };
    let edit = edit.ok_or_else(|| unsuitable(language))?;
    let edit = edit.map_err(|error| error.localize(language))?;
    if edit.operations.is_empty() {
        return Ok(());
    }
    let result = super::commit_step(session, edit, gesture);
    result.map_err(|error| error.localize(language))
}

type Edit = Result<SlidesTransaction, EditError>;

/// Действия, общие с другими редакторами. `None` — для этого выделения смысла
/// нет.
fn plain_action(session: &SlidesSession, action: &Action) -> Option<Edit> {
    let deck = session.model();
    let selection = session.selection().clone();
    let current = state(session);
    let style = |change: &dyn Fn(&mut TextStyle)| {
        let place = selection.place()?;
        Some(restyle(deck, place, &selection, change))
    };
    let reshape = |change: &dyn Fn(&mut ro_slides::TextParagraph)| {
        let place = selection.place()?;
        let span = match selection.text {
            Some(span) => span,
            None => deck.whole(place).ok()?,
        };
        Some(deck.reshape(place, &span, change))
    };
    match action {
        Action::Delete => match (selection.text, selection.shape) {
            (Some(span), _) if !span.is_caret() => Some(deck.delete_backward(&selection)),
            (None, Some(_)) => Some(deck.remove_shapes(selection.slide, &selection.all())),
            _ => None,
        },
        Action::Bold => style(&|style| style.bold = Some(!current.bold)),
        Action::Italic => style(&|style| style.italic = Some(!current.italic)),
        Action::Underline => style(&|style| style.underline = Some(!current.underline)),
        Action::Strike => style(&|style| style.strike = Some(!current.strike)),
        Action::Size(points) => {
            let size = (points * 100.0).round().clamp(100.0, 400_000.0) as u32;
            style(&|style| style.centipoints = Some(size))
        }
        Action::Color(color) => style(&|style| style.color = Some(Color::rgb(*color))),
        Action::Align(align) => {
            let align = match align {
                Align::Start => TextAlign::Start,
                Align::Center => TextAlign::Center,
                Align::End => TextAlign::End,
                Align::Justify => TextAlign::Justify,
            };
            reshape(&|line| line.align = Some(align))
        }
        Action::List(kind) => {
            let kind = if current.list == *kind {
                ListKind::None
            } else {
                *kind
            };
            reshape(&|line| {
                line.set_bullet(match kind {
                    ListKind::None => None,
                    ListKind::Bullets => Some(Bullet::Text("•".into())),
                    ListKind::Numbers => Some(Bullet::Number("%.".into())),
                });
            })
        }
        Action::Background(color) => {
            let fill = color.map_or(Fill::None, |color| Fill::Solid(Color::rgb(color)));
            fill_shape(deck, &selection, fill)
        }
        Action::SetFrame(frame) => Some(deck.set_frame(selection.slide, selection.shape?, *frame)),
        Action::ToggleHidden => Some(
            deck.slide(selection.slide)
                .map(|slide| deck.set_hidden(selection.slide, !slide.hidden)),
        ),
        Action::Insert(line) | Action::Remove(line) => {
            let (slide, shape) = (selection.slide, selection.shape?);
            let (row, column) = selection.cell?;
            let edit = match (action, line) {
                (Action::Insert(_), Line::Rows) => deck.insert_row(slide, shape, row),
                (Action::Insert(_), Line::Columns) => deck.insert_column(slide, shape, column),
                (_, Line::Rows) => deck.remove_row(slide, shape, row),
                (_, Line::Columns) => deck.remove_column(slide, shape, column),
            };
            Some(edit.map(|edit| stay(edit, *line, (row, column))))
        }
        _ => None,
    }
}

/// Кегль надписей новой диаграммы в сотых долях пункта.
const CHART_TEXT: u32 = 1400;

fn chart_action(
    session: &SlidesSession,
    action: &ChartAction,
    language: Language,
) -> Option<Result<SlidesTransaction, String>> {
    let (deck, selection) = (session.model(), session.selection());
    let slide = deck.slide(selection.slide).ok()?;
    let theme = deck.theme(slide);
    let edit = match action {
        ChartAction::Add(kind) => {
            let made = match super::chart::create(*kind, (&theme, CHART_TEXT), language) {
                Ok(made) => made,
                Err(reason) => return Some(Err(reason)),
            };
            let title = Phrase::new("Диаграмма", "Chart");
            let title = free_name(Some(slide), title, language);
            let frame = deck.middle(deck.width * 8 / 10, deck.height * 6 / 10);
            let frame = free_place(Some(slide), frame);
            deck.add_shape(slide.id, Shape::new_chart(&title, frame, made))
        }
        _ => {
            let shape = selection.shape?;
            let (chart, source) = deck.chart(slide.id, shape)?;
            match super::chart::change((chart, source), action, &theme, language)? {
                Ok(made) => deck.set_chart(slide.id, shape, made),
                Err(reason) => return Some(Err(reason)),
            }
        }
    };
    Some(edit.map_err(|error| error.localize(language)))
}

/// Схема SmartArt. Прочие фигуры у слайда свои.
fn diagram_action(
    session: &SlidesSession,
    action: &FigureAction,
    language: Language,
) -> Option<Edit> {
    let (deck, selection) = (session.model(), session.selection());
    match action {
        FigureAction::Diagram(kind) => {
            let slide = deck.slide(selection.slide).ok()?;
            let name = free_name(Some(slide), Phrase::new("Схема", "Diagram"), language);
            let frame = deck.middle(deck.width * 8 / 10, deck.height * 6 / 10);
            let frame = free_place(Some(slide), frame);
            let shape = Shape::new_diagram(&name, frame, Diagram::new(*kind));
            Some(deck.add_shape(slide.id, shape))
        }
        FigureAction::Change(change) => {
            Some(deck.change_diagram(selection.slide, selection.shape?, change))
        }
        _ => None,
    }
}

/// Названная секция или секция выбранного слайда.
fn section_or_own(session: &SlidesSession, section: Option<usize>) -> Option<usize> {
    let deck = session.model();
    let own = || deck.section_of(deck.index_of(session.selection().slide).ok()?);
    let found = section.or_else(own)?;
    (found < deck.sections.len()).then_some(found)
}

fn slide_action(session: &SlidesSession, action: &SlideAction, language: Language) -> Option<Edit> {
    let deck = session.model();
    let selection = session.selection().clone();
    let slide = selection.slide;
    let known = deck.slide(slide).ok();
    let add = |shape: Shape| {
        known?;
        Some(deck.add_shape(slide, shape))
    };
    let named = |kind: Phrase| free_name(known, kind, language);
    let frame = |width: i64, height: i64| {
        let frame = deck.middle(width * EMU_PER_POINT, height * EMU_PER_POINT);
        free_place(known, frame)
    };
    let shape = selection.shape;
    let change = |label: Phrase, change: &dyn Fn(&mut Shape)| {
        Some(deck.change_shape(slide, shape?, label, change))
    };
    let look = |change: &dyn Fn(&mut Look)| each_look(deck, &selection, change);
    match action {
        SlideAction::Add(layout) => {
            let after = match known {
                // С макета новый слайд уходит в конец и берёт этот макет.
                Some(page) if page.id.is_page() => deck.slides.last().map(|slide| slide.id),
                known => known.map(|slide| slide.id),
            };
            let own = match slide.kind() {
                PageKind::Layout(layout) => known.map(|_| layout),
                _ => None,
            };
            let layout = layout.or(own).unwrap_or_else(|| deck.next_layout(after));
            Some(deck.add_slide(after, layout))
        }
        SlideAction::Duplicate => match shape {
            Some(_) if selection.text.is_none() => {
                let all = selection.all().into_iter();
                let shapes: Vec<Shape> = all
                    .filter_map(|id| deck.shape(slide, id).ok().cloned())
                    .collect();
                Some(deck.paste_shapes(slide, &shapes))
            }
            _ => Some(deck.duplicate_slide(slide)),
        },
        SlideAction::Remove => Some(deck.remove_slide(slide)),
        SlideAction::Move(slide, to) => Some(deck.move_slide(*slide, *to)),
        SlideAction::Transfer {
            slides,
            slot,
            section,
            is_copy,
        } => Some(deck.transfer_slides(slides, *slot, *section, *is_copy)),
        SlideAction::Shift(step) => {
            let index = deck.index_of(slide).ok()?;
            Some(deck.move_slide(slide, index.saturating_add_signed(*step)))
        }
        SlideAction::AddSection => {
            let name = language.pick("Секция без названия", "Untitled Section");
            let rest = language.pick("Секция по умолчанию", "Default Section");
            Some(deck.add_section(slide, name, rest))
        }
        SlideAction::RemoveSection(section) => {
            Some(deck.remove_section(section_or_own(session, *section)?))
        }
        SlideAction::ShiftSection(section, step) => {
            let section = section_or_own(session, *section)?;
            let to = section.checked_add_signed(*step)?;
            Some(deck.move_section(section, to))
        }
        SlideAction::Show(action) => Some(match action {
            ShowAction::Options(options) => deck.set_show_options(*options),
            ShowAction::Add(name, slides) => {
                deck.add_custom_show(name, slides).map(|(_, edit)| edit)
            }
            ShowAction::Rename(id, name) => deck.change_custom_show(*id, Some(name), None),
            ShowAction::Slides(id, slides) => deck.change_custom_show(*id, None, Some(slides)),
            ShowAction::Remove(id) => deck.remove_custom_show(*id),
            ShowAction::Record(timings, voices) => {
                deck.record_show(timings, voices, language.pick("Голос", "Narration"))
            }
            ShowAction::ClearVoices => Ok(deck.clear_voices()),
            ShowAction::ClearTimings => Ok(deck.clear_timings()),
        }),
        SlideAction::Layout(layout) => Some(deck.set_layout(slide, *layout)),
        SlideAction::AddLayout => {
            let name = language.pick("Свой макет", "Custom Layout");
            Some(deck.add_layout(slide, name))
        }
        SlideAction::DuplicateLayout => Some(deck.duplicate_layout(slide)),
        SlideAction::RemoveLayout => Some(deck.remove_layout(slide)),
        SlideAction::RenameLayout(page, name) => Some(deck.rename_layout(*page, name)),
        SlideAction::Holder(kind) => {
            let edit = deck.add_holder(slide, *kind, None, language);
            Some(edit)
        }
        SlideAction::Background(background) => Some(deck.set_background(slide, background.clone())),
        SlideAction::InsertLine(line, is_after) => {
            let (shape, (row, column)) = (shape?, selection.cell?);
            let table = selected(session)?.table.as_ref()?;
            // За объединённой ячейкой — значит за всем блоком.
            let (across, down) = match is_after {
                true => table.cell((row, column))?.span,
                false => (0, 0),
            };
            let edit = match line {
                Line::Rows => deck.insert_row(slide, shape, row + down as usize),
                Line::Columns => deck.insert_column(slide, shape, column + across as usize),
            };
            Some(edit.map(|edit| stay(edit, *line, (row, column))))
        }
        SlideAction::MergeCell(is_right) => {
            let (shape, at) = (shape?, selection.cell?);
            let to = next_cell(selected(session)?, at, *is_right)?;
            Some(deck.merge_cells(slide, shape, at, to))
        }
        SlideAction::SplitCell => Some(deck.split_cell(slide, shape?, selection.cell?)),
        SlideAction::AddEffect(preset, by_paragraph) => {
            let shapes = selection.all();
            (!shapes.is_empty())
                .then(|| deck.add_effect(slide, &shapes, preset, None, *by_paragraph))
        }
        SlideAction::ChangeEffect(at, change) => {
            let edit = deck.change_effect(slide, *at, |effect| match change {
                EffectChange::Start(start) => effect.start = *start,
                EffectChange::Delay(delay) => effect.delay = *delay,
                EffectChange::Duration(duration) => effect.set_duration(*duration),
                EffectChange::Variant(variant) => effect.set_variant(*variant),
                EffectChange::Letters(letters) => effect.letters = *letters,
            });
            Some(edit.map(|edit| edit.select(selection)))
        }
        SlideAction::Trigger(at, trigger) => {
            let edit = deck.set_trigger(slide, *at, *trigger);
            Some(edit.map(|edit| edit.select(selection)))
        }
        SlideAction::RemoveEffect(at) => {
            let edit = deck.remove_effect(slide, *at);
            Some(edit.map(|edit| edit.select(selection)))
        }
        SlideAction::MoveEffect(from, to) => {
            let edit = deck.move_effect(slide, *from, *to);
            Some(edit.map(|edit| edit.select(selection)))
        }
        SlideAction::Transition(transition, everywhere) => {
            let edit = deck.set_transition(slide, transition.clone(), *everywhere);
            Some(edit.map(|edit| edit.select(selection)))
        }
        SlideAction::Theme(theme) => {
            let master = deck.master_index(known?)?;
            Some(deck.set_theme(master, theme))
        }
        SlideAction::Notes(slide, text) => Some(deck.set_notes(*slide, text)),
        SlideAction::Comment(slide, edit) => {
            let edit = deck.edit_comments(*slide, edit);
            Some(edit.map(|edit| edit.select(selection)))
        }
        SlideAction::Shape(name) => {
            let geometry = Geometry::preset(name);
            let is_open = geometry.is_open();
            let title = match is_open {
                true => named(Phrase::new("Линия", "Line")),
                false => named(Phrase::new("Фигура", "Shape")),
            };
            // Круг и квадрат удобнее получать правильными.
            let side = match *name {
                "ellipse" | "star5" | "heart" | "donut" | "sun" => (SIZE.1, SIZE.1),
                _ => SIZE,
            };
            let height = if is_open { 0 } else { side.1 };
            add(Shape::figure(geometry, &title, frame(side.0, height)))
        }
        SlideAction::TextBox => {
            let title = named(Phrase::new("Надпись", "TextBox"));
            let mut edit = add(Shape::text_box(&title, frame(240, 30), ""))?;
            // Каретка сразу внутри: надпись нужна ради текста.
            if let Ok(edit) = &mut edit
                && let Some(selection) = &mut edit.selection
            {
                selection.text = Some(TextSpan::default());
            }
            Some(edit)
        }
        SlideAction::Arrow => {
            let title = named(Phrase::new("Стрелка", "Arrow"));
            add(Shape::arrow(&title, frame(SIZE.0, 0)))
        }
        SlideAction::Table(rows, columns) => {
            let title = named(Phrase::new("Таблица", "Table"));
            let place = deck.middle(deck.width * 8 / 10, *rows as i64 * 370_840);
            let style = &deck.table_style;
            add(Shape::new_table(&title, *rows, *columns, place, style))
        }
        SlideAction::CorrectPicture(value) => {
            if !selection.others.is_empty() {
                return None;
            }
            Some(deck.correct_picture(slide, shape?, *value))
        }
        SlideAction::CropPicture(sides) => {
            if !selection.others.is_empty() {
                return None;
            }
            Some(deck.crop_picture(slide, shape?, *sides))
        }
        SlideAction::Order(order) => Some(deck.reorder_shape(slide, shape?, *order)),
        SlideAction::Ungroup => Some(deck.ungroup_shape(slide, shape?)),
        SlideAction::Geometry(name) => change(Phrase::new("Форма", "Shape"), &|shape| {
            shape.geometry = Geometry::preset(name);
        }),
        SlideAction::Fill(fill) => fill_shape(deck, &selection, fill.clone()),
        SlideAction::Line(fill) => look(&|look| look.line.fill = fill.clone()),
        SlideAction::LineWidth(width) => look(&|look| {
            look.line.width = *width;
            if look.line.is_none() {
                look.line.fill = Fill::Solid(Color::theme(Slot::Text1));
            }
        }),
        SlideAction::Dash(dash) => look(&|look| look.line.dash = *dash),
        SlideAction::Arrows(head, tail) => look(&|look| {
            look.line.head = head.map(Arrow::new);
            look.line.tail = tail.map(Arrow::new);
        }),
        SlideAction::Look(change) => look(&|look| look.change(change)),
        SlideAction::Align(edge) => Some(deck.align_shapes(slide, &selection.all(), *edge)),
        SlideAction::Distribute(is_horizontal) => {
            Some(deck.distribute_shapes(slide, &selection.all(), *is_horizontal))
        }
        SlideAction::Group => {
            let title = named(Phrase::new("Группа", "Group"));
            Some(deck.group_shapes(slide, &selection.all(), &title))
        }
        SlideAction::Anchor(anchor) => match selection.cell {
            Some(cell) => Some(deck.change_cell(slide, shape?, cell, |cell| {
                cell.anchor = *anchor;
            })),
            None => change(
                Phrase::new("Положение текста", "Text position"),
                &|shape| shape.body.anchor = Some(*anchor),
            ),
        },
        SlideAction::Font(name) => {
            let place = selection.place()?;
            Some(restyle(deck, place, &selection, &|style| {
                style.font = Some(name.clone());
            }))
        }
        SlideAction::TextColor(color) => {
            let place = selection.place()?;
            Some(restyle(deck, place, &selection, &|style| {
                style.color = Some(color.clone());
            }))
        }
        SlideAction::Description(text) => {
            change(Phrase::new("Описание", "Description"), &|shape| {
                shape.description.clone_from(text);
            })
        }
        SlideAction::TableStyle(id) => change(
            Phrase::new("Стиль таблицы", "Table style"),
            &|shape| {
                if let Some(table) = &mut shape.table {
                    table.style.clone_from(id);
                }
            },
        ),
        SlideAction::TableParts(parts) => change(
            Phrase::new("Стиль таблицы", "Table style"),
            &|shape| {
                if let Some(table) = &mut shape.table {
                    table.parts = *parts;
                }
            },
        ),
    }
}

fn fill_shape(deck: &Presentation, selection: &Selection, fill: Fill) -> Option<Edit> {
    match selection.cell {
        Some(cell) => Some(
            deck.change_cell(selection.slide, selection.shape?, cell, |cell| {
                cell.fill = Some(fill);
            }),
        ),
        None => each_look(deck, selection, &|look| look.fill = fill.clone()),
    }
}

/// Меняет вид всех выделенных фигур одним шагом отмены.
fn each_look(
    deck: &Presentation,
    selection: &Selection,
    change: &dyn Fn(&mut Look),
) -> Option<Edit> {
    let mut output: Option<SlidesTransaction> = None;
    for shape in selection.all() {
        let edit = match deck.set_look(selection.slide, shape, change) {
            Ok(edit) => edit,
            Err(error) => return Some(Err(error)),
        };
        match &mut output {
            Some(known) => known.operations.extend(edit.operations),
            None => output = Some(edit),
        }
    }
    let edit = output?;
    Some(Ok(edit.select(selection.clone())))
}

/// Имя вроде «Фигура 5»: номер следует за занятыми.
fn free_name(slide: Option<&Slide>, kind: Phrase, language: Language) -> String {
    let number = slide.map_or(1, |slide| slide.free_id(ro_session::Lane::HOST).0 - 1);
    format!("{} {number}", kind.get(language))
}

/// Новая фигура не ложится точно на прежнюю.
fn free_place(slide: Option<&Slide>, mut frame: Frame) -> Frame {
    let step = 12 * EMU_PER_POINT;
    let shapes = slide
        .map(|slide| slide.shapes.as_slice())
        .unwrap_or_default();
    while shapes
        .iter()
        .any(|known| (known.frame.x, known.frame.y) == (frame.x, frame.y))
    {
        frame = frame.offset(step, step);
    }
    frame
}

pub(super) fn is_available(session: &SlidesSession, action: &Action) -> bool {
    let selection = session.selection();
    let shape = selected(session);
    let has_text = match selection.cell {
        Some(_) => true,
        None => shape.is_some_and(|shape| shape.text.is_some()),
    };
    match action {
        Action::Bold
        | Action::Italic
        | Action::Underline
        | Action::Strike
        | Action::Size(_)
        | Action::Color(_)
        | Action::Align(_)
        | Action::List(_) => has_text,
        Action::SelectAll => {
            let slide = session.model().slide(selection.slide);
            has_text || slide.is_ok_and(|slide| !slide.shapes.is_empty())
        }
        Action::Delete => match selection.text {
            Some(span) => !span.is_caret(),
            None => shape.is_some(),
        },
        Action::Insert(_) | Action::Remove(_) => selection.cell.is_some(),
        Action::Background(_) => shape.is_some_and(can_fill),
        Action::SetFrame(_) => shape.is_some(),
        Action::Chart(ChartAction::Add(_)) => session.model().slide(selection.slide).is_ok(),
        Action::Chart(_) => shape.is_some_and(|own| own.chart_source.is_some()),
        Action::Figure(FigureAction::Diagram(_)) => session.model().slide(selection.slide).is_ok(),
        Action::Figure(FigureAction::Change(_)) => shape.is_some_and(|own| own.diagram.is_some()),
        Action::ToggleHidden => session.model().index_of(selection.slide).is_ok(),
        Action::Slide(action) => is_slide_action(session, action, shape, has_text),
        _ => false,
    }
}

fn can_fill(shape: &Shape) -> bool {
    matches!(
        shape.kind,
        ShapeKind::Figure | ShapeKind::Table | ShapeKind::Picture
    )
}

fn is_slide_action(
    session: &SlidesSession,
    action: &SlideAction,
    shape: Option<&Shape>,
    has_text: bool,
) -> bool {
    let deck = session.model();
    let selection = session.selection();
    let index = deck.index_of(selection.slide).ok();
    let is_page = selection.slide.is_page();
    let is_layout = matches!(selection.slide.kind(), PageKind::Layout(_));
    let kind = shape.map(|shape| shape.kind);
    match action {
        SlideAction::Add(_)
        | SlideAction::Notes(..)
        | SlideAction::Comment(..)
        | SlideAction::Move(..)
        | SlideAction::Show(_)
        | SlideAction::Transfer { .. } => true,
        SlideAction::Shift(step) => {
            let to = index.and_then(|index| index.checked_add_signed(*step));
            to.is_some_and(|to| to < deck.slides.len())
        }
        // Слайд, с которого секция уже начинается, оставил бы её пустой.
        SlideAction::AddSection => index.is_some_and(|index| {
            let own = deck
                .section_of(index)
                .and_then(|own| deck.section_range(own));
            own.is_none_or(|own| own.start != index)
        }),
        SlideAction::RemoveSection(section) => section_or_own(session, *section).is_some(),
        SlideAction::ShiftSection(section, step) => {
            let to = section_or_own(session, *section);
            let to = to.and_then(|section| section.checked_add_signed(*step));
            to.is_some_and(|to| to < deck.sections.len())
        }
        SlideAction::Duplicate => index.is_some() || shape.is_some(),
        SlideAction::Background(_)
        | SlideAction::Theme(_)
        | SlideAction::Shape(_)
        | SlideAction::TextBox
        | SlideAction::Arrow
        | SlideAction::Table(..) => deck.slide(selection.slide).is_ok(),
        SlideAction::AddLayout => is_page && deck.slide(selection.slide).is_ok(),
        SlideAction::DuplicateLayout => is_layout,
        SlideAction::RenameLayout(page, _) => matches!(page.kind(), PageKind::Layout(_)),
        // Макет со слайдами остаётся: сначала им выбирают другой.
        SlideAction::RemoveLayout => deck.remove_layout(selection.slide).is_ok(),
        SlideAction::Holder(kind) => {
            let edit = deck.add_holder(selection.slide, *kind, None, Language::English);
            is_page && edit.is_ok()
        }
        SlideAction::Remove
        | SlideAction::Layout(_)
        | SlideAction::ChangeEffect(..)
        | SlideAction::RemoveEffect(_)
        | SlideAction::Trigger(..)
        | SlideAction::MoveEffect(..)
        | SlideAction::Transition(..) => index.is_some(),
        SlideAction::CorrectPicture(_) | SlideAction::CropPicture(_) => {
            selection.others.is_empty()
                && shape.is_some_and(|s| s.kind == ShapeKind::Picture && s.track.is_none())
        }
        SlideAction::Order(_) | SlideAction::Description(_) | SlideAction::Align(_) => {
            shape.is_some()
        }
        SlideAction::AddEffect(..) => shape.is_some() && index.is_some(),
        SlideAction::Distribute(_) => selection.others.len() > 1,
        SlideAction::Group => !selection.others.is_empty(),
        SlideAction::Arrows(..) => kind == Some(ShapeKind::Line),
        SlideAction::Ungroup => kind == Some(ShapeKind::Group),
        SlideAction::Geometry(_) => kind == Some(ShapeKind::Figure),
        SlideAction::Fill(_) => shape.is_some_and(can_fill),
        SlideAction::Line(_)
        | SlideAction::LineWidth(_)
        | SlideAction::Dash(_)
        | SlideAction::Look(_) => matches!(
            kind,
            Some(ShapeKind::Figure | ShapeKind::Line | ShapeKind::Picture)
        ),
        SlideAction::Anchor(_) | SlideAction::Font(_) | SlideAction::TextColor(_) => has_text,
        SlideAction::TableStyle(_) | SlideAction::TableParts(_) => kind == Some(ShapeKind::Table),
        SlideAction::InsertLine(..) => kind == Some(ShapeKind::Table) && selection.cell.is_some(),
        SlideAction::MergeCell(is_right) => {
            let next = shape.zip(selection.cell);
            next.is_some_and(|(shape, at)| next_cell(shape, at, *is_right).is_some())
        }
        SlideAction::SplitCell => {
            let table = shape.and_then(|shape| shape.table.as_ref());
            let cell = table
                .zip(selection.cell)
                .and_then(|(table, at)| table.cell(at));
            cell.is_some_and(|cell| cell.span.0 > 1 || cell.span.1 > 1)
        }
    }
}

/// Оставляет выбранной ячейку в том же столбце после правки строк и в той же
/// строке после правки столбцов.
fn stay(
    mut edit: SlidesTransaction,
    line: Line,
    (row, column): (usize, usize),
) -> SlidesTransaction {
    let table = edit.operations.iter().find_map(|step| match step {
        Operation::ReplaceShape { shape, .. } => shape.table.as_ref(),
        _ => None,
    });
    let chosen = edit.selection.as_ref().and_then(|own| own.cell);
    let wanted = chosen.map(|chosen| match line {
        Line::Rows => (chosen.0, column),
        Line::Columns => (row, chosen.1),
    });
    // Закрытую объединением ячейку выбрать нельзя.
    let is_open = |cell: &(usize, usize)| {
        let known = table.and_then(|table| table.cell(*cell));
        known.is_some_and(|cell| !cell.is_covered)
    };
    let wanted = wanted.filter(is_open);
    if let (Some(selection), Some(wanted)) = (&mut edit.selection, wanted) {
        selection.cell = Some(wanted);
    }
    edit
}

/// Соседняя ячейка за объединённой, если она есть.
fn next_cell(
    shape: &Shape,
    (row, column): (usize, usize),
    is_right: bool,
) -> Option<(usize, usize)> {
    let table = shape.table.as_ref()?;
    let (across, down) = table.cell((row, column))?.span;
    let next = match is_right {
        true => (row, column + across.max(1) as usize),
        false => (row + down.max(1) as usize, column),
    };
    table.cell(next).map(|_| next)
}

fn selected(session: &SlidesSession) -> Option<&Shape> {
    let selection = session.selection();
    session
        .model()
        .shape(selection.slide, selection.shape?)
        .ok()
}

/// Во время правки выделяется весь текст, иначе — все фигуры слайда.
fn select_all(session: &mut SlidesSession) {
    let selection = session.selection().clone();
    let deck = session.model();
    let next = match (selection.text, selection.place()) {
        (Some(_), Some(place)) => deck.whole(place).ok().map(|whole| Selection {
            text: Some(whole),
            ..selection
        }),
        _ => deck.slide(selection.slide).ok().map(|slide| {
            let all = slide.shapes.iter().map(|shape| shape.id).collect();
            Selection::many(slide.id, all)
        }),
    };
    if let Some(next) = next {
        session.select(next);
    }
}

/// Без выделенного текста меняется вся фигура, одним шагом отмены.
fn restyle(
    deck: &Presentation,
    place: TextPlace,
    selection: &Selection,
    change: &dyn Fn(&mut TextStyle),
) -> Edit {
    let span = selection.text;
    let chosen = span.filter(|span| !span.is_caret());
    let whole = match chosen {
        Some(span) => span,
        None => deck.whole(place)?,
    };
    let mut edit = deck.restyle(place, &whole, change)?;
    // При групповом выделении сохраняем все фигуры. Иначе после первого
    // шага лента переключится и следующие шаги затронут только одну фигуру.
    if span.is_none() && place.cell.is_none() {
        for &shape in &selection.others {
            let other = TextPlace::new(place.slide, shape);
            if deck.paragraphs(other).is_ok_and(|text| !text.is_empty()) {
                let extra = deck.restyle(other, &deck.whole(other)?, change)?;
                edit.operations.extend(extra.operations);
            }
        }
    }
    edit.selection = Some(selection.clone());
    Ok(edit)
}

pub(super) fn state(session: &SlidesSession) -> TextState {
    let deck = session.model();
    let selection = session.selection();
    let (Some(shape), Some(place)) = (selected(session), selection.place()) else {
        return TextState::default();
    };
    let at = selection.text.map(|span| span.start()).unwrap_or_default();
    let text = deck.paragraphs(place).unwrap_or_default();
    let Some(paragraph) = text.get(at.paragraph) else {
        return TextState::default();
    };
    let Ok(slide) = deck.slide(selection.slide) else {
        return TextState::default();
    };
    let mut offset = 0;
    let run = paragraph.runs.iter().find(|run| {
        offset += run.text.len();
        offset > at.offset
    });
    let own = run.or(paragraph.runs.last()).map(|run| run.style.clone());
    let level = shape.levels.get(usize::from(paragraph.level));
    let mut base = level.map(|level| level.style.clone()).unwrap_or_default();
    if let (Some((row, column)), Some(table)) = (selection.cell, &shape.table) {
        let mut styles = deck.table_styles.iter();
        let style = styles.find(|style| style.id == table.style);
        base = table.look(style, row, column).style.over(&base);
    }
    let style = own.unwrap_or_default().over(&base);
    let align = paragraph.align.or(level.map(|level| level.align));
    let bullet = match &paragraph.bullet {
        Some(own) => own.clone(),
        None => level.and_then(|level| level.bullet.clone()),
    };
    let theme = &*deck.theme(slide);
    TextState {
        bold: style.bold == Some(true),
        italic: style.italic == Some(true),
        underline: style.underline == Some(true),
        strike: style.strike == Some(true),
        size: style.centipoints.map(|size| f64::from(size) / 100.0),
        color: style.color.map(|color| color.opaque(theme)),
        // Без своего имени текст набран основным шрифтом темы.
        font: theme
            .font(style.font.as_deref().unwrap_or("+mn-lt"))
            .map(str::to_owned),
        align: align.map(|align| match align {
            TextAlign::Center => Align::Center,
            TextAlign::End => Align::End,
            TextAlign::Justify => Align::Justify,
            TextAlign::Start => Align::Start,
        }),
        list: match bullet {
            None => ListKind::None,
            Some(Bullet::Text(_)) => ListKind::Bullets,
            Some(Bullet::Number(_)) => ListKind::Numbers,
        },
        ..TextState::default()
    }
}

/// Кладёт запись на слайд и ставит её в очередь показа.
pub(super) fn insert_recording(
    session: &mut SlidesSession,
    slide: SlideId,
    recording: &Recording,
    name: &str,
    language: Language,
) -> Result<(), String> {
    let deck = session.model();
    let frame = free_place(deck.slide(slide).ok(), deck.recording_frame(recording));
    let edit = deck.add_recording(slide, name, frame, recording, "");
    let edit = edit.map_err(|error| error.localize(language))?;
    let result = session.commit(edit);
    result.map_err(|error| error.localize(language))
}

/// Кладёт изображение на слайд: в пустой заполнитель или посередине.
pub(super) fn insert_picture(
    session: &mut SlidesSession,
    slide: SlideId,
    picture: ro_pdf::Picture,
    name: &str,
    language: Language,
) -> Result<(), String> {
    let deck = session.model();
    let known = deck.slide(slide).ok();
    let title = free_name(known, Phrase::new("Рисунок", "Picture"), language);
    let size = (picture.width, picture.height);
    // Пустое место для содержимого занимает изображение. На макете это место
    // для будущих слайдов, оно остаётся.
    let holder = known.filter(|slide| !slide.id.is_page());
    let holder = holder.and_then(|slide| {
        let mut all = slide.shapes.iter();
        all.find(|shape| {
            let kind = shape.placeholder();
            let is_body = matches!(kind, Some(Placeholder::Body | Placeholder::Other));
            is_body && shape.is_empty_holder()
        })
    });
    let area = holder.map(|shape| shape.frame);
    let frame = deck.picture_frame(size, picture.orientation, area);
    let media = Media {
        extension: match picture.data.starts_with(b"\x89PNG") {
            true => "png",
            false => "jpeg",
        },
        bytes: picture.data,
    };
    let edit = deck.add_picture(slide, &title, frame, media, name);
    let mut edit = edit.map_err(|error| error.localize(language))?;
    if let Some(holder) = holder {
        let removal = deck.remove_shape(slide, holder.id);
        let removal = removal.map_err(|error| error.localize(language))?;
        // Сначала вставка: её слой посчитан вместе с заполнителем.
        edit.operations.extend(removal.operations);
    }
    let result = session.commit(edit);
    result.map_err(|error| error.localize(language))
}

pub(super) fn copy(session: &SlidesSession) -> String {
    let selection = session.selection();
    let (Some(shape), Some(place)) = (selected(session), selection.place()) else {
        return String::new();
    };
    match selection.text {
        Some(span) if !span.is_caret() => session.model().selected_text(place, &span),
        Some(_) => String::new(),
        None => match &shape.table {
            Some(table) => {
                let rows = table.plain().into_iter().map(|row| row.join("\t"));
                rows.collect::<Vec<_>>().join("\n")
            }
            None => shape.plain_text(),
        },
    }
}

pub(super) fn paste(
    session: &mut SlidesSession,
    text: &str,
    language: Language,
) -> Result<(), String> {
    let selection = session.selection().clone();
    let deck = session.model();
    let edit = match (selection.place(), selection.text) {
        (Some(place), Some(span)) => deck.replace_span(place, &span, text),
        // Вне текста вставка создаёт надпись.
        _ => {
            let slide = deck.slide(selection.slide).ok();
            let name = free_name(slide, Phrase::new("Надпись", "TextBox"), language);
            let lines = text.lines().count().clamp(1, 20) as i64;
            let size = (360 * EMU_PER_POINT, lines * 24 * EMU_PER_POINT);
            let frame = free_place(slide, deck.middle(size.0, size.1));
            deck.add_shape(
                selection.slide,
                Shape::text_box(&name, frame, text.trim_end()),
            )
        }
    };
    let edit = edit.map_err(|error| error.localize(language))?;
    let result = session.commit(edit);
    result.map_err(|error| error.localize(language))
}
