//! Показ блоков предпросмотра. Ссылки не открываются: окно получает адрес
//! только после щелчка.

use egui::{
    Align, Color32, FontId, Frame, Label, Layout, RichText, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, pos2, vec2,
};
use egui::{Rect, TextFormat, text::LayoutJob};
use ro_equations_view::Drawing;
use ro_markdown::{Block, BlockKind, CellAlignment, Inline, InlineStyle};
use ro_view_kit::Kit;

use crate::figure::Figures;
use crate::passage::Passage;

pub(crate) const SIZE: f32 = 14.5;
const INDENT: f32 = 24.0;

/// Что пользователь сделал в предпросмотре.
#[derive(Default)]
pub(crate) struct Pressed {
    pub link: Option<String>,
    pub cell: Option<crate::table::Cell>,
    /// Отметка задачи: диапазон в исходнике и новое состояние.
    pub task: Option<(std::ops::Range<usize>, bool)>,
    /// Место исходника, по которому щёлкнули с главной клавишей.
    pub place: Option<usize>,
}

/// Как выводится отрывок строки.
#[derive(Clone, Copy)]
struct Look {
    size: f32,
    bold: bool,
    /// Ширина, в которую помещается формула.
    width: f32,
}

pub(crate) struct Tree<'a> {
    pub kit: &'a mut Kit,
    pub figures: &'a mut Figures,
    pub zoom: f32,
    pub editable: bool,
    pub pressed: Pressed,
    /// Места ссылок. По ним они остаются ссылками и в готовом файле.
    pub links: Vec<(Rect, String)>,
}

