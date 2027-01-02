//! Отрисовка видимых ячеек, заголовков, выделения и диаграмм.

use std::collections::HashSet;
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, Color32, FontId, Galley, Painter, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use ro_calc::{
    CalculationState, Cell, CellKey, CellView, Range, SheetId, Value, ValueSource, column_name,
};
use ro_i18n::Language;
use ro_sheets::{
    CellBorders, CellFormat, ChartAnchor, Corner, HorizontalAlign, SheetLayout, SheetsSession,
    ShownCell, VerticalAlign, Workbook,
};
use ro_view_kit::{Kit, rgb};

use crate::highlight::paint_bar;
use crate::icons::paint_icon;
use crate::lane::Span;
use crate::text::{fit_number, readable};
use crate::view::{Areas, SheetsView};

/// Отступ текста от границы ячейки.
pub(crate) const PADDING: f32 = 3.0;
/// Шаг отступа при масштабе 100 %: три пробела обычного шрифта Excel.
const INDENT: f32 = 9.0;

/// Место, которое отступ занимает у края ячейки.
pub(crate) fn indent(format: &CellFormat, scale: f32) -> f32 {
    f32::from(format.shown_indent()) * INDENT * scale
}
/// Столько столбцов слева от видимых проверяется на выступающий текст.
const OVERFLOW: u32 = 12;

struct Pane<'a> {
    painter: Painter,
    rows: &'a Span,
    columns: &'a Span,
}

struct Sheet<'a> {
    book: &'a Workbook,
    layout: &'a SheetLayout,
    origin: Vec2,
    scale: f32,
    language: Language,
    /// На бумаге нет линий сетки и служебных уголков.
    is_print: bool,
}

impl SheetsView {
    /// Готовит условное форматирование показанных ячеек, в том числе тех
    /// слева, чей текст сюда выступает.
    pub(crate) fn highlight(&mut self, book: &Workbook) {
        if !self.highlighter.is_active() {
            return;
        }
        let (rows, columns) = (self.rows.spans(), self.columns.spans());
        let mut cells = Vec::new();
        for (rows, columns) in rows
            .iter()
            .flat_map(|rows| columns.iter().map(move |columns| (rows, columns)))
        {
            let first = columns.indices.start.saturating_sub(OVERFLOW);
            let visible: Vec<_> = self.columns.visible(first..columns.indices.end).collect();
            for row in self.rows.visible(rows.indices.clone()) {
                cells.extend(visible.iter().map(|&column| Cell::new(row, column)));
            }
        }
        // Объединённую область красит её первая ячейка, даже невидимая.
        // Учитываем только области, пересекающие один из участков окна.
        let sheet = self.seen_sheet().and_then(|sheet| book.layout(sheet));
        let merged = sheet.into_iter().flat_map(|layout| &layout.merged);
        let intersects = |spans: &[Span], start: u32, end: u32| {
            spans
                .iter()
                .any(|span| span.indices.start <= end && start < span.indices.end)
        };
        cells.extend(
            merged
                .filter(|range| {
                    intersects(&rows, range.start.row, range.end.row)
                        && intersects(&columns, range.start.column, range.end.column)
                })
                .map(|range| range.start),
        );
        self.highlighter.prepare(book, cells.into_iter());
    }

    pub(crate) fn paint(
        &self,
        ui: &Ui,
        kit: &mut Kit,
        session: &SheetsSession,
        areas: &Areas,
        scale: f32,
        has_focus: bool,
    ) {
        let colors = kit.colors;
        let sheet = session.selection().sheet;
        let Some(layout) = session.model().layout(sheet) else {
            return;
        };
        let sheet = Sheet {
            book: session.model(),
            layout,
            origin: areas.cells.min.to_vec2(),
            scale,
            language: kit.language,
            is_print: false,
        };
        ui.painter().rect_filled(areas.cells, 0.0, colors.surface);
        let (rows, columns) = (self.rows.spans(), self.columns.spans());
        for rows in &rows {
            for columns in &columns {
                let clip = Rect::from_min_max(
                    pos2(columns.from as f32, rows.from as f32),
                    pos2(columns.to as f32, rows.to as f32),
                );
                let pane = Pane {
                    painter: ui.painter_at(clip.translate(sheet.origin).intersect(ui.clip_rect())),
                    rows,
                    columns,
                };
                self.fills(&pane, &sheet, kit);
                self.texts(ui, &pane, &sheet, kit);
                self.comments(&pane, &sheet, kit);
                let place = (sheet.origin, scale);
                self.paint_objects(&pane.painter, (sheet.book, sheet.layout), place, kit);
                self.others(ui, &pane, &sheet, session.selection().sheet);
                self.selection(&pane, &sheet, session, kit, has_focus);
            }
        }
        self.headers(ui, areas, session, kit, &rows, &columns);
        self.frozen_lines(ui, areas, kit);
    }

