//! Свойства фигуры, таблицы и слайда.

pub(super) mod comments;
pub(crate) mod frame;
pub(crate) mod gallery;
pub(crate) mod motion;
pub(crate) mod page;
mod shows;
mod table;

use egui::{TextEdit, Ui};
use ro_documents::OpenDocument;
use ro_i18n::{Language, tr};
use ro_shell::actions::{self, FigureAction, SlideAction};
use ro_shell::{Action, TextState};
use ro_slides::shapes::Theme;
use ro_slides::{PageKind, Selection, Shape, ShapeId, ShapeKind, Slide, SlideId, SlidesSession};
use ro_view_kit::{Icon, Kit, illustrated};

use super::comments::{Editor, title};
use super::figure::LookEdit;
use super::look::{self, Subject, label};
use super::text::font;
use super::{effects, heading};
use crate::request::Request;
use crate::toolbar::anchors;
use crate::views::View;

pub use shows::Shows;

/// Что панель слайдов меняет сама, без просьб к окну.
pub struct Desk<'a> {
    pub view: Option<&'a mut View>,
    pub comments: &'a mut Editor,
    pub author: &'a str,
    pub shows: &'a mut Shows,
    pub motion: &'a mut bool,
}

/// Просьба выполнить действие презентации.
fn ask(output: &mut Vec<Request>, action: SlideAction) {
    output.push(Action::from(action).into());
}

pub fn show(
    ui: &mut Ui,
    kit: &Kit,
    (document, session): (&OpenDocument, &SlidesSession),
    editable: bool,
    state: &TextState,
    desk: Desk<'_>,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let (deck, selection) = (session.model(), session.selection());
    let Ok(slide) = deck.slide(selection.slide) else {
        return;
    };
    let theme = &*deck.theme(slide);
    let view = desk.view.and_then(|view| match view {
        View::Slides(view) => Some(&mut **view),
        _ => None,
    });
    let called = if desk.comments.take_call() {
        Some(Page::Comments)
    } else if std::mem::take(desk.motion) {
        Some(Page::Motion)
    } else {
        desk.shows.is_called().then_some(Page::Slide)
    };
    let mut before_comments = view.as_ref().and_then(|v| v.inspector_before_comments);
    let page = pages(ui, language, slide, selection, called, &mut before_comments);
    let chosen = view.as_ref().and_then(|view| view.chosen(session));
    let chosen = chosen.unwrap_or_else(|| match selection.slide.is_page() {
        true => Vec::new(),
        false => vec![selection.slide],
    });
    let is_page = slide.id.is_page();
    if let Some(view) = view {
        // Номера шагов видны рядом с фигурами, пока открыт список анимации.
        view.shows_steps = page == Page::Motion;
        view.shows_comments = page == Page::Comments;
        view.inspector_before_comments = before_comments;
        if page == Page::Slide {
            frame::guides(ui, language, &mut view.guides, deck.width, deck.height);
        }
    }
    ui.add_enabled_ui(editable, |ui| match page {
        Page::Format => {
            format(ui, kit, (document, session), slide, theme, state, output);
        }
        Page::Slide => {
            page::show(ui, language, deck, slide, theme, output);
            if !is_page {
                motion::transition(ui, language, slide, output);
            }
            ui.add_space(6.0);
            shows::show(ui, language, deck, &chosen, desk.shows, output);
        }
        Page::Motion => motion::show(ui, language, slide, selection, output),
        Page::Comments => {
            let shape = selection.shape;
            let author = desk.author;
            comments::show(
                ui,
                kit,
                desk.comments,
                deck,
                slide,
                shape,
                (author, editable),
                output,
            );
        }
    });
}

/// Страница панели.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Format,
    Slide,
    Motion,
    Comments,
}

/// Правка общей панели вида как действие презентации.
fn restyle(edit: LookEdit, output: &mut Vec<Request>) {
    let action = match edit {
        LookEdit::Geometry(name) => SlideAction::Geometry(name),
        LookEdit::Fill(fill) => SlideAction::Fill(fill),
        LookEdit::Line(fill) => SlideAction::Line(fill),
        LookEdit::Dash(dash) => SlideAction::Dash(dash),
        LookEdit::Arrows(head, tail) => SlideAction::Arrows(head, tail),
        // Число меняют клавиатурой и указателем: правка уже закончена.
        LookEdit::Width(width) => {
            return output.push(Request::Commit(SlideAction::LineWidth(width).into()));
        }
        LookEdit::Effect(change) => SlideAction::Look(change),
    };
    ask(output, action);
}