impl Tree<'_> {
    pub fn block(&mut self, ui: &mut Ui, block: &Block) {
        let colors = self.kit.colors;
        let size = SIZE * self.zoom;
        match &block.kind {
            BlockKind::Heading(level) => {
                ui.add_space(size * 0.4);
                self.line(ui, &block.inlines, size * heading_scale(*level), true);
                if *level <= 2 {
                    ui.separator();
                }
            }
            BlockKind::Quote => {
                let corner = ui.cursor().min;
                let width = ui.available_width() - INDENT * 0.75;
                let inner = self.inset(ui, INDENT * 0.75, width, |tree, ui| {
                    tree.content(ui, block, size);
                });
                let bar = Rect::from_min_max(corner, pos2(corner.x + 3.0, inner.bottom()));
                ui.painter().rect_filled(bar, 1.0, colors.border);
            }
            BlockKind::List(first) => self.list(ui, block, *first),
            BlockKind::Item(_) => self.content(ui, block, size),
            BlockKind::Code(language) => self.code(ui, block, language),
            BlockKind::Table(alignments) => self.table(ui, block, alignments),
            BlockKind::Rule => {
                ui.separator();
            }
            BlockKind::Html | BlockKind::Metadata => {
                let text = block.text();
                self.boxed(ui, text.trim_end(), colors.weak);
            }
            BlockKind::Footnote(name) => {
                let mark = RichText::new(format!("[{name}]"))
                    .color(colors.weak)
                    .size(size * 0.85);
                ui.label(mark);
                let width = ui.available_width() - INDENT;
                self.inset(ui, INDENT, width, |tree, ui| tree.content(ui, block, size));
            }
            BlockKind::Definition { title: false } => {
                let width = ui.available_width() - INDENT;
                self.inset(ui, INDENT, width, |tree, ui| tree.content(ui, block, size));
            }
            BlockKind::Definition { title: true } => self.line(ui, &block.inlines, size, true),
            BlockKind::Paragraph | BlockKind::Math | BlockKind::Cell | BlockKind::Row { .. } => {
                self.content(ui, block, size);
            }
        }
    }

    /// Собственный текст блока и вложенные блоки.
    fn content(&mut self, ui: &mut Ui, block: &Block, size: f32) {
        if !block.inlines.is_empty() {
            self.line(ui, &block.inlines, size, false);
        }
        for child in &block.children {
            self.block(ui, child);
        }
    }

    /// Блок с отступом слева. Возвращает занятую область.
    fn inset(
        &mut self,
        ui: &mut Ui,
        left: f32,
        width: f32,
        content: impl FnOnce(&mut Self, &mut Ui),
    ) -> Rect {
        let corner = ui.cursor().min + vec2(left, 0.0);
        let space = vec2(width.max(40.0), f32::INFINITY);
        let builder = UiBuilder::new().max_rect(Rect::from_min_size(corner, space));
        let mut child = ui.new_child(builder);
        content(self, &mut child);
        let used = child.min_rect();
        ui.advance_cursor_after_rect(Rect::from_min_max(
            corner - vec2(left, 0.0),
            pos2(corner.x + width, used.bottom()),
        ));
        used
    }

    fn list(&mut self, ui: &mut Ui, block: &Block, first: Option<u64>) {
        let colors = self.kit.colors;
        let size = SIZE * self.zoom;
        for (index, item) in block.children.iter().enumerate() {
            let BlockKind::Item(task) = &item.kind else {
                // Список определений состоит из других блоков.
                self.block(ui, item);
                continue;
            };
            let corner = ui.cursor().min;
            let left = INDENT * self.zoom;
            let middle = corner.y + size * 0.65;
            match (task, first) {
                (Some((done, marker)), _) => self.task(ui, *done, marker, pos2(corner.x, middle)),
                (None, Some(first)) => {
                    let number = format!("{}.", first.saturating_add(index as u64));
                    let font = FontId::proportional(size);
                    let at = pos2(corner.x + left - 6.0, corner.y);
                    let align = egui::Align2::RIGHT_TOP;
                    ui.painter().text(at, align, number, font, colors.weak);
                }
                (None, None) => {
                    let at = pos2(corner.x + left * 0.6, middle);
                    ui.painter().circle_filled(at, size * 0.16, colors.weak);
                }
            }
            let width = ui.available_width() - left;
            self.inset(ui, left, width, |tree, ui| tree.content(ui, item, size));
        }
    }

    fn task(&mut self, ui: &mut Ui, done: bool, marker: &std::ops::Range<usize>, at: egui::Pos2) {
        let side = 16.0 * self.zoom.min(1.5);
        let rect = Rect::from_center_size(at + vec2(side * 0.55, 0.0), vec2(side, side));
        let builder = UiBuilder::new()
            .max_rect(rect)
            .id_salt(("task", marker.start));
        let mut child = ui.new_child(builder);
        let mut value = done;
        child.add_enabled_ui(self.editable, |ui| {
            ui.spacing_mut().interact_size = vec2(0.0, 0.0);
            let response = ui.add(egui::Checkbox::without_text(&mut value));
            let label = self.kit.language.pick("Задача выполнена", "Task is done");
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::accesskit::Role::CheckBox, true, done, label)
            });
        });
        if value != done {
            self.pressed.task = Some((marker.clone(), value));
        }
    }

    fn boxed(&mut self, ui: &mut Ui, text: &str, color: Color32) {
        let colors = self.kit.colors;
        let font = FontId::monospace(SIZE * 0.88 * self.zoom);
        let frame = Frame::new()
            .fill(colors.panel)
            .stroke(Stroke::new(1.0, colors.border))
            .corner_radius(4.0)
            .inner_margin(8.0);
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            let text = RichText::new(text).font(font).color(color);
            ui.add(Label::new(text).wrap().selectable(true));
        });
    }

    fn code(&mut self, ui: &mut Ui, block: &Block, language: &str) {
        let colors = self.kit.colors;
        if is_diagram(language) {
            ui.add_space(4.0);
            let (kit, zoom) = (&mut *self.kit, self.zoom);
            let shown = self.figures.diagrams.show(ui, kit, &block.text(), zoom);
            if shown.is_some() {
                return ui.add_space(4.0);
            }
            let note = self.kit.language.pick(
                "Диаграмма не нарисована: такой вид не поддержан или в записи ошибка.",
                "The diagram is not drawn: its type is not supported or the text has an error.",
            );
            ui.label(RichText::new(note).small().color(colors.weak));
        }
        if !language.is_empty() {
            let name = RichText::new(language).small().color(colors.weak);
            ui.label(name);
        }
        let text = block.text();
        self.boxed(ui, text.trim_end_matches(['\n', '\r']), colors.text);
    }

    /// Строка текста с переносом. Каждая ссылка — отдельный элемент, доступный
    /// с клавиатуры.
    fn line(&mut self, ui: &mut Ui, inlines: &[Inline], size: f32, bold: bool) {
        for group in inlines.chunk_by(|one, next| !is_apart(one) && !is_apart(next)) {
            match group {
                [only] if is_apart(only) => self.apart(ui, only, size),
                _ => self.flow(ui, group, size, bold),
            }
        }
    }

    fn flow(&mut self, ui: &mut Ui, inlines: &[Inline], size: f32, bold: bool) {
        let is_blank = |inline: &Inline| !inline.is_image && inline.text.trim().is_empty();
        if inlines.iter().all(is_blank) {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            let width = ui.max_rect().width();
            let look = Look { size, bold, width };
            // Рядом с формулой вся строка, вместе со ссылками, стоит посередине.
            let is_math = inlines.iter().any(|inline| inline.equation.is_some());
            let valign = if is_math {
                Align::Center
            } else {
                Align::BOTTOM
            };
            let mut passage = Passage::new(valign);
            for (index, inline) in inlines.iter().enumerate() {
                match &inline.target {
                    Some(_) if inline.is_image => {
                        std::mem::replace(&mut passage, Passage::new(valign)).show(ui);
                        self.figure(ui, inline, size, bold);
                    }
                    Some(target) => {
                        std::mem::replace(&mut passage, Passage::new(valign)).show(ui);
                        let mut format = self.format(ui, inline.style, size, bold);
                        format.valign = valign;
                        self.link(ui, inline, target, format);
                    }
                    // После формулы отдельной строкой текст начинается с пробела.
                    None if index == 0 => {
                        let text = inline.text.trim_start();
                        self.append(ui, &mut passage, inline, text, look);
                    }
                    None => self.append(ui, &mut passage, inline, &inline.text, look),
                }
            }
            passage.show(ui);
        });
    }

    /// Формула отдельной строкой посередине.
    fn apart(&mut self, ui: &mut Ui, inline: &Inline, size: f32) {
        let width = ui.available_width();
        let Some(drawing) = self.drawing(ui, inline, size, width) else {
            return;
        };
        let format = self.format(ui, InlineStyle::default(), size, false);
        let mut passage = Passage::new(Align::Center);
        passage.formula(ui, drawing, inline, format);
        ui.add_space(size * 0.3);
        ui.vertical_centered(|ui| passage.show(ui));
        ui.add_space(size * 0.3);
    }

    /// Формула не шире `width`, если её запись разобрана.
    fn drawing(&mut self, ui: &Ui, inline: &Inline, size: f32, width: f32) -> Option<Drawing> {
        let equation = inline.equation.as_ref()?;
        let text = TextFormat::simple(FontId::proportional(size), self.kit.colors.text);
        let (fonts, is_display) = (&mut self.kit.fonts, inline.style.display);
        let ctx = ui.ctx();
        Some(ro_equations_view::fit(
            ctx, fonts, equation, &text, is_display, width,
        ))
    }

    fn append(&mut self, ui: &Ui, passage: &mut Passage, inline: &Inline, text: &str, look: Look) {
        let Look { size, bold, width } = look;
        match self.drawing(ui, inline, size, width) {
            Some(drawing) => {
                let format = self.format(ui, InlineStyle::default(), size, bold);
                passage.formula(ui, drawing, inline, format);
            }
            None => passage.text(text, self.format(ui, inline.style, size, bold)),
        }
    }

    pub(crate) fn format(
        &mut self,
        ui: &Ui,
        style: InlineStyle,
        size: f32,
        bold: bool,
    ) -> TextFormat {
        text_format(self.kit, ui.ctx(), style, size, bold)
    }

    fn link(&mut self, ui: &mut Ui, inline: &Inline, target: &str, mut format: TextFormat) {
        let colors = self.kit.colors;
        format.color = colors.accent;
        format.underline = Stroke::new(1.0, colors.accent);
        let job = LayoutJob::single_section(inline.text.clone(), format);
        let label = Label::new(job).selectable(false).sense(Sense::click());
        let response = ui.add(label).on_hover_text(target);
        self.links.push((response.rect, target.to_owned()));
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::accesskit::Role::Link, true, &inline.text)
        });
        if response.has_focus() {
            let ring = Stroke::new(2.0, colors.focus);
            let area = response.rect.expand(2.0);
            ui.painter()
                .rect_stroke(area, 2.0, ring, StrokeKind::Outside);
        }
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            self.pressed.link = Some(target.to_owned());
        }
    }

    fn table(&mut self, ui: &mut Ui, block: &Block, alignments: &[CellAlignment]) {
        let colors = self.kit.colors;
        let size = SIZE * self.zoom;
        let pad = vec2(8.0, 5.0);
        let count = block.children.iter().map(|row| row.children.len()).max();
        let count = count.unwrap_or(0);
        if count == 0 {
            return;
        }
        let widths = self.columns(ui, block, count, size, pad.x);
        let total: f32 = widths.iter().sum();
        let mut y = ui.cursor().min.y;
        let x = ui.cursor().min.x;
        for (number, row) in block.children.iter().enumerate() {
            let is_header = row.kind == BlockKind::Row { header: true };
            let place = ui.painter().add(egui::Shape::Noop);
            let (mut left, mut bottom) = (x, y + size * 1.4 + 2.0 * pad.y);
            for (index, width) in widths.iter().enumerate() {
                if let Some(cell) = row.children.get(index) {
                    let corner = pos2(left + pad.x, y + pad.y);
                    let space = vec2(width - 2.0 * pad.x, f32::INFINITY);
                    let layout = match alignments.get(index) {
                        Some(CellAlignment::Center) => Layout::top_down(Align::Center),
                        Some(CellAlignment::Right) => Layout::top_down(Align::Max),
                        _ => Layout::top_down(Align::Min),
                    };
                    let area = Rect::from_min_size(corner, space);
                    let builder = UiBuilder::new().max_rect(area).layout(layout);
                    let mut child = ui.new_child(builder);
                    self.cell(&mut child, cell, size, is_header);
                    bottom = f32::max(bottom, child.min_rect().bottom() + pad.y);
                }
                left += width;
            }
            let area = Rect::from_min_max(pos2(x, y), pos2(x + total, bottom));
            if is_header {
                ui.painter()
                    .set(place, egui::Shape::rect_filled(area, 0.0, colors.panel));
            }
            let line = Stroke::new(1.0, colors.border);
            let mut left = x;
            for (index, width) in widths.iter().enumerate() {
                let cell = Rect::from_min_max(pos2(left, y), pos2(left + width, bottom));
                ui.painter()
                    .rect_stroke(cell, 0.0, line, StrokeKind::Middle);
                if self.editable && ui.is_rect_visible(cell) {
                    let picked = crate::table::Cell {
                        start: block.range.start,
                        row: number + 1,
                        column: index + 1,
                    };
                    if picked.interact(ui, cell, self.kit) {
                        self.pressed.cell = Some(picked);
                    }
                }
                left += width;
            }
            y = bottom;
        }
        let used = Rect::from_min_max(ui.cursor().min, pos2(x + total, y));
        ui.advance_cursor_after_rect(used);
    }

    /// Ячейка без ссылок выводится одной надписью, чтобы работало выравнивание.
    fn cell(&mut self, ui: &mut Ui, cell: &Block, size: f32, is_header: bool) {
        if cell.inlines.iter().any(|inline| inline.target.is_some()) {
            return self.line(ui, &cell.inlines, size, is_header);
        }
        let width = ui.max_rect().width();
        self.passage(ui, cell, size, is_header, width).show(ui);
    }

    fn passage(&mut self, ui: &Ui, cell: &Block, size: f32, bold: bool, width: f32) -> Passage {
        let mut passage = Passage::new(Align::Center);
        for inline in cell.inlines.iter().filter(|inline| !inline.is_image) {
            let look = Look { size, bold, width };
            self.append(ui, &mut passage, inline, &inline.text, look);
        }
        passage
    }

    /// Ширина столбцов по содержимому, сжатая до ширины окна.
    fn columns(&mut self, ui: &Ui, block: &Block, count: usize, size: f32, pad: f32) -> Vec<f32> {
        let mut widths = vec![48.0_f32; count];
        for row in &block.children {
            for (index, cell) in row.children.iter().enumerate() {
                let is_header = row.kind == BlockKind::Row { header: true };
                let passage = self.passage(ui, cell, size, is_header, f32::INFINITY);
                let figures = cell.inlines.iter().filter(|inline| inline.is_image);
                let figures: f32 = figures.map(|one| self.figure_width(ui, one, size)).sum();
                let own = passage.width(ui) + figures + 2.0 * pad + 2.0;
                widths[index] = widths[index].max(own);
            }
        }
        let total: f32 = widths.iter().sum();
        let free = ui.available_width() - 2.0;
        if total <= free {
            return widths;
        }
        // Широкие столбцы сжимаются сильнее, узкие сохраняют ширину.
        let fair = free / count as f32;
        let narrow: f32 = widths.iter().filter(|width| **width <= fair).sum();
        let wide: f32 = widths.iter().filter(|width| **width > fair).sum();
        let ratio = ((free - narrow) / wide.max(1.0)).max(0.0);
        let shrink = |width: f32| {
            if width <= fair {
                width
            } else {
                (width * ratio).max(48.0)
            }
        };
        widths.into_iter().map(shrink).collect()
    }
}