    /// Рисует ту же часть листа для страницы: без заголовков и выделения.
    pub(crate) fn paint_print(
        &self,
        ui: &Ui,
        kit: &mut Kit,
        (book, sheet): (&Workbook, SheetId),
        (area, scale, has_grid): (Rect, f32, bool),
    ) {
        let Some(layout) = book.layout(sheet) else {
            return;
        };
        let sheet = Sheet {
            book,
            layout,
            origin: area.min.to_vec2(),
            scale,
            language: kit.language,
            is_print: true,
        };
        for rows in &self.rows.spans() {
            for columns in &self.columns.spans() {
                // Линии по краю листа выходят за ячейки на полточки.
                let edge = area.expand(1.0).intersect(ui.clip_rect());
                let pane = Pane {
                    painter: ui.painter_at(edge),
                    rows,
                    columns,
                };
                if has_grid {
                    self.grid_lines(&pane, &sheet, Stroke::new(0.5, Color32::GRAY));
                }
                self.fills(&pane, &sheet, kit);
                self.texts(ui, &pane, &sheet, kit);
                let place = (sheet.origin, sheet.scale);
                self.paint_objects(&pane.painter, (sheet.book, sheet.layout), place, kit);
            }
        }
    }

    fn grid_lines(&self, pane: &Pane<'_>, sheet: &Sheet<'_>, line: Stroke) {
        let clip = pane.painter.clip_rect();
        for row in self.rows.visible(pane.rows.indices.clone()) {
            let y = (self.rows.place(row) + self.rows.axis.size(row)) as f32 + sheet.origin.y;
            pane.painter.hline(clip.x_range(), y - 0.5, line);
        }
        for column in self.columns.visible(pane.columns.indices.clone()) {
            let end = self.columns.place(column) + self.columns.axis.size(column);
            let x = end as f32 + sheet.origin.x;
            pane.painter.vline(x - 0.5, clip.y_range(), line);
        }
    }

    fn fills(&self, pane: &Pane<'_>, sheet: &Sheet<'_>, kit: &Kit) {
        let line = Stroke::new(1.0, kit.colors.border.gamma_multiply(0.75));
        if sheet.layout.show_grid && !sheet.is_print {
            self.grid_lines(pane, sheet, line);
        }
        // Линии поверх всех заливок: толстая заходит на соседнюю ячейку.
        let mut framed = Vec::new();
        let mut painted = HashSet::new();
        let columns: Vec<_> = self.columns.visible(pane.columns.indices.clone()).collect();
        for row in self.rows.visible(pane.rows.indices.clone()) {
            for &column in &columns {
                let cell = Cell::new(row, column);
                // Если начало объединения скрыто фильтром, берём его
                // оформление при первом видимом фрагменте каждого окна.
                let merged = sheet.layout.merged_at(cell);
                let cell = match merged {
                    Some(range) if painted.insert(range.start) => range.start,
                    Some(_) => continue,
                    None => cell,
                };
                let key = CellKey::new(sheet.layout.id, cell);
                let format = self.highlighter.format(sheet.book, key);
                let bar = self.highlighter.look(cell).and_then(|look| look.bar);
                let is_plain = format.fill.is_none() && bar.is_none();
                if is_plain && merged.is_none() && format.borders == [None; 4] {
                    continue;
                }
                let rect = self.cell_rect(sheet.book, cell).translate(sheet.origin);
                let fill = match (format.fill, merged) {
                    (Some(fill), _) => Some(rgb(fill)),
                    (None, Some(_)) => Some(kit.colors.surface),
                    (None, None) => None,
                };
                if let Some(fill) = fill {
                    // Линия сетки справа и снизу принадлежит ячейке.
                    let inner = Rect::from_min_max(rect.min, rect.max - vec2(1.0, 1.0));
                    pane.painter.rect_filled(inner, 0.0, fill);
                }
                if let Some(bar) = bar {
                    let surface = fill.unwrap_or(kit.colors.surface);
                    paint_bar(&pane.painter, rect, &bar, surface);
                }
                framed.push((rect, self.borders(sheet, cell, merged)));
            }
        }
        let corner = (!sheet.is_print).then(|| pane.painter.clip_rect().min);
        for (rect, borders) in framed {
            crate::border::paint(&pane.painter, rect, borders, kit, corner);
        }
    }

