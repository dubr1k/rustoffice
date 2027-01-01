use egui::{Rect, Response, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use ro_i18n::Localize;
use ro_markdown::{MarkdownSession, MarkdownTransaction, Operation, Selection};
use ro_view_kit::Kit;

use crate::editor::{Editor, Sheet};
use crate::figure::{Figures, PictureFolder};
use crate::preview::Parsed;
use crate::tree::{Pressed, Tree};

/// Что показано в окне.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    Source,
    /// Текст с оформлением. Знаки разметки видны только у каретки.
    Visual,
    #[default]
    Split,
    Preview,
}

/// Вид одного документа.
#[derive(Default)]
pub struct MarkdownView {
    pub mode: Mode,
    editor: Editor,
    source_zoom: crate::gesture::Gesture,
    preview_zoom: crate::gesture::Gesture,
    parsed: Parsed,
    figures: Figures,
    /// Место каретки, к которому предпросмотр уже прокручен.
    followed: Option<usize>,
    table: Option<crate::table::Dialog>,
}

pub struct MarkdownShown {
    /// Область документа. К ней окно привязывает контекстное меню.
    pub response: Response,
    pub error: Option<String>,
    /// Адрес ссылки, по которой щёлкнули в предпросмотре.
    pub link: Option<String>,
}

impl MarkdownView {
    pub fn unfold_all(&mut self) {
        self.editor.lines.folds.clear();
        self.editor.lines.stack.hide(&[]);
    }

    pub fn has_folds(&self) -> bool {
        !self.editor.lines.folds.hidden().is_empty()
    }

    pub fn detected_indent(&self) -> ro_view_kit::code::Indent {
        self.editor.lines.detected
    }