/// Вкладки панели. Пока пользователь не выбрал иное, у фигуры видны её
/// свойства, а без неё — свойства слайда.
/// `called` — страница, которую просит показать команда.
fn pages(
    ui: &mut Ui,
    language: Language,
    slide: &Slide,
    selection: &Selection,
    called: Option<Page>,
    before_comments: &mut Option<bool>,
) -> Page {
    let id = ui.scope_id().with("slide page");
    let is_pattern = selection.slide.is_page();
    if is_pattern || called.is_some() {
        *before_comments = None;
    }
    if let Some(page) = called.filter(|page| !is_pattern || *page == Page::Slide) {
        let called = (page, selection.shape);
        ui.data_mut(|data| data.insert_temp(id, called));
    }
    let known = ui.data(|data| data.get_temp::<(Page, Option<ShapeId>)>(id));
    let usual = match selection.shape {
        Some(_) => Page::Format,
        None => Page::Slide,
    };
    let current = match known {
        // Временный просмотр не меняет запомненную вкладку.
        _ if before_comments.is_some() => Page::Comments,
        Some((page @ (Page::Motion | Page::Comments), _)) if !is_pattern => page,
        // Выбор другой фигуры возвращает её свойства.
        Some((Page::Slide, shape)) if shape == selection.shape => Page::Slide,
        _ => usual,
    };
    let comments = title(language, slide.comments.len());
    let titles = [
        (Page::Format, language.pick("Формат", "Format")),
        (
            Page::Slide,
            match selection.slide.kind() {
                PageKind::Slide => language.pick("Слайд", "Slide"),
                PageKind::Layout(_) => language.pick("Макет", "Layout"),
                PageKind::Master(_) => language.pick("Образец", "Master"),
            },
        ),
        (Page::Motion, language.pick("Анимация", "Animation")),
        (Page::Comments, comments.as_str()),
    ];
    let mut picked = current;
    ui.horizontal_wrapped(|ui| {
        for (page, title) in titles {
            let is_open = match page {
                Page::Format => selection.shape.is_some(),
                Page::Slide => true,
                Page::Motion | Page::Comments => !is_pattern,
            };
            let button = egui::Button::selectable(page == current, title);
            if ui.add_enabled(is_open, button).clicked() {
                *before_comments = None;
                picked = page;
                ui.data_mut(|data| data.insert_temp(id, (page, selection.shape)));
            }
        }
    });
    ui.add_space(4.0);
    picked
}

/// Свойства выделенных фигур.
fn format(
    ui: &mut Ui,
    kit: &Kit,
    (document, session): (&OpenDocument, &SlidesSession),
    slide: &Slide,
    theme: &Theme,
    state: &TextState,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    let (deck, selection) = (session.model(), session.selection());
    let Some(shape) = selection.shape.and_then(|shape| slide.shape(shape).ok()) else {
        return;
    };
    let is_single = selection.others.is_empty();
    if is_single {
        ui.label(&shape.name);
        frame::show(ui, language, shape.frame, output);
        if shape.kind == ShapeKind::Picture && shape.track.is_none() {
            if shape
                .resource
                .as_deref()
                .is_some_and(ro_slides::shapes::raster_resource)
            {
                super::crop::replace(ui, language, output);
            }
            crop(ui, language, shape, output);
        }
    } else {
        let count = selection.others.len() + 1;
        ui.label(tr!(
            language,
            "Выделено фигур: {count}",
            "Shapes selected: {count}"
        ));
    }
    if let Some(track) = &shape.track {
        let kind = match track.is_video {
            true => language.pick("Видео", "Video"),
            false => language.pick("Звук", "Audio"),
        };
        ui.horizontal(|ui| {
            label(ui, kind);
            if ui
                .add(illustrated(
                    Icon::Play,
                    language.pick("Воспроизвести", "Play"),
                ))
                .clicked()
            {
                output.push(Request::PlayTrack(slide.id, shape.id));
            }
        });
    }
    let kinds = [ShapeKind::Figure, ShapeKind::Line, ShapeKind::Picture];
    if kinds.contains(&shape.kind) {
        style(ui, language, theme, shape, output);
    }
    if shape.text.is_some() || shape.table.is_some() {
        text(ui, kit, shape, selection.cell, state, output);
    }
    if let Some(own) = &shape.table {
        let can = |action: SlideAction| actions::is_available(document, &action.into());
        table::show(ui, language, deck, own, selection.cell, &can, output);
    }
    if is_single {
        description(ui, language, shape, slide.id, output);
    }
    if is_single && let Some(own) = &shape.diagram {
        ui.push_id(("diagram", slide.id.0, shape.id.0), |ui| {
            if let Some(change) = super::diagram::show(ui, kit, theme, own) {
                let action = Action::Figure(FigureAction::Change(Box::new(change)));
                output.push(Request::Commit(action));
            }
        });
    }
    if is_single {
        chart(ui, kit, slide.id, shape, output);
    }
}