    /// Границы ячейки. Объединённая область берёт их у своих крайних ячеек.
    fn borders(&self, sheet: &Sheet<'_>, cell: Cell, merged: Option<Range>) -> CellBorders {
        let of = |cell: Cell| {
            let key = CellKey::new(sheet.layout.id, cell);
            self.highlighter.format(sheet.book, key).borders
        };
        let Some(area) = merged else {
            return of(cell);
        };
        let [left, _, top, _] = of(area.start);
        let [_, right, _, _] = of(Cell::new(area.start.row, area.end.column));
        let [_, _, _, bottom] = of(Cell::new(area.end.row, area.start.column));
        [left, right, top, bottom]
    }

    fn texts(&self, ui: &Ui, pane: &Pane<'_>, sheet: &Sheet<'_>, kit: &mut Kit) {
        let first = pane.columns.indices.start;
        // Длинный текст из невидимых столбцов слева тоже выступает сюда.
        let from = match first >= self.columns.frozen {
            true => first.saturating_sub(OVERFLOW).max(self.columns.frozen),
            false => first,
        };
        let columns: Vec<_> = self
            .columns
            .visible(from..pane.columns.indices.end)
            .collect();
        for row in self.rows.visible(pane.rows.indices.clone()) {
            for &column in &columns {
                let cell = Cell::new(row, column);
                let key = CellKey::new(sheet.layout.id, cell);
                if self.edit.as_ref().is_some_and(|edit| edit.key == key) {
                    continue;
                }
                let anchor = sheet.layout.merged_at(cell).map(|range| range.start);
                if anchor.is_some_and(|start| start != cell) {
                    continue;
                }
                let format = self.highlighter.format(sheet.book, key);
                let shown = sheet.book.shown_as(key, &format, sheet.language);
                if !shown.text.is_empty() {
                    self.text(ui, pane, sheet, kit, cell, &shown);
                }
                self.mark(pane, sheet, kit, cell, &shown.state);
            }
        }
    }