    pub fn cancel_composition(&mut self) {
        self.editor.preedit.clear();
    }

    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            ..Self::default()
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &mut MarkdownSession,
        zoom: f32,
        editable: bool,
        folder: Option<PictureFolder<'_>>,
    ) -> MarkdownShown {
        if let ro_markdown::Syntax::Code(language) = session.model().syntax() {
            self.editor.lines.grammar = Some(crate::code::grammar(language));
            self.editor.lines.language = Some(language);
            self.mode = Mode::Source;
        } else {
            self.editor.lines.grammar = None;
            self.editor.lines.language = None;
        }
        let whole = ui.max_rect();
        // В узком окне две половины были бы нечитаемы.
        let mode = match self.mode {
            Mode::Split if whole.width() < 560.0 => Mode::Source,
            mode => mode,
        };
        let middle = whole.center().x.round();
        let (left, right) = match mode {
            Mode::Source | Mode::Visual => (Some(whole), None),
            Mode::Preview => (None, Some(whole)),
            Mode::Split => (
                Some(Rect::from_min_max(whole.min, pos2(middle, whole.bottom()))),
                Some(Rect::from_min_max(pos2(middle, whole.top()), whole.max)),
            ),
        };
        let (mut response, mut error) = (None, None);
        let mut pressed = Pressed::default();
        if let Some(area) = left {
            let builder = egui::UiBuilder::new().max_rect(area).id_salt("source");
            let mut child = ui.new_child(builder);
            let mut sheet = None;
            if mode == Mode::Visual {
                self.figures.begin(ui.ctx(), folder);
                sheet = Some(Sheet {
                    parsed: &mut self.parsed,
                    figures: &mut self.figures,
                });
            }
            let frame = self.source_zoom.frame(&child, zoom);
            self.editor.lines.stack.focus = frame.focus;
            let shown = frame.paint(ui, &mut child, |child| {
                self.editor
                    .show(child, kit, session, frame.zoom, editable, sheet)
            });
            response = Some(shown.0);
            error = shown.1;
            pressed = std::mem::take(&mut self.editor.pressed);
        }
        if let Some(area) = right {
            self.figures.begin(ui.ctx(), folder);
            let builder = egui::UiBuilder::new().max_rect(area).id_salt("preview");
            let mut child = ui.new_child(builder);
            let frame = self.preview_zoom.frame(&child, zoom);
            self.parsed.stack.focus = frame.focus;
            let shown = frame.paint(ui, &mut child, |child| {
                self.preview(child, kit, session, frame.zoom, editable)
            });
            pressed = shown.1;
            if mode == Mode::Split {
                let line = Stroke::new(1.0, kit.colors.border);
                ui.painter().vline(middle, whole.y_range(), line);
            }
            response.get_or_insert(shown.0);
        }
        // Дерево большого документа отстаёт от правки, поэтому отметка
        // меняется, только если она на прежнем месте.
        let text = session.model().text();
        let is_marker = |marker: &std::ops::Range<usize>| {
            let found = text.get(marker.clone());
            found.is_some_and(|found| matches!(found, "[ ]" | "[x]" | "[X]"))
        };
        if editable
            && self.parsed.current(session)
            && let Some((marker, done)) = pressed.task.filter(|(marker, _)| is_marker(marker))
        {
            let result = session.commit(mark_task(marker, done, session.selection()));
            error = result.err().map(|reason| reason.localize(kit.language));
        }
        if !editable {
            self.table = None;
        } else if let Some(cell) = pressed.cell {
            match crate::table::Dialog::open(session, &self.parsed, cell) {
                Ok(dialog) => {
                    self.table = Some(dialog);
                    pressed.link = None;
                }
                Err(reason) => error = Some(reason.localize(kit.language)),
            }
        }
        if let Some(dialog) = &mut self.table
            && dialog.show(ui, kit, session, &self.parsed)
        {
            self.table = None;
            ui.ctx().request_repaint();
        }
        MarkdownShown {
            response: response.unwrap_or_else(|| ui.response()),
            error,
            link: pressed.link,
        }
    }

    fn preview(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &MarkdownSession,
        zoom: f32,
        editable: bool,
    ) -> (Response, Pressed) {
        const PADDING: f32 = 20.0;
        let colors = kit.colors;
        ui.painter().rect_filled(ui.max_rect(), 0.0, colors.surface);
        let id = ui.scope_id().with("markdown preview");
        let bar = ui.spacing().scroll.allocated_width();
        // Длинные строки трудно читать, поэтому колонка ограничена.
        let width = (ui.available_width() - 2.0 * PADDING - bar).clamp(80.0, 760.0 * zoom.max(1.0));
        let pin = self.parsed.stack.zoom_pin(ui, PADDING);
        self.parsed.update(ui.ctx(), session, width);
        // Пока фоновый разбор не догнал правку, старые смещения могут
        // указывать на другую задачу или ячейку с такой же разметкой.
        let current = self.parsed.current(session);
        // Один предпросмотр прокручивается к пункту структуры и месту ссылки.
        let follows =
            current && self.mode != Mode::Visual && self.followed != Some(session.selection().head);
        let response = ui.interact(ui.max_rect(), id, Sense::click());
        let area = ScrollArea::vertical().id_salt(id).auto_shrink(false);
        let area = self.parsed.stack.align(area, pin);
        let shown = ro_view_kit::zoom_viewport(area, ui, pin.is_some(), |ui, viewport| {
            let parsed = &mut self.parsed;
            let height = (parsed.stack.total() + 2.0 * PADDING).max(viewport.height());
            ui.set_min_size(vec2(ui.available_width(), height));
            let origin = ui.min_rect().min + vec2(PADDING, PADDING);
            let mut tree = Tree {
                kit,
                figures: &mut self.figures,
                zoom,
                editable: editable && current,
                pressed: Pressed::default(),
                links: Vec::new(),
            };
            let (from, to) = (viewport.top() - PADDING, viewport.bottom());
            let mut index = parsed.stack.visible(from, to).start;
            let mut is_moved = false;
            while index < parsed.blocks.len() && parsed.stack.top(index) < to {
                let corner = origin + vec2(0.0, parsed.stack.top(index));
                let place = Rect::from_min_size(corner, vec2(width, f32::INFINITY));
                let builder = egui::UiBuilder::new().max_rect(place).id_salt(index);
                let mut child = ui.new_child(builder);
                // Высоту строк задаёт текст, а не размер кнопок.
                child.spacing_mut().interact_size.y = 0.0;
                tree.block(&mut child, &parsed.blocks[index]);
                let height = child.min_rect().height() + 10.0 * zoom;
                is_moved |= parsed.stack.measure_block(index, height);
                index += 1;
            }
            if is_moved {
                ui.ctx().request_repaint();
            }
            if follows {
                let head = session.selection().head;
                self.followed = Some(head);
                if let Some(block) = parsed.block_at(head) {
                    let top = origin.y + parsed.stack.top(block);
                    let height = parsed.stack.top(block + 1) - parsed.stack.top(block);
                    let place = Rect::from_min_size(
                        pos2(origin.x, top),
                        vec2(10.0, height.min(viewport.height() * 0.8)),
                    );
                    ui.scroll_to_rect(place, None);
                }
            }
            parsed.stack.track(ui, viewport, pin);
            tree.pressed
        });
        (response, shown.inner)
    }
}

/// Меняет отметку задачи, не трогая каретку.
fn mark_task(
    marker: std::ops::Range<usize>,
    done: bool,
    selection: &Selection,
) -> MarkdownTransaction {
    let with = if done { "[x]" } else { "[ ]" }.to_owned();
    let label = ro_i18n::Phrase::new("Задача", "Task");
    let operation = Operation {
        range: marker,
        with,
    };
    MarkdownTransaction::single(label, operation).select(*selection)
}
