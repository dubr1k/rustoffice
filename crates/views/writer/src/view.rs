use egui::{Context, CursorIcon, Pos2, Rect, Response, ScrollArea, Sense, Ui, Vec2, vec2};
use ro_i18n::{Language, Localize};
use ro_session::{DocumentId, Revision};
use ro_view_kit::{Kit, Pictures, SCREEN_PER_POINT, caret};
use ro_writer::{
    ControlKind, ControlValue, Document, EditError, Position, ReviewView, Selection, WriterSession,
    WriterTransaction,
};

use crate::layout::{Layout, Piece, Placed};
use crate::paint;
use crate::shape::Shaper;

use crate::paper::GAP;

mod fit;
mod gesture;

/// Вид одного документа: вёрстка, картинки и состояние ввода.
#[derive(Default)]
pub struct WriterView {
    /// Экранные знаки без изменения содержимого и вёрстки.
    pub formatting_marks: bool,
    pub focus_mode: bool,
    pub(crate) fit: fit::Fit,
    pub(crate) layout: Layout,
    pub(crate) pictures: Pictures,
    stamp: Option<Stamp>,
    gesture: Option<gesture::Gesture>,
    /// Горизонталь, которую каретка держит при движении вверх и вниз.
    pub(crate) goal: Option<f32>,
    /// Незавершённая композиция символов.
    pub(crate) preedit: String,
    /// Номер серии набора. Одна серия отменяется одним шагом.
    pub(crate) burst: u64,
    /// Выделение, которое уже видно на экране.
    pub(crate) seen: Option<Selection>,
    /// Где работают другие участники.
    pub(crate) others: Vec<(Selection, ro_view_kit::Person)>,
    /// Колонтитулы видимых страниц.
    pub(crate) heads: crate::heads::Heads,
    /// Отказ, который случился при обработке указателя.
    refused: Option<EditError>,
    /// Рисунки, диаграммы и фигуры на страницах.
    pub(crate) objects: crate::objects::Objects,
    /// Как показывать исправления.
    pub review: ReviewView,
    pub(crate) preview: Option<Box<crate::preview::Preview>>,
    /// Высота видимой части, для перехода на экран вверх и вниз.
    pub(crate) height: f32,
}

#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    document: DocumentId,
    revision: Revision,
    scale: f32,
    fonts: u64,
    pixels: f32,
}

impl Stamp {
    fn new(ctx: &Context, kit: &Kit, session: &WriterSession, scale: f32) -> Self {
        Self {
            document: session.id(),
            revision: session.revision(),
            scale,
            fonts: kit.fonts.generation(),
            pixels: ctx.pixels_per_point(),
        }
    }
}

pub struct WriterShown {
    /// Область документа. К ней окно привязывает контекстное меню.
    pub response: Response,
    pub error: Option<String>,
    /// Ссылка, по которой щёлкнули с Ctrl или Command.
    pub link: Option<String>,
}

/// Место на странице в точках экрана.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spot {
    pub page: usize,
    pub rect: Rect,
}

impl WriterView {
    /// При уходе с вкладки кандидат IME больше не относится к курсору.
    pub fn cancel_composition(&mut self) {
        self.preedit.clear();
    }

    /// Возвращает вид, в котором документ можно править.
    pub fn show_markup(&mut self) {
        self.review = ReviewView::Markup;
    }

