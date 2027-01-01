//! Редактор исходника: одна вёрстка на строку, рисуются только видимые. В
//! визуальной правке те же строки оформлены, а знаки разметки спрятаны.

use std::ops::Range;
use std::sync::Arc;

use egui::{
    Align2, Color32, CursorIcon, FontId, Pos2, Rect, Response, ScrollArea, Sense, TextFormat, Ui,
    Vec2, pos2, vec2,
};
use ro_i18n::Localize;
use ro_markdown::{MarkdownSession, Selection};
use ro_session::Revision;
use ro_view_kit::{Colors, KindColor, Kit, caret};

use crate::code::folding::GUTTER;
use crate::figure::Figures;
use crate::grammar::{Grammar, Ink};
use crate::highlight::{Tone, spans};
use crate::lines::Lines;
use crate::preview::Parsed;
use crate::row::{Builder, Label, Row, label_area};
use crate::tree::{self, Pressed};
use crate::visual::{Piece, Visual, marks};

const SIZE: f32 = 13.5;
const PADDING: f32 = 10.0;
/// В файле больше этого ошибки при наборе не подчёркиваются.
const MAX_PROSE: usize = 1024 * 1024;

/// Исходник на экране.
#[derive(Default)]
pub(crate) struct Editor {
    pub lines: Lines,
    /// Ширина, размер, плотность экрана и вид прежнего кадра.
    metrics: Option<(f32, f32, f32, bool)>,
    pub goal: Option<f32>,
    pub preedit: String,
    /// Номер серии набора. Одна серия отменяется одним шагом.
    pub burst: u64,
    seen: Option<Selection>,
    pub height: f32,
    /// Оформление визуальной правки. В исходнике его нет.
    pub visual: Option<Visual>,
    /// Выделение, у строк которого видны знаки разметки.
    open: Option<Range<usize>>,
    /// Нажатые ссылка и отметка задачи.
    pub pressed: Pressed,
    /// Обычный текст документа и правка, для которой он найден.
    prose: (Option<Revision>, Vec<Range<usize>>),
}

/// Что нужно визуальной правке: разбор документа и его рисунки.
pub(crate) struct Sheet<'a> {
    pub parsed: &'a mut Parsed,
    pub figures: &'a mut Figures,
}

/// Размеры одного кадра.
#[derive(Clone, Copy)]
pub(crate) struct Metrics {
    pub font: f32,
    pub width: f32,
    pub zoom: f32,
}