    fn text(
        &self,
        ui: &Ui,
        pane: &Pane<'_>,
        sheet: &Sheet<'_>,
        kit: &mut Kit,
        cell: Cell,
        shown: &ShownCell,
    ) {
        let key = CellKey::new(sheet.layout.id, cell);
        let format = &*self.highlighter.format(sheet.book, key);
        let look = self.highlighter.look(cell);
        let mut rect = self.cell_rect(sheet.book, cell).translate(sheet.origin);
        if let Some(icon) = look.and_then(|look| look.icon) {
            let side = (format.size as f32 * sheet.scale).min(rect.height() - 2.0);
            let top = match format.vertical {
                VerticalAlign::Top => rect.top() + 1.0,
                VerticalAlign::Center => rect.center().y - side / 2.0,
                VerticalAlign::Bottom => rect.bottom() - 2.0 - side,
            };
            if side > 2.0 {
                let place = pos2(rect.left() + PADDING, top);
                let place = Rect::from_min_size(place, vec2(side, side));
                let painter = pane
                    .painter
                    .with_clip_rect(rect.intersect(pane.painter.clip_rect()));
                paint_icon(&painter, place, icon);
                rect.min.x = (rect.min.x + side + PADDING).min(rect.max.x);
            }
        }
        if look.is_some_and(|look| look.hides_value) {
            return;
        }
        let background = format.fill.map_or(kit.colors.surface, rgb);
        // Цвет правила важнее цвета из числового формата.
        let color = look.and_then(|look| look.format.color).or(shown.color);
        let color = match color.filter(|color| *color != [0, 0, 0]) {
            Some(color) => readable(rgb(color), background),
            None if format.fill.is_some() => readable(Color32::BLACK, background),
            None => kit.colors.text,
        };
        let glyphs = glyphs(ui, kit, format, color, sheet.scale);
        let indent = indent(format, sheet.scale);
        let inner = rect.width() - 2.0 * PADDING - indent;
        let measure = |text: &str, wrap: f32| layout(ui, text, &glyphs, wrap);
        let wrap = if format.wrap {
            inner.max(1.0)
        } else {
            f32::INFINITY
        };
        let mut galley = measure(&shown.text, wrap);
        if shown.is_number && galley.size().x > inner {
            let value = sheet.book.book.value(key);
            let mut fits = |text: &str| measure(text, f32::INFINITY).size().x <= inner;
            let shorter = match (value, format.number.is_general()) {
                (Value::Number(number), true) => fit_number(number, sheet.language, &mut fits),
                _ => None,
            };
            let text = shorter.unwrap_or_else(|| {
                let one = measure("#", f32::INFINITY).size().x.max(1.0);
                "#".repeat((inner / one).floor().max(1.0) as usize)
            });
            galley = measure(&text, f32::INFINITY);
        }
        let x = match shown.align {
            HorizontalAlign::Right => rect.right() - PADDING - indent - galley.size().x,
            HorizontalAlign::Center => rect.center().x - galley.size().x / 2.0,
            _ => rect.left() + PADDING + indent,
        };
        let y = match format.vertical {
            VerticalAlign::Top => rect.top() + 1.0,
            VerticalAlign::Center => rect.center().y - galley.size().y / 2.0,
            VerticalAlign::Bottom => rect.bottom() - 1.0 - galley.size().y,
        };
        let overflows = !shown.is_number && !format.wrap && galley.size().x > inner;
        let clip = match overflows {
            true => self.overflow(sheet, cell, rect, x, galley.size().x),
            false => rect,
        };
        let painter = pane
            .painter
            .with_clip_rect(clip.intersect(pane.painter.clip_rect()));
        let at = pos2(x, y);
        // Проверяем только введённый текст, без результатов формул (включая
        // разлив) и подстановок формата. Волна обрезается так же, как текст.
        if kit.proof.is_on
            && !sheet.is_print
            && !shown.is_number
            && painter.clip_rect().is_positive()
            && let CellView {
                source: ValueSource::Input,
                value: Value::Text(text),
                ..
            } = sheet.book.book.view(key)
            && text.as_ref() == shown.text
        {
            let symbol = |offset| text[..offset].chars().count();
            kit.proof.mark(&painter, &galley, at, &text, symbol);
        }
        painter.galley(at, galley, color);
    }

    /// Место для длинного текста: пустые соседние ячейки.
    fn overflow(&self, sheet: &Sheet<'_>, cell: Cell, rect: Rect, x: f32, width: f32) -> Rect {
        let is_blank = |column: u32| {
            let cell = Cell::new(cell.row, column);
            let key = CellKey::new(sheet.layout.id, cell);
            sheet.book.book.value(key).is_blank() && sheet.layout.merged_at(cell).is_none()
        };
        let mut clip = rect;
        let mut column = cell.column + 1;
        while clip.right() < x + width && column < self.columns.axis.count() && is_blank(column) {
            clip.max.x += self.columns.axis.size(column) as f32;
            column += 1;
        }
        let mut column = cell.column;
        while clip.left() > x && column > 0 && is_blank(column - 1) {
            column -= 1;
            clip.min.x -= self.columns.axis.size(column) as f32;
        }
        clip
    }