    /// Показывает документ и принимает ввод. `resource` отдаёт картинку по
    /// имени части файла.
    pub fn show<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &mut WriterSession,
        zoom: f32,
        editable: bool,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) -> WriterShown {
        let language = kit.language;
        let id = ui.scope_id().with("writer");
        let mut error = None;
        match self.preview(ui, kit, session, zoom, resource) {
            Some(Ok(shown)) => return shown,
            Some(Err(reason)) => {
                self.review = ReviewView::Markup;
                error = Some(reason.localize(language));
            }
            None => {}
        }
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, kit.colors.canvas);
        if editable && let Err(reason) = self.band_bar(ui, kit, session, id) {
            error = Some(reason.localize(language));
        }
        let scale = self.page_zoom(ui, session, zoom) * SCREEN_PER_POINT;
        let pin = self.gesture_pin(ui, kit, session, scale);
        let map = self.projection();
        let preview = self.gesture.is_some();
        if !preview {
            self.update(ui.ctx(), kit, session, scale);
        }
        if !preview && ui.memory(|memory| memory.has_focus(id)) {
            ro_view_kit::keep_keys(ui, id);
            for input in ro_view_kit::read_input(ui) {
                let result = self.input(session, input, scale, editable);
                if let Err(reason) = result {
                    error = Some(reason.localize(language));
                }
                self.update(ui.ctx(), kit, session, scale);
            }
        }
        let area = ScrollArea::both().id_salt(id).auto_shrink(false);
        let zooming = pin.is_some();
        let area = self.align_page(area, ui.available_size(), pin);
        let shown = ro_view_kit::zoom_viewport(area, ui, zooming, |ui, viewport| {
            let display = self.display_canvas(viewport.size());
            self.height = viewport.height();
            let viewport = map.inverse() * viewport;
            self.track_page(viewport);
            let canvas = display / map.scaling;
            ui.set_min_size(display);
            let origin = ui.min_rect().min;
            let response = ui.interact(
                Rect::from_min_size(origin, display),
                id,
                Sense::click_and_drag(),
            );
            let on_ruler = editable
                && !self.focus_mode
                && ro_view_kit::ruler_drag(ui).is_some_and(|(from, _, _)| {
                    from.y < ui.clip_rect().top() + crate::paper::RULER_HEIGHT
                });
            let link = if on_ruler || preview {
                None
            } else {
                self.pointer(ui, session, &response, origin, canvas, (scale, editable))
            };
            if !preview {
                self.greet_shape(session);
                // Щелчок мог открыть колонтитул: рисовать нужно уже его.
                self.update(ui.ctx(), kit, session, scale);
            }
            describe(&response, session, language, editable);
            self.others = kit.people.known(session.guests());
            let layout_scale = self.layout_scale();
            let scene = paint::Scene {
                discussions: session.model().comment_ranges(),
                view: self,
                document: session.model(),
                selection: *session.selection(),
                origin,
                canvas,
                scale: layout_scale,
                resource,
                has_focus: response.has_focus(),
                editable,
                is_proofed: true,
                edge: None,
            };
            let mut transform = map;
            transform.translation += origin.to_vec2() * (1. - map.scaling);
            if preview {
                let clip = transform.inverse() * ui.clip_rect();
                ui.with_visual_transform(transform, |ui| {
                    ui.set_clip_rect(clip);
                    scene.paint(ui, kit);
                });
                for mark in &mut self.objects.marks {
                    mark.rect = transform * mark.rect;
                    if let Some((point, _)) = &mut mark.anchor {
                        *point = transform * *point;
                    }
                }
            } else {
                scene.paint(ui, kit);
                let written = self.shape_field(ui, kit, session, scale, &response);
                self.refuse(written);
            }
            self.reveal(ui, session, &response, origin, canvas, transform);
            if editable && !self.focus_mode && !self.layout.pages.is_empty() {
                let page = self
                    .layout
                    .page_at(viewport.top() + crate::paper::RULER_HEIGHT / map.scaling);
                let y = self
                    .spot(session.model(), session.selection().head)
                    .filter(|spot| spot.page == page)
                    .map_or(viewport.top() - self.layout.pages[page].top, |spot| {
                        spot.rect.center().y
                    });
                let paper = self.layout.bands[self.layout.band(page, y)]
                    .paper
                    .scaled(map.scaling);
                let corner = transform * (origin + self.page_corner(page, canvas));
                let left = corner.x;
                let vertical = crate::ruler::vertical(ui, session, paper, corner, scale, language);
                if let Some(edit) =
                    crate::ruler::show(ui, session, paper, left, scale, language).or(vertical)
                {
                    match session
                        .model()
                        .layout_edit(session.selection(), &edit)
                        .and_then(|tx| commit(session, tx, None))
                    {
                        Ok(()) => ui.ctx().request_repaint(),
                        Err(reason) => error = Some(reason.localize(language)),
                    }
                }
            }
            WriterShown {
                response,
                error: None,
                link,
            }
        });
        if let Some(reason) = self.refused.take() {
            error = Some(reason.localize(language));
        }
        WriterShown {
            error,
            ..shown.inner
        }
    }

    pub(crate) fn layout_scale(&self) -> f32 {
        self.stamp.map_or(1., |s| s.scale)
    }

    pub(crate) fn update(
        &mut self,
        ctx: &Context,
        kit: &mut Kit,
        session: &WriterSession,
        scale: f32,
    ) {
        let stamp = Stamp::new(ctx, kit, session, scale);
        if self.stamp == Some(stamp) {
            return;
        }
        self.layout.update(&mut Shaper {
            ctx,
            fonts: &mut kit.fonts,
            document: session.model(),
            scale,
        });
        self.heads.clear();
        // Шрифт мог быть запрошен только что: тогда вёрстка ещё раз обновится.
        self.stamp = Some(stamp);
    }

    /// Число страниц при текущей вёрстке.
    pub fn pages(&self) -> usize {
        self.layout.pages.len()
    }

    /// Размер поля со всеми страницами.
    fn canvas(&self, view: Vec2) -> Vec2 {
        let width = self
            .layout
            .pages
            .iter()
            .map(|p| p.sheet.width)
            .fold(0.0, f32::max);
        let height = self.layout.pages.last().map_or(0.0, |p| p.bottom() + GAP);
        vec2((width + 2.0 * GAP).max(view.x), height.max(view.y))
    }

    /// Левый верхний угол страницы на поле.
    pub(crate) fn page_corner(&self, page: usize, canvas: Vec2) -> Vec2 {
        let paper = self.layout.pages[page];
        vec2(((canvas.x - paper.sheet.width) / 2.0).round(), paper.top)
    }

    fn pointer(
        &mut self,
        ui: &Ui,
        session: &mut WriterSession,
        response: &Response,
        origin: Pos2,
        canvas: Vec2,
        (scale, editable): (f32, bool),
    ) -> Option<String> {
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }
        if self.resize_pointer(ui, session, response, editable) {
            return None;
        }
        let position = ro_view_kit::pointer_pos(ui, response)?;
        if self.hold_object(ui, session, response, position, (scale, editable)) {
            return None;
        }
        if editable
            && response.double_clicked()
            && let Some(result) = self.switch_band(session, position - origin, canvas)
        {
            self.refused = result.err();
            response.request_focus();
            ui.ctx().request_repaint();
            return None;
        }
        let target = self.position_at(session.model(), position - origin, canvas)?;
        let (pressed, modifiers) =
            ui.input(|input| (input.pointer.primary_pressed(), input.modifiers));
        // Быстрое касание приходит одним кадром, кнопка в нём уже отпущена.
        let pressed = response.clicked() || pressed && response.is_pointer_button_down_on();
        let selection = *session.selection();
        let is_inside = || {
            let (start, end) = session.model().ordered(&selection);
            let order = |position: Position| {
                let index = session.model().index_of(position.paragraph).unwrap_or(0);
                (index, position.offset)
            };
            !selection.is_caret() && (order(start)..=order(end)).contains(&order(target))
        };
        let next = if response.triple_clicked() {
            let length = session.model().paragraph(target.paragraph).ok()?.len();
            Some(Selection::within(target.paragraph, 0..length))
        } else if response.double_clicked() {
            let text = session.model().paragraph(target.paragraph).ok()?.text();
            let word = ro_text::word_at(text, target.offset);
            Some(Selection::within(target.paragraph, word))
        } else if response.secondary_clicked() {
            (!is_inside()).then(|| Selection::caret(target))
        } else if pressed && modifiers.shift {
            Some(Selection {
                head: target,
                ..selection
            })
        } else if pressed {
            Some(Selection::caret(target))
        } else if response.dragged_by(egui::PointerButton::Primary) {
            Some(Selection {
                head: target,
                ..selection
            })
        } else {
            None
        };
        let mut link = None;
        if response.clicked() && modifiers.command {
            let paragraph = session.model().paragraph(target.paragraph).ok()?;
            let found = paragraph.content.format_after(target.offset).link;
            link = found.map(|link| link.target);
        }
        // Щелчок в конце строки попадает в её последний знак издалека.
        let is_near = self.spot(session.model(), target).is_some_and(|spot| {
            let corner = origin + self.page_corner(spot.page, canvas);
            let rect = spot.rect.translate(corner.to_vec2());
            (rect.left() - position.x).abs() <= rect.height()
        });
        if editable && is_near && response.clicked() && !modifiers.any() {
            let result = toggle(session, target);
            self.refuse(result);
        }
        if let Some(next) = next {
            response.request_focus();
            session.select(next);
            self.seen = Some(next);
            self.preedit.clear();
            self.settle();
            self.goal = None;
        }
        // Протягивание за край окна прокручивает документ.
        if response.dragged() && scale > 0.0 {
            let pointer = Rect::from_center_size(position, vec2(4.0, 4.0));
            ui.scroll_to_rect(pointer, None);
        }
        link
    }

    /// Запоминает отказ, чтобы показать его в этом же кадре.
    pub(crate) fn refuse(&mut self, result: Result<(), EditError>) {
        if let Err(error) = result {
            self.refused = Some(error);
        }
    }

    /// Заканчивает серию набора: следующая правка отменяется отдельно.
    pub(crate) fn settle(&mut self) {
        self.burst += 1;
    }

    /// Прокручивает к каретке после правки, отмены или перехода из структуры.
    fn reveal(
        &mut self,
        ui: &Ui,
        session: &WriterSession,
        response: &Response,
        origin: Pos2,
        canvas: Vec2,
        transform: egui::emath::TSTransform,
    ) {
        let selection = *session.selection();
        let Some(spot) = self.spot(session.model(), selection.head) else {
            return;
        };
        let corner = origin + self.page_corner(spot.page, canvas);
        let rect = spot.rect.translate(corner.to_vec2());
        if response.has_focus() {
            ro_view_kit::anchor_ime(ui, response.rect, transform * rect);
        }
        if self.gesture.is_none() && self.seen != Some(selection) {
            self.seen = Some(selection);
            ui.scroll_to_rect(rect.expand2(vec2(24.0, 40.0)), None);
        }
    }

    /// Каретка на странице.
    pub(crate) fn spot(&self, document: &Document, position: Position) -> Option<Spot> {
        let index = document.index_of(position.paragraph).ok()?;
        let placed = self.placed(index)?;
        let text = document.paragraphs()[index].text();
        let symbol = ro_text::char_at(text, position.offset);
        let row = caret::row_of(&placed.galley, symbol);
        let piece = placed.piece_of(row)?;
        let rect = caret::caret(&placed.galley, symbol);
        Some(Spot {
            page: piece.page,
            rect: rect.translate(vec2(placed.anchor() + piece.shift, piece.y - piece.from)),
        })
    }

    pub(crate) fn placed(&self, paragraph: usize) -> Option<&Placed> {
        // Абзацы лежат в порядке документа, сноски — после них.
        let placed = &self.layout.placed;
        let place = placed
            .partition_point(|placed| placed.paragraph.is_some_and(|index| index < paragraph));
        placed
            .get(place)
            .filter(|placed| placed.paragraph == Some(paragraph))
    }

    /// Положение в тексте под указателем.
    pub(crate) fn position_at(
        &self,
        document: &Document,
        point: Vec2,
        canvas: Vec2,
    ) -> Option<Position> {
        let page = self.layout.page_at(point.y);
        self.layout.pages.get(page)?;
        self.nearest(document, page, point - self.page_corner(page, canvas))
    }

    /// Ближайшая к точке строка страницы. Внутри ячейки соседние не
    /// рассматриваются.
    pub(crate) fn nearest(
        &self,
        document: &Document,
        page: usize,
        point: Vec2,
    ) -> Option<Position> {
        self.layout.pages.get(page)?;
        let target = self.layout.band(page, point.y);
        let paper = self.layout.bands[target].paper;
        let inside = self
            .layout
            .cells
            .iter()
            .enumerate()
            // Вложенная ячейка стоит в списке после внешней.
            .rfind(|(_, cell)| cell.page == page && cell.rect.contains(point.to_pos2()))
            .map(|(index, cell)| cell.copied.unwrap_or(index));
        let mut best: Option<(f32, &Placed, &Piece)> = None;
        for placed in &self.layout.placed {
            if placed.paragraph.is_none() || inside.is_some() && placed.cell != inside {
                continue;
            }
            for piece in placed.pieces.iter().filter(|piece| piece.page == page) {
                if piece.rows.start == 0
                    && placed.picture.is_some_and(|r| {
                        r.contains(egui::pos2(
                            point.x - piece.shift - placed.x,
                            point.y - piece.y,
                        ))
                    })
                {
                    return Some(position_in(document, placed, piece, point));
                }
                let dy = distance(point.y, piece.y, piece.y + piece.height);
                let dx = distance(point.x - piece.shift, placed.x, placed.x + placed.width);
                let column = paper.column_at(point.x - paper.sheet.left);
                let wrong_column =
                    paper.columns > 1 && (paper.shift(column) - piece.shift).abs() > 0.1;
                let wrong_band = self.layout.band(page, piece.y) != target;
                let cost = dy * 1000.0
                    + dx
                    + if wrong_band {
                        1e9
                    } else if wrong_column {
                        1e8
                    } else {
                        0.0
                    };
                if best.is_none_or(|(known, ..)| cost < known) {
                    best = Some((cost, placed, piece));
                }
            }
        }
        // На странице может не быть текста: тогда годится ближайшая страница.
        let Some((_, placed, piece)) = best else {
            let previous = page.checked_sub(1)?;
            return self.nearest(document, previous, vec2(point.x, f32::MAX / 4096.0));
        };
        Some(position_in(document, placed, piece, point))
    }
}