impl Editor {
    /// Редактор исходника на другом языке.
    pub fn of(grammar: &'static Grammar) -> Self {
        let mut editor = Self::default();
        editor.lines.grammar = Some(grammar);
        editor
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &mut MarkdownSession,
        zoom: f32,
        editable: bool,
        mut sheet: Option<Sheet<'_>>,
    ) -> (Response, Option<String>) {
        let id = ui.scope_id().with("markdown source");
        let is_visual = sheet.is_some();
        let font = zoom * if is_visual { tree::SIZE } else { SIZE };
        let colors = kit.colors;
        ui.painter().rect_filled(ui.max_rect(), 0.0, colors.surface);
        let (symbol, row) = ui.fonts_mut(|fonts| {
            let id = FontId::monospace(font);
            (fonts.glyph_width(&id, '0'), fonts.row_height(&id))
        });
        let digits = self.lines.len().max(99).ilog10() + 1;
        let gutter = match is_visual {
            true => 2.0 * PADDING,
            false if self.lines.is_code() => symbol * digits as f32 + 2.0 * PADDING + GUTTER,
            false => symbol * digits as f32 + 2.0 * PADDING,
        };
        let bar = ui.spacing().scroll.allocated_width();
        let width = (ui.available_width() - gutter - PADDING - bar).max(symbol * 8.0);
        // Длинные строки текста трудно читать, поэтому колонка ограничена.
        let width = match is_visual {
            true => width.min(760.0 * zoom.max(1.0)),
            false => width,
        };
        let metrics = Metrics { font, width, zoom };
        let stamp = Some((width, font, ui.ctx().pixels_per_point(), is_visual));
        let is_restyled = self.metrics != stamp;
        let zoomed = self.metrics.is_some_and(|(_, old, _, _)| old != font);
        self.metrics = stamp;
        let columns = (width / symbol.max(1.0)) as usize;
        let room = (ui.available_height() - 2. * PADDING).max(0.);
        let mut pin = self.lines.stack.zoom_pin(ui, PADDING);
        let resize_end = pin.is_none()
            && zoomed
            && self.lines.stack.at_end(room)
            && self.lines.stack.total() > room;
        if pin.is_none() && zoomed {
            pin = self.lines.stack.resize_pin(room);
        }
        self.lines.reserve(session.model().text_counts().0);
        self.lines
            .update(session.model().text(), columns, row, is_restyled);
        self.lines.reveal(*session.selection());
        self.dress(ui, kit, session, width, sheet.as_mut());

        let mut error = None;
        let has_focus = ui.memory(|memory| memory.has_focus(id));
        // До конца нажатия знаки разметки не появляются: иначе текст сдвинулся
        // бы под указателем и каретка встала бы в другое место.
        let (is_down, is_released) =
            ui.input(|input| (input.pointer.any_down(), input.pointer.any_released()));
        if !is_down && !is_released {
            self.attend(session, has_focus);
        }
        if has_focus {
            ro_view_kit::keep_keys(ui, id);
            self.fold_keys(ui, session);
            for input in ro_view_kit::read_input(ui) {
                let result = self.input(ui, kit, session, input, metrics, editable);
                if let Err(reason) = result {
                    error = Some(reason.localize(kit.language));
                }
                self.lines
                    .update(session.model().text(), columns, row, false);
                self.lines.reveal(*session.selection());
                if let Some(visual) = &mut self.visual {
                    visual.track(session.model().text());
                }
            }
            self.dress(ui, kit, session, width, sheet.as_mut());
        }
        let jump_end = pin.is_none()
            && self
                .seen
                .is_some_and(|old| old.head != session.selection().head)
            && session.selection().head == session.model().text().len()
            && !self.lines.stack.at_end(room);
        if (jump_end || resize_end) && self.visual.is_none() {
            // Переносы по словам не совпадают с оценкой по числу символов.
            // Измеряем последний экран до вычисления границ ScrollArea.
            let mut height = 0.;
            let mut end = self.lines.len();
            while end > 0 && height < room {
                let i = self.lines.visible_line(end - 1);
                let row = self.row(ui, session.model().text(), i, metrics, kit);
                self.lines.stack.measure(i, row.galley.size().y);
                height += row.galley.size().y;
                end = i;
            }
            pin = self.lines.stack.end_pin(room);
        }
        let area = ScrollArea::vertical().id_salt(id).auto_shrink(false);
        let area = self.lines.stack.align(area, pin);
        let shown = ro_view_kit::zoom_viewport(area, ui, pin.is_some(), |ui, viewport| {
            self.height = viewport.height();
            let total = (self.lines.stack.total() + 2.0 * PADDING).max(viewport.height());
            let size = vec2(ui.available_width(), total);
            ui.set_min_size(size);
            let corner = ui.min_rect().min;
            let origin = corner + vec2(gutter, PADDING);
            let field = Rect::from_min_size(corner, size);
            let response = ui.interact(field, id, Sense::click_and_drag());
            self.pointer(ui, kit, session, &response, origin, metrics, editable);
            self.lines.reveal(*session.selection());
            if !is_down {
                self.attend(session, response.has_focus());
            }
            describe(&response, session, kit, editable, is_visual);
            let figures = sheet.map(|sheet| sheet.figures);
            self.paint(
                ui, kit, session, &response, viewport, origin, metrics, editable, figures,
            );
            self.lines.stack.track(ui, viewport, pin);
            self.reveal(ui, kit, session, &response, origin, metrics);
            response
        });
        (shown.inner, error)
    }