    /// Уголок на ячейке, чьё значение не соответствует текущим данным.
    fn mark(
        &self,
        pane: &Pane<'_>,
        sheet: &Sheet<'_>,
        kit: &Kit,
        cell: Cell,
        state: &CalculationState,
    ) {
        let color = match state {
            _ if sheet.is_print => return,
            CalculationState::Current => return,
            CalculationState::Stale => kit.colors.warning,
            CalculationState::Circular | CalculationState::Unsupported(_) => kit.colors.error,
        };
        let corner = self.cell_rect(sheet.book, cell).translate(sheet.origin).min;
        let points = vec![corner, corner + vec2(7.0, 0.0), corner + vec2(0.0, 7.0)];
        pane.painter
            .add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    }

    /// Уголок у ячеек с примечаниями.
    fn comments(&self, pane: &Pane<'_>, sheet: &Sheet<'_>, kit: &Kit) {
        for comment in &sheet.layout.comments {
            if !pane.rows.indices.contains(&comment.cell.row) {
                continue;
            }
            let rect = self.cell_rect(sheet.book, comment.cell);
            let rect = rect.translate(sheet.origin);
            if !rect.is_positive() || !rect.intersects(pane.painter.clip_rect()) {
                continue;
            }
            let color = match (comment.is_note, comment.thread.is_resolved) {
                (true, _) => kit.colors.error,
                (_, true) => kit.colors.weak,
                _ => kit.colors.accent,
            };
            let corner = rect.right_top();
            let points = vec![corner - vec2(7.0, 0.0), corner, corner + vec2(0.0, 7.0)];
            pane.painter
                .add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
        }
    }

    pub(crate) fn anchor_rect(&self, anchor: &ChartAnchor, scale: f32) -> Rect {
        let place = |corner: &Corner| {
            pos2(
                self.columns.place(corner.cell.column) as f32 + corner.x as f32 * scale,
                self.rows.place(corner.cell.row) as f32 + corner.y as f32 * scale,
            )
        };
        match anchor {
            ChartAnchor::Cells { from, to } => Rect::from_two_pos(place(from), place(to)),
            ChartAnchor::Sized {
                from,
                width,
                height,
            } => Rect::from_min_size(place(from), vec2(*width as f32, *height as f32) * scale),
        }
    }

    /// Рамки участников, которые смотрят на этот же лист.
    fn others(&self, ui: &Ui, pane: &Pane<'_>, sheet: &Sheet<'_>, shown: SheetId) {
        for (selection, person) in &self.others {
            if selection.sheet != shown {
                continue;
            }
            let range = self.whole(selection.range(), sheet.layout);
            let area = self
                .range_rect(range.start, range.end)
                .translate(sheet.origin);
            let active = self
                .cell_rect(sheet.book, selection.active)
                .translate(sheet.origin);
            if area != active {
                pane.painter.rect_filled(area, 0.0, person.shade());
            }
            person.frame(ui, &pane.painter, area.shrink(1.0));
        }
    }