/// Символ строки, ближайший к точке страницы.
pub(crate) fn position_in(
    document: &Document,
    placed: &Placed,
    piece: &Piece,
    point: Vec2,
) -> Position {
    let y = (point.y - piece.y).clamp(0.5, (piece.height - 0.5).max(0.5));
    let local = vec2(point.x - piece.shift - placed.anchor(), y + piece.from);
    let symbol = if piece.rows.start == 0
        && placed
            .picture
            .is_some_and(|r| r.contains(egui::pos2(point.x - piece.shift - placed.x, y)))
    {
        placed.objects.first().copied().unwrap_or(0)
    } else {
        caret::hit(&placed.galley, local)
    };
    let paragraph = &document.paragraphs()[placed.paragraph.unwrap_or(0)];
    Position::new(paragraph.id, ro_text::byte_at(paragraph.text(), symbol))
}

fn distance(value: f32, from: f32, to: f32) -> f32 {
    (from - value).max(value - to).max(0.0)
}

/// Сведения для программ чтения с экрана: абзац у каретки.
fn describe(response: &Response, session: &WriterSession, language: Language, editable: bool) {
    response.widget_info(|| {
        let paragraph = session
            .model()
            .paragraph(session.selection().head.paragraph);
        let text = paragraph.map(|paragraph| paragraph.visible_text());
        let text = text.unwrap_or_default();
        let mut info = egui::WidgetInfo::text_edit(editable, &text, &text, "");
        let label = language.pick("Текст документа", "Document text");
        info.label = Some(label.to_owned());
        info
    });
}

/// Фиксирует операцию в сеансе. С номером серии она объединяется с прежней.
pub(crate) fn commit(
    session: &mut WriterSession,
    transaction: WriterTransaction,
    burst: Option<u64>,
) -> Result<(), EditError> {
    match burst {
        Some(key) => session.commit_merging(transaction, ro_session::MergeKey(key)),
        None => session.commit(transaction),
    }
}

/// Щелчок по флажку формы переключает его.
fn toggle(session: &mut WriterSession, target: Position) -> Result<(), EditError> {
    let document = session.model();
    if document.open_band().is_some() {
        return Ok(());
    }
    let paragraph = document.paragraph(target.paragraph)?;
    let near = [
        paragraph.content.format_after(target.offset),
        paragraph.content.format_before(target.offset),
    ];
    let found = near.into_iter().filter_map(|format| format.control);
    for control in found {
        if let ControlKind::Check(own) = &control.kind {
            let value = ControlValue::Check(!own.is_on);
            let edit = document.fill_control(control.id, &value)?;
            session.commit(edit)?;
            break;
        }
    }
    Ok(())
}