    /// Приводит оформление к нынешнему тексту.
    fn dress(
        &mut self,
        ui: &Ui,
        kit: &Kit,
        session: &MarkdownSession,
        width: f32,
        sheet: Option<&mut Sheet<'_>>,
    ) {
        let Some(sheet) = sheet else {
            self.visual = None;
            return;
        };
        sheet.parsed.update(ui.ctx(), session, width);
        let text = session.model().text();
        let visual = self.visual.get_or_insert_default();
        visual.update(sheet.parsed, text, kit.language);
    }

    /// Запоминает, у каких строк показать знаки разметки. Пока документ не
    /// правят, они спрятаны везде.
    pub fn attend(&mut self, session: &MarkdownSession, has_focus: bool) {
        let range = session.selection().range();
        self.open = (has_focus || !range.is_empty()).then_some(range);
    }

    fn is_open(&self, lines: &Range<usize>) -> bool {
        let open = self.open.as_ref();
        open.is_some_and(|open| open.start <= lines.end && open.end >= lines.start)
    }

    /// Блок, нарисованный вместо строки, его первая и последняя строки.
    fn piece(&self, line: usize) -> Option<(Arc<Piece>, usize, usize)> {
        let (piece, lines) = self.visual.as_ref()?.piece(&self.lines.range(line))?;
        let ends = (
            self.lines.line_of(lines.start),
            self.lines.line_of(lines.end),
        );
        (!self.is_open(&lines)).then_some((piece, ends.0, ends.1))
    }

    /// Вёрстка строки. Повторную за кадр egui отдаёт из запаса.
    pub fn row(
        &self,
        ui: &Ui,
        text: &str,
        line: usize,
        metrics: Metrics,
        kit: &mut Kit,
    ) -> Arc<Row> {
        let range = self.lines.range(line);
        if let Some(visual) = &self.visual {
            let is_open = self.is_open(&range);
            return Arc::new(visual.row(ui, kit, text, &range, metrics, is_open));
        }
        let content = &text[range.clone()];
        self.lines.layout(line, kit.colors, || {
            self.source_row(ui, content, line, metrics, kit)
        })
    }

    fn source_row(&self, ui: &Ui, content: &str, line: usize, metrics: Metrics, kit: &Kit) -> Row {
        if self.lines.grammar.is_some() {
            let font = FontId::monospace(metrics.font);
            let mut builder = Builder::default();
            for (own, ink) in self.lines.colors(line) {
                let format = TextFormat::simple(font.clone(), tint(ink, &kit.colors));
                builder.source(content, own, format);
            }
            let empty = TextFormat::simple(font, kit.colors.text);
            return builder.finish(ui, 0.0, metrics.width, empty);
        }
        let fence = self.lines.fence(line);
        let font = FontId::monospace(metrics.font);
        let mut builder = Builder::default();
        for (range, tone) in spans(content, fence) {
            let format = TextFormat::simple(font.clone(), paint(tone, &kit.colors));
            builder.source(content, range, format);
        }
        let empty = TextFormat::simple(font, kit.colors.text);
        builder.finish(ui, 0.0, metrics.width, empty)
    }