    fn selection(
        &self,
        pane: &Pane<'_>,
        sheet: &Sheet<'_>,
        session: &SheetsSession,
        kit: &Kit,
        has_focus: bool,
    ) {
        let selection = session.selection();
        let range = self.whole(selection.range(), sheet.layout);
        let area = self
            .range_rect(range.start, range.end)
            .translate(sheet.origin);
        let active = self
            .cell_rect(sheet.book, selection.active)
            .translate(sheet.origin);
        let colors = &kit.colors;
        for other in &self.multi.previous {
            let other = self.whole(*other, sheet.layout);
            let rect = self
                .range_rect(other.start, other.end)
                .translate(sheet.origin);
            if pane.painter.clip_rect().intersects(rect) {
                if rect.intersects(area) {
                    for part in around(rect, area) {
                        if part.is_positive() {
                            pane.painter.rect_filled(part, 0.0, colors.selection);
                        }
                    }
                } else {
                    pane.painter.rect_filled(rect, 0.0, colors.selection);
                }
                pane.painter.rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(1.5, colors.focus),
                    StrokeKind::Inside,
                );
            }
        }
        if area != active {
            // Активная ячейка остаётся без заливки: ввод попадёт в неё.
            for part in around(area, active) {
                pane.painter.rect_filled(part, 0.0, colors.selection);
            }
        }
        let width = if has_focus || self.edit.is_some() {
            2.0
        } else {
            1.0
        };
        let line = Stroke::new(width, colors.focus);
        let frame = Rect::from_min_max(area.min - vec2(1.0, 1.0), area.max);
        pane.painter
            .rect_stroke(frame, 0.0, line, StrokeKind::Inside);
        if let Some(handle) = self.handle(selection, sheet.book) {
            let handle = handle.translate(sheet.origin);
            pane.painter.rect_filled(handle, 1.0, colors.focus);
            let border = Stroke::new(1.0, colors.surface);
            pane.painter
                .rect_stroke(handle, 1.0, border, StrokeKind::Outside);
        }
        if let Some(target) = self.fill_target(selection, sheet.book) {
            let target = self
                .range_rect(target.start, target.end)
                .translate(sheet.origin);
            let line = Stroke::new(1.0, colors.accent);
            pane.painter
                .rect_stroke(target, 0.0, line, StrokeKind::Inside);
        }
        let spill = sheet.book.book.spill_range(selection.key());
        if let Some(range) = spill.filter(|range| !range.is_single()) {
            let rect = self
                .range_rect(range.start, range.end)
                .translate(sheet.origin);
            let line = Stroke::new(1.0, colors.accent);
            pane.painter
                .rect_stroke(rect, 0.0, line, StrokeKind::Inside);
        }
        self.references(pane, sheet, kit);
    }

    /// Ячейки, на которые ссылается формула в поле ввода.
    fn references(&self, pane: &Pane<'_>, sheet: &Sheet<'_>, kit: &Kit) {
        let Some(edit) = &self.edit else { return };
        for (index, range) in edit
            .references(sheet.layout.id, sheet.book)
            .iter()
            .enumerate()
        {
            let color = kit.colors.kinds[index % kit.colors.kinds.len()];
            let rect = self
                .range_rect(range.start, range.end)
                .translate(sheet.origin);
            pane.painter
                .rect_filled(rect, 0.0, color.gamma_multiply(0.12));
            let line = Stroke::new(1.5, color);
            pane.painter
                .rect_stroke(rect, 0.0, line, StrokeKind::Inside);
        }
    }

    fn headers(
        &self,
        ui: &Ui,
        areas: &Areas,
        session: &SheetsSession,
        kit: &Kit,
        rows: &[Span],
        columns: &[Span],
    ) {
        let colors = &kit.colors;
        let range = session.selection().range();
        let line = Stroke::new(1.0, colors.border);
        // Черта в заголовке показывает, где пропущены строки или столбцы.
        let hidden = Stroke::new(3.0, colors.weak);
        let font = ro_view_kit::control_font(ui, 12.0);
        let corner = Rect::from_min_max(
            pos2(areas.rows.left(), areas.columns.top()),
            areas.cells.min,
        );
        for rect in [areas.columns, areas.rows, corner] {
            ui.painter().rect_filled(rect, 0.0, colors.bar);
        }
        for span in columns {
            let clip = Rect::from_x_y_ranges(
                areas.cells.left() + span.from as f32..=areas.cells.left() + span.to as f32,
                areas.columns.y_range(),
            );
            let painter = ui.painter_at(clip);
            for (column, size) in self.columns.boundaries(span.indices.clone()) {
                let size = size as f32;
                let left = areas.cells.left() + self.columns.place(column) as f32;
                let rect = Rect::from_min_size(pos2(left, clip.top()), vec2(size, clip.height()));
                let is_chosen = std::iter::once(&range)
                    .chain(&self.multi.previous)
                    .any(|r| (r.start.column..=r.end.column).contains(&column));
                if size <= 0.0 {
                    let is_first = column == 0 || self.columns.axis.size(column - 1) > 0.0;
                    if is_first {
                        painter.vline(left, rect.y_range(), hidden);
                    }
                    continue;
                }
                let name = column_name(column);
                header(&painter, rect, &name, is_chosen, kit, &font);
                painter.vline(rect.right() - 0.5, rect.y_range(), line);
            }
        }
        for span in rows {
            let clip = Rect::from_x_y_ranges(
                areas.rows.x_range(),
                areas.cells.top() + span.from as f32..=areas.cells.top() + span.to as f32,
            );
            let painter = ui.painter_at(clip);
            for (row, size) in self.rows.boundaries(span.indices.clone()) {
                let size = size as f32;
                let top = areas.cells.top() + self.rows.place(row) as f32;
                let rect = Rect::from_min_size(pos2(clip.left(), top), vec2(clip.width(), size));
                let is_chosen = std::iter::once(&range)
                    .chain(&self.multi.previous)
                    .any(|r| (r.start.row..=r.end.row).contains(&row));
                if size <= 0.0 {
                    let is_first = row == 0 || self.rows.axis.size(row - 1) > 0.0;
                    if is_first {
                        painter.hline(rect.x_range(), top, hidden);
                    }
                    continue;
                }
                let name = (row + 1).to_string();
                header(&painter, rect, &name, is_chosen, kit, &font);
                painter.hline(rect.x_range(), rect.bottom() - 0.5, line);
            }
        }
        let painter = ui.painter();
        painter.hline(
            corner.left()..=areas.cells.right(),
            corner.bottom() - 0.5,
            line,
        );
        painter.vline(
            corner.right() - 0.5,
            corner.top()..=areas.cells.bottom(),
            line,
        );
    }

    fn frozen_lines(&self, ui: &Ui, areas: &Areas, kit: &Kit) {
        let line = Stroke::new(1.0, kit.colors.weak);
        let painter = ui.painter_at(areas.cells);
        if self.columns.frozen > 0 {
            let x = areas.cells.left() + self.columns.frozen_size() as f32 - 0.5;
            painter.vline(x, areas.cells.y_range(), line);
        }
        if self.rows.frozen > 0 {
            let y = areas.cells.top() + self.rows.frozen_size() as f32 - 0.5;
            painter.hline(areas.cells.x_range(), y, line);
        }
    }
}