/// Блок кода с диаграммой Mermaid.
pub(crate) fn is_diagram(language: &str) -> bool {
    let word = language.split_whitespace().next();
    word.is_some_and(|word| word.eq_ignore_ascii_case("mermaid"))
}

/// Во сколько раз заголовок крупнее текста. Уровень 0 — обычный текст.
pub(crate) fn heading_scale(level: u8) -> f32 {
    let scales = [1.0, 2.0, 1.6, 1.3, 1.15, 1.0, 0.9];
    scales[usize::from(level).min(scales.len() - 1)]
}

/// Оформление отрывка: начертание, код, формула без рисунка.
pub(crate) fn text_format(
    kit: &mut Kit,
    ctx: &egui::Context,
    style: InlineStyle,
    size: f32,
    bold: bool,
) -> TextFormat {
    let colors = kit.colors;
    let mono = style.code || style.html || style.math;
    if mono {
        return TextFormat {
            font_id: FontId::monospace(size * 0.92),
            color: if style.html { colors.weak } else { colors.text },
            background: colors.panel,
            italics: style.math,
            ..TextFormat::default()
        };
    }
    let face = kit.fonts.face(ctx, None, bold || style.bold, style.italic);
    let mut format = TextFormat {
        italics: face.slant,
        coords: face.coords,
        ..TextFormat::simple(FontId::new(size, face.family), colors.text)
    };
    if style.underline {
        format.underline = Stroke::new(1.0, colors.text);
    }
    if style.strike {
        format.strikethrough = Stroke::new(1.0, colors.text);
    }
    format
}

/// Формула, которая стоит отдельной строкой.
fn is_apart(inline: &Inline) -> bool {
    inline.style.display && inline.equation.is_some() && inline.target.is_none()
}

/// Короткий встроенный Markdown без редактора, каталога изображений и правки.
/// Обработку явно нажатой ссылки оставляем вызывающему окну.
pub fn read_only(ui: &mut Ui, kit: &mut Kit, blocks: &[Block]) -> Option<String> {
    let mut figures = Figures::default();
    let mut tree = Tree {
        kit,
        figures: &mut figures,
        zoom: 1.0,
        editable: false,
        pressed: Pressed::default(),
        links: Vec::new(),
    };
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 0.0;
        ui.spacing_mut().item_spacing.y = 6.0;
        for block in blocks {
            tree.block(ui, block);
        }
    });
    tree.pressed.link
}