    #[expect(clippy::too_many_arguments, reason = "один кадр целиком")]
    fn paint(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &mut MarkdownSession,
        response: &Response,
        viewport: Rect,
        origin: Pos2,
        metrics: Metrics,
        editable: bool,
        mut figures: Option<&mut Figures>,
    ) {
        let colors = &kit.colors.clone();
        let revision = Some(session.revision());
        if kit.proof.is_on && self.lines.language.is_none() && self.prose.0 != revision {
            // Большой файл разбирался бы заметно дольше кадра.
            let is_small = session.model().text().len() <= MAX_PROSE;
            let prose = is_small.then(|| match self.lines.grammar {
                Some(grammar) => (grammar.prose)(session.model()),
                None => ro_markdown::prose(session.model()),
            });
            self.prose = (revision, prose.unwrap_or_default());
        }
        let others = kit.people.known(session.guests());
        let text = session.model().text();
        let selection = *session.selection();
        let chosen = selection.range();
        let current = self.lines.line_of(selection.head);
        let code = self.lines.is_code();
        let style = self.lines.style(kit.code);
        let pair = if code && chosen.is_empty() {
            self.lines.pair(selection.head)
        } else {
            None
        };
        let mut toggle = None;
        let painter = ui.painter().clone();
        let mut picked = None;
        let (from, to) = (viewport.top() - PADDING, viewport.bottom());
        let mut is_moved = false;
        let mut line = self.lines.stack.visible(from, to).start;
        if let Some((_, first, _)) = self.piece(line) {
            line = first;
        }
        while line < self.lines.len() && self.lines.stack.top(line) < to {
            if let Some(hidden) = self.lines.folds.covering(line) {
                line = hidden.end;
                continue;
            }
            let at = origin + vec2(0.0, self.lines.stack.top(line));
            if let Some((piece, first, last)) = self.piece(line)
                && let Some(figures) = figures.as_deref_mut()
            {
                let mut height = 0.0;
                if line == first {
                    let ends = (first, last);
                    let shown =
                        self.paint_piece(ui, kit, figures, &piece, ends, at, metrics, editable);
                    self.pressed.cell = self.pressed.cell.or(shown.cell);
                    height = shown.height;
                    picked = picked.or(shown.picked);
                    if shown.link.is_some() {
                        self.pressed.link = shown.link;
                    }
                    if let Some(visual) = &self.visual {
                        let labels = visual.labels(&self.lines.range(line), metrics.zoom);
                        marks::labels(ui, &labels, at, metrics.font * 1.4, metrics, colors);
                    }
                }
                // Остальные строки блока места не занимают.
                is_moved |= self.lines.stack.measure(line, height);
                line += 1;
                continue;
            }
            let row = self.row(ui, text, line, metrics, kit);
            is_moved |= self.lines.stack.measure(line, row.galley.size().y);
            marks::backdrop(ui, &row, at, metrics, colors);
            let range = self.lines.range(line);
            if code {
                if current == line {
                    let band = Rect::from_x_y_ranges(
                        ui.clip_rect().x_range(),
                        at.y..=at.y + row.galley.size().y,
                    );
                    painter.rect_filled(band, 0., style.band(colors));
                }
                for (i, part) in row.galley.rows.iter().enumerate() {
                    style.marks(&painter, part, at, colors, i == 0);
                }
                if let Some(pair) = pair {
                    for byte in pair.into_iter().filter(|b| range.contains(b)) {
                        let char = row.symbol(&text[range.clone()], byte - range.start);
                        if let Some((_, rect)) = caret::symbol(&row.galley, char) {
                            style.bracket(&painter, rect.translate(at.to_vec2()), colors);
                        }
                    }
                }
                if let Some(part) = row.galley.rows.first()
                    && self.fold_handle(ui, kit, line, at, part.size.y, part.size.x)
                {
                    toggle = Some(line);
                }
            }
            let is_inside = chosen.start <= range.end && chosen.end >= range.start;
            if is_inside && !chosen.is_empty() {
                let symbols = symbols(text, &row, &range, &chosen);
                let passes = chosen.end > range.end;
                let shift = at.to_vec2() + vec2(row.x, 0.0);
                for rect in caret::selection(&row.galley, symbols, passes) {
                    painter.rect_filled(rect.translate(shift), 0.0, colors.selection);
                }
            }
            for (place, person) in &others {
                let theirs = place.range();
                if theirs.is_empty() || theirs.start > range.end || theirs.end < range.start {
                    continue;
                }
                let symbols = symbols(text, &row, &range, &theirs);
                let shift = at.to_vec2() + vec2(row.x, 0.0);
                for rect in caret::selection(&row.galley, symbols, theirs.end > range.end) {
                    painter.rect_filled(rect.translate(shift), 0.0, person.shade());
                }
            }
            row.paint(ui, at + vec2(row.x, 0.0), colors.text);
            self.proof(kit, session, &painter, &row, &range, at + vec2(row.x, 0.0));
            line += 1;
            if self.visual.is_some() {
                continue;
            }
            let number = pos2(
                origin.x - PADDING - if code { GUTTER } else { 0. },
                at.y + metrics.font * 0.1,
            );
            let color = if code && line == current + 1 {
                style.accent(colors)
            } else if line == current + 1 {
                colors.text
            } else {
                colors.weak
            };
            let font = FontId::monospace(metrics.font * 0.9);
            painter.text(number, Align2::RIGHT_TOP, line, font, color);
        }
        if let Some(line) = toggle {
            self.toggle_block(line, session);
            response.request_focus();
            ui.ctx().request_repaint();
            return;
        }
        if is_moved {
            ui.ctx().request_repaint();
        }
        for (place, person) in &others {
            let line = self.lines.line_of(place.head.min(text.len()));
            if self.piece(line).is_none()
                && let Some(rect) = self.caret(ui, text, place.head, metrics, kit)
            {
                person.caret(ui, &painter, rect.translate(origin.to_vec2()));
            }
        }
        let caret = self.caret(ui, text, selection.head, metrics, kit);
        if let Some(offset) = picked {
            response.request_focus();
            session.select(Selection::caret(offset));
            self.burst += 1;
            ui.ctx().request_repaint();
            return;
        }
        let Some(rect) = caret else {
            return;
        };
        let rect = rect.translate(origin.to_vec2());
        if !self.preedit.is_empty() {
            let (ink, paper) = (colors.text, colors.surface);
            caret::composition(ui, rect.min, rect.height(), &self.preedit, ink, paper);
        } else if response.has_focus() && editable && caret::is_lit(ui) {
            let line = egui::Stroke::new(1.75, colors.text);
            painter.vline(rect.left(), rect.y_range(), line);
        }
    }