fn text(
    ui: &mut Ui,
    kit: &Kit,
    shape: &Shape,
    cell: Option<(usize, usize)>,
    state: &TextState,
    output: &mut Vec<Request>,
) {
    let language = kit.language;
    font(ui, kit, state, output);
    let own = match (cell, &shape.table) {
        (Some(at), Some(table)) => table.cell(at).map(|cell| cell.anchor),
        (None, Some(_)) => None,
        (_, None) => Some(shape.anchor),
    };
    let Some(current) = own else {
        return;
    };
    label(ui, language.pick("По высоте", "Vertically"));
    let mut anchor = current;
    if crate::buttons::strip(ui, &mut anchor, anchors(language)) {
        ask(output, SlideAction::Anchor(anchor));
    }
}

/// Описание для программ чтения с экрана. Записывается в конце набора.
fn description(
    ui: &mut Ui,
    language: Language,
    shape: &Shape,
    slide: ro_slides::SlideId,
    output: &mut Vec<Request>,
) {
    if matches!(shape.kind, ShapeKind::Line) {
        return;
    }
    let title = language.pick("Описание для незрячих", "Alt text");
    heading(ui, title);
    let id = ui.scope_id().with(("description", slide.0, shape.id.0));
    let kept = ui.data(|data| data.get_temp::<String>(id));
    let mut text = kept.unwrap_or_else(|| shape.description.clone());
    let hint = language.pick("Что изображено", "What is shown");
    let field = TextEdit::multiline(&mut text)
        .id(id.with("field"))
        .hint_text(hint)
        .desired_rows(2)
        .desired_width(f32::INFINITY);
    let field = ui.add(field);
    field.widget_info(|| {
        let mut info = egui::WidgetInfo::text_edit(true, &text, &text, hint);
        info.label = Some(title.to_owned());
        info
    });
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
        return;
    }
    ui.data_mut(|data| data.remove::<String>(id));
    if field.lost_focus() && text != shape.description {
        let action = SlideAction::Description(text);
        output.push(Request::Commit(action.into()));
    }
}

fn chart(ui: &mut Ui, kit: &Kit, slide: SlideId, shape: &Shape, output: &mut Vec<Request>) {
    if let Some(chart) = &shape.chart {
        ui.push_id(("chart", slide.0, shape.id.0), |ui| {
            super::chart::embedded(ui, kit, (chart, shape.chart_source.is_some()), output);
        });
    }
}

pub(crate) fn crop(ui: &mut Ui, language: Language, shape: &Shape, output: &mut Vec<Request>) {
    if let Some(value) = super::crop::correction(ui, language, shape.tone.correction) {
        output.push(Request::Commit(SlideAction::CorrectPicture(value).into()));
    }
    let c = shape.crop;
    if let Some(sides) = super::crop::show(ui, language, [c.left, c.top, c.right, c.bottom], false)
    {
        output.push(Request::Commit(SlideAction::CropPicture(sides).into()));
    }
}

pub(crate) fn style(
    ui: &mut Ui,
    language: Language,
    theme: &Theme,
    shape: &Shape,
    output: &mut Vec<Request>,
) {
    let subject = Subject {
        geometry: &shape.geometry,
        look: &shape.look,
        is_line: shape.kind == ShapeKind::Line,
        has_form: shape.kind == ShapeKind::Figure,
    };
    let mut edits = Vec::new();
    look::show(ui, language, theme, &subject, &mut edits);
    effects::show(ui, language, theme, &shape.look, &mut edits);
    for edit in edits {
        restyle(edit, output);
    }
}