fn header(painter: &Painter, rect: Rect, name: &str, chosen: bool, kit: &Kit, font: &FontId) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let colors = &kit.colors;
    let color = match chosen {
        true => {
            painter.rect_filled(rect, 0.0, colors.hover);
            colors.accent
        }
        false => colors.weak,
    };
    // Низкая строка оставляет номер только при достаточной высоте.
    if rect.height() >= 9.0 {
        let font = FontId::new(font.size.min(rect.height() - 1.0), font.family.clone());
        painter.text(rect.center(), Align2::CENTER_CENTER, name, font, color);
    }
}

/// Части области без выреза.
fn around(area: Rect, hole: Rect) -> [Rect; 4] {
    let hole = hole.intersect(area);
    [
        Rect::from_min_max(area.min, pos2(area.right(), hole.top())),
        Rect::from_min_max(pos2(area.left(), hole.bottom()), area.max),
        Rect::from_min_max(
            pos2(area.left(), hole.top()),
            pos2(hole.left(), hole.bottom()),
        ),
        Rect::from_min_max(
            pos2(hole.right(), hole.top()),
            pos2(area.right(), hole.bottom()),
        ),
    ]
}

pub(crate) fn glyphs(
    ui: &Ui,
    kit: &mut Kit,
    format: &CellFormat,
    color: Color32,
    scale: f32,
) -> TextFormat {
    let face = kit
        .fonts
        .face(ui.ctx(), Some(&format.font), format.bold, format.italic);
    let font = FontId::new(format.size as f32 * scale, face.family);
    let thin = Stroke::new((scale * 0.7).max(1.0), color);
    TextFormat {
        italics: face.slant,
        coords: face.coords,
        underline: if format.underline { thin } else { Stroke::NONE },
        strikethrough: if format.strike { thin } else { Stroke::NONE },
        ..TextFormat::simple(font, color)
    }
}

pub(crate) fn layout(ui: &Ui, text: &str, glyphs: &TextFormat, wrap: f32) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.to_owned(), glyphs.clone());
    job.wrap = TextWrapping::wrap_at_width(wrap);
    job.break_on_newline = wrap.is_finite();
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}