    /// Подчёркивает ошибки в строке. Код, адреса и формулы не проверяются.
    fn proof(
        &self,
        kit: &Kit,
        session: &MarkdownSession,
        painter: &egui::Painter,
        row: &Row,
        line: &Range<usize>,
        at: Pos2,
    ) {
        let text = session.model().text();
        if !kit.proof.is_on {
            return;
        }
        if let Some(lang) = self.lines.language {
            // На минифицированной строке пересчёт координат всех волн
            // занял бы весь кадр. Фоновая проверка по F7 работает без отсечки.
            if line.len() > 8192 {
                return;
            }
            let code = &text[line.clone()];
            let mut state = self.lines.code_state(self.lines.line_of(line.start));
            ro_markdown::code::prose_line(code, lang, &mut state, |part| {
                let symbol = |offset| row.symbol(code, part.start + offset);
                let selection = session.selection();
                let caret = selection
                    .head
                    .checked_sub(line.start + part.start)
                    .filter(|_| selection.anchor == selection.head);
                kit.proof
                    .mark_at(painter, &row.galley, at, &code[part.clone()], symbol, caret);
            });
            return;
        }
        let prose = &self.prose.1;
        let first = prose.partition_point(|part| part.end <= line.start);
        let parts = prose[first..].iter();
        for part in parts.take_while(|part| part.start < line.end) {
            let (from, to) = (part.start.max(line.start), part.end.min(line.end));
            let symbol = |offset| row.symbol(&text[line.clone()], from - line.start + offset);
            let proof = &kit.proof;
            proof.mark(painter, &row.galley, at, &text[from..to], symbol);
        }
    }

    /// Каретка относительно начала текста.
    pub fn caret(
        &self,
        ui: &Ui,
        text: &str,
        offset: usize,
        metrics: Metrics,
        kit: &mut Kit,
    ) -> Option<Rect> {
        let line = self.lines.line_of(offset);
        if self.lines.folds.owner(line).is_some() {
            return None;
        }
        let range = self.lines.range(line);
        let row = self.row(ui, text, line, metrics, kit);
        let symbol = row.symbol(&text[range.clone()], offset.checked_sub(range.start)?);
        let top = self.lines.stack.top(line);
        Some(caret::caret(&row.galley, symbol).translate(vec2(row.x, top)))
    }

    /// Байт текста под точкой, отсчитанной от начала текста.
    pub fn hit(&self, ui: &Ui, text: &str, point: Vec2, metrics: Metrics, kit: &mut Kit) -> usize {
        let line = self.lines.visible_line(self.lines.stack.at(point.y));
        if let Some((_, first, last)) = self.piece(line) {
            let top = self.lines.stack.top(first);
            let height = (self.lines.stack.top(last + 1) - top).max(1.0);
            let part = ((point.y - top) / height).clamp(0.0, 0.999);
            let line = first + (part * (last - first + 1) as f32) as usize;
            return self.lines.range(line.min(last)).start;
        }
        let row = self.row(ui, text, line, metrics, kit);
        let y = point.y - self.lines.stack.top(line);
        let y = y.clamp(0.5, (row.galley.size().y - 0.5).max(0.5));
        let symbol = caret::hit(&row.galley, vec2(point.x - row.x, y));
        let range = self.lines.range(line);
        range.start + row.byte(&text[range.clone()], symbol)
    }

    #[expect(clippy::too_many_arguments, reason = "один жест указателя")]
    fn pointer(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &mut MarkdownSession,
        response: &Response,
        origin: Pos2,
        metrics: Metrics,
        editable: bool,
    ) {
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
            self.hint(ui, kit, session, response, origin, metrics);
        }
        let Some(point) = ro_view_kit::pointer_pos(ui, response) else {
            return;
        };
        let text = session.model().text();
        let target = self.hit(ui, text, point - origin, metrics, kit);
        let (pressed, shift) =
            ui.input(|input| (input.pointer.primary_pressed(), input.modifiers.shift));
        // Быстрое касание приходит одним кадром, кнопка в нём уже отпущена.
        let pressed = response.clicked() || pressed && response.is_pointer_button_down_on();
        if self.visual.is_some() {
            // Протягивание, начатое в тексте, отметку не задевает.
            let from = ui.input(|input| input.pointer.press_origin());
            let from = from.unwrap_or(point) - origin;
            let task = self.task_at(ui, text, from, metrics, kit);
            if let Some(task) = task {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                if response.clicked() && editable {
                    self.pressed.task = Some(task);
                }
                return;
            }
            if response.clicked() && ui.input(|input| input.modifiers.command) {
                let line = self.lines.range(self.lines.line_of(target));
                let visual = self.visual.as_ref();
                self.pressed.link = visual.and_then(|visual| visual.target(&line, target));
            }
        }
        if self.lines.grammar.is_some()
            && response.clicked()
            && ui.input(|input| input.modifiers.command)
        {
            self.pressed.place = Some(target);
        }
        let selection = *session.selection();
        let span = |range: Range<usize>| Selection {
            anchor: range.start,
            head: range.end,
        };
        let next = if response.triple_clicked() {
            span(self.lines.range(self.lines.line_of(target)))
        } else if response.double_clicked() {
            let line = self.lines.range(self.lines.line_of(target));
            let word = ro_text::word_at(&text[line.clone()], target - line.start);
            span(line.start + word.start..line.start + word.end)
        } else if response.secondary_clicked() {
            if selection.range().contains(&target) {
                return;
            }
            Selection::caret(target)
        } else if pressed && !shift {
            Selection::caret(target)
        } else if pressed || response.dragged_by(egui::PointerButton::Primary) {
            Selection {
                head: target,
                ..selection
            }
        } else {
            return;
        };
        response.request_focus();
        session.select(next);
        self.preedit.clear();
        self.goal = None;
        self.burst += 1;
        if response.dragged() {
            // Протягивание за край прокручивает текст.
            ui.scroll_to_rect(Rect::from_center_size(point, Vec2::splat(4.0)), None);
        }
        self.seen = Some(next);
    }

    /// Адрес ссылки под указателем и способ её открыть.
    fn hint(
        &self,
        ui: &Ui,
        kit: &mut Kit,
        session: &MarkdownSession,
        response: &Response,
        origin: Pos2,
        metrics: Metrics,
    ) {
        let Some(visual) = &self.visual else {
            return;
        };
        let Some(point) = response.hover_pos().filter(|_| !response.dragged()) else {
            return;
        };
        let text = session.model().text();
        let place = self.hit(ui, text, point - origin, metrics, kit);
        let line = self.lines.range(self.lines.line_of(place));
        let Some(target) = visual.target(&line, place) else {
            return;
        };
        let key = if ui.ctx().os().is_mac() {
            "Cmd"
        } else {
            "Ctrl"
        };
        let how = ro_i18n::tr!(
            kit.language,
            "{key} и щелчок — открыть",
            "{key} and click to open"
        );
        let hint = response.clone();
        hint.on_hover_text_at_pointer(format!("{target}\n{how}"));
    }

    /// Отметка задачи под точкой: её диапазон и новое состояние.
    fn task_at(
        &self,
        ui: &Ui,
        text: &str,
        point: Vec2,
        metrics: Metrics,
        kit: &mut Kit,
    ) -> Option<(Range<usize>, bool)> {
        let line = self.lines.stack.at(point.y);
        if self.piece(line).is_some() {
            return None;
        }
        let row = self.row(ui, text, line, metrics, kit);
        let point = pos2(point.x, point.y - self.lines.stack.top(line));
        let height = marks::first_height(&row);
        let mut labels = row.labels.iter();
        labels.find_map(|(right, label)| match label {
            Label::Task(done, marker) => label_area(*right, height, 16.0 * metrics.zoom.min(1.5))
                .contains(point)
                .then(|| (marker.clone(), !done)),
            _ => None,
        })
    }

    /// Прокручивает к каретке после правки, отмены или перехода из структуры.
    fn reveal(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &MarkdownSession,
        response: &Response,
        origin: Pos2,
        metrics: Metrics,
    ) {
        let selection = *session.selection();
        let text = session.model().text();
        let Some(rect) = self.caret(ui, text, selection.head, metrics, kit) else {
            return;
        };
        let rect = rect.translate(origin.to_vec2());
        if response.has_focus() {
            ro_view_kit::anchor_ime(ui, ui.clip_rect(), rect);
        }
        if self.seen != Some(selection) {
            self.seen = Some(selection);
            ui.scroll_to_rect(rect.expand2(vec2(8.0, 32.0)), None);
        }
    }
}

fn paint(tone: Tone, colors: &Colors) -> Color32 {
    match tone {
        Tone::Plain => colors.text,
        Tone::Heading | Tone::Link => colors.accent,
        Tone::Mark | Tone::Quote => colors.weak,
        Tone::Code => colors.success,
        Tone::Html => colors.warning,
    }
}

fn tint(ink: Option<Ink>, colors: &Colors) -> Color32 {
    match ink {
        None => colors.text,
        Some(Ink::Command) => colors.accent,
        Some(Ink::Title) => colors.kind(KindColor::Slides),
        Some(Ink::Name) => colors.kind(KindColor::Markdown),
        Some(Ink::Formula) => colors.success,
        Some(Ink::Mark | Ink::Comment) => colors.weak,
        Some(Ink::Code) => colors.warning,
    }
}

/// Выделенная часть строки в символах.
fn symbols(text: &str, row: &Row, line: &Range<usize>, chosen: &Range<usize>) -> Range<usize> {
    let content = &text[line.clone()];
    let place = |offset: usize| {
        let inside = offset.clamp(line.start, line.end) - line.start;
        row.symbol(content, inside)
    };
    place(chosen.start)..place(chosen.end)
}

/// Сведения для программ чтения с экрана: строка у каретки.
fn describe(
    response: &Response,
    session: &MarkdownSession,
    kit: &Kit,
    editable: bool,
    is_visual: bool,
) {
    response.widget_info(|| {
        let source = session.model();
        let line = source.line_of(session.selection().head);
        let range = source.line_range(line).unwrap_or(0..0);
        let text = &source.text()[range];
        let mut info = egui::WidgetInfo::text_edit(editable, text, text, "");
        let label = match is_visual {
            true => ro_i18n::tr!(
                kit.language,
                "Документ, строка {line}",
                "Document, line {line}"
            ),
            false => ro_i18n::tr!(
                kit.language,
                "Исходник, строка {line}",
                "Source, line {line}"
            ),
        };
        info.label = Some(label);
        info
    });
}
