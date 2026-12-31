//! Указатель в сетке: выделение, маркер заполнения, ширина столбцов и ссылки
//! для формулы.

use egui::{CursorIcon, Pos2, Rect, Response, Ui, Vec2, pos2, vec2};
use ro_calc::{Cell, CellKey, Range};
use ro_i18n::{Language, Phrase};
use ro_sheets::{
    EditError, Operation, Selection, SeriesKind, SheetLayout, SheetsSession, SheetsTransaction,
    SlicerId, Workbook,
};

use crate::edit::{Edit, Finish};
use crate::picture::{Grip, ObjectId};
use crate::slicer::Button;
use crate::view::{Areas, SheetsView, commit};

/// Расстояние до границы столбца, на котором её можно тянуть.
const GRAB: f64 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) enum Drag {
    #[default]
    None,
    Cells,
    Columns(u32),
    Rows(u32),
    /// Маркер заполнения и ячейка под указателем.
    Fill(Cell),
    /// Ссылка, которую вводят указателем.
    Reference(Cell),
    /// Граница столбца и его ширина в точках экрана.
    Width(u32, f64),
    Height(u32, f64),
    /// Рисунок или диаграмма, за что взяли и насколько сдвинули.
    Object(ObjectId, Grip, Vec2),
}

/// Над чем находится указатель.
enum Place {
    Cell(Cell),
    Column(u32),
    Row(u32),
    Corner,
    ColumnEdge(u32),
    RowEdge(u32),
    Handle,
    Object(ObjectId, Grip),
    Button(SlicerId, Button),
}

impl SheetsView {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pointer(
        &mut self,
        ui: &Ui,
        session: &mut SheetsSession,
        response: &Response,
        areas: &Areas,
        scale: f32,
        editable: bool,
        language: Language,
    ) -> Result<(), EditError> {
        if let Some(point) = response.hover_pos() {
            let icon = match self.place_at(point, areas, session) {
                Some(Place::ColumnEdge(_)) if editable => CursorIcon::ResizeHorizontal,
                Some(Place::RowEdge(_)) if editable => CursorIcon::ResizeVertical,
                Some(Place::Handle) if editable => CursorIcon::Crosshair,
                Some(Place::Object(_, Grip::Body)) if editable => CursorIcon::Move,
                Some(Place::Object(_, Grip::Corner(right, bottom))) if editable => {
                    match right == bottom {
                        true => CursorIcon::ResizeNwSe,
                        false => CursorIcon::ResizeNeSw,
                    }
                }
                Some(Place::Button(..)) if editable => CursorIcon::PointingHand,
                _ => CursorIcon::Default,
            };
            ui.ctx().set_cursor_icon(icon);
        }
        let Some(point) = ro_view_kit::pointer_pos(ui, response) else {
            return Ok(());
        };
        let (pressed, modifiers) =
            ui.input(|input| (input.pointer.primary_pressed(), input.modifiers));
        // Отпускание после нажатия тоже даёт clicked(). Обрабатываем жест один раз.
        let pressed = pressed && (response.clicked() || response.is_pointer_button_down_on());
        let place = self.place_at(point, areas, session);
        if response.double_clicked()
            && editable
            && !modifiers.command
            && !modifiers.ctrl
            && self.edit.is_none()
        {
            return self.double_click(session, place, language);
        }
        if let Some(Place::Button(id, button)) = place
            && response.clicked()
            && editable
        {
            let is_added = modifiers.command || modifiers.ctrl || modifiers.shift;
            self.drag = Drag::None;
            return self.press_slicer(session, (id, button), is_added);
        }
        if response.secondary_clicked() {
            response.request_focus();
            self.finish(session, Finish::Keep, language)?;
            self.aim(session, place);
            return Ok(());
        }
        if pressed && let Some(place) = place {
            self.press(session, response, place, modifiers, editable, language)?;
        }
        // При отпускании egui передаёт фокус сетке. Вернуть его полю,
        // не вставляя адрес второй раз.
        if response.clicked()
            && !pressed
            && matches!(self.drag, Drag::Reference(_))
            && let Some(edit) = &mut self.edit
        {
            edit.refocus();
        }
        if response.dragged_by(egui::PointerButton::Primary) {
            self.pull(ui, session, response, point, areas);
        }
        if response.drag_stopped() || response.clicked() {
            // Ctrl, а на Mac Option меняет копирование и ряд местами.
            let flip = ui.input(|input| input.modifiers.ctrl || input.modifiers.alt);
            let kind = match flip {
                true => SeriesKind::Flip,
                false => SeriesKind::Auto,
            };
            return self.drop_drag(session, scale, kind);
        }
        Ok(())
    }

    /// Выделяет место под контекстным меню, если оно вне выделения.
    fn aim(&self, session: &mut SheetsSession, place: Option<Place>) {
        let range = session.selection().range();
        let (last_row, last_column) = (self.rows.axis.count() - 1, self.columns.axis.count() - 1);
        match place {
            Some(Place::Cell(cell)) if !range.contains(cell) => select(session, cell, cell),
            Some(Place::Column(column) | Place::ColumnEdge(column)) => {
                let (top, bottom) = (Cell::new(0, column), Cell::new(last_row, column));
                if !(range.contains(top) && range.contains(bottom)) {
                    select(session, top, bottom);
                }
            }
            Some(Place::Row(row) | Place::RowEdge(row)) => {
                let (left, right) = (Cell::new(row, 0), Cell::new(row, last_column));
                if !(range.contains(left) && range.contains(right)) {
                    select(session, left, right);
                }
            }
            _ => {}
        }
    }

    fn place_at(&self, point: Pos2, areas: &Areas, session: &SheetsSession) -> Option<Place> {
        let local = point - areas.cells.min;
        if areas.cells.contains(point) {
            if self.edit.is_none()
                && let Some((id, grip)) = self.object_at(session, local.to_pos2())
            {
                if let (ObjectId::Slicer(id), Grip::Body) = (id, grip) {
                    let button = self.slicer_button(session.model(), id, local.to_pos2());
                    if let Some(button) = button {
                        return Some(Place::Button(id, button));
                    }
                }
                return Some(Place::Object(id, grip));
            }
            let handle = self.handle(session.selection(), session.model());
            let is_handle = handle.is_some_and(|rect| rect.expand(3.0).contains(local.to_pos2()));
            return Some(match is_handle && self.edit.is_none() {
                true => Place::Handle,
                false => Place::Cell(self.cell_at(point, areas.cells)),
            });
        }
        if areas.columns.contains(point) {
            let position = f64::from(local.x);
            let shift = match position < self.columns.frozen_size() {
                true => 0.0,
                false => self.columns.scroll,
            };
            return Some(match self.columns.axis.edge(position + shift, GRAB) {
                Some(column) => Place::ColumnEdge(column),
                None => Place::Column(self.columns.at(position)),
            });
        }
        if areas.rows.contains(point) {
            let position = f64::from(local.y);
            let shift = match position < self.rows.frozen_size() {
                true => 0.0,
                false => self.rows.scroll,
            };
            return Some(match self.rows.axis.edge(position + shift, GRAB) {
                Some(row) => Place::RowEdge(row),
                None => Place::Row(self.rows.at(position)),
            });
        }
        let corner = Rect::from_min_max(
            pos2(areas.rows.left(), areas.columns.top()),
            areas.cells.min,
        );
        corner.contains(point).then_some(Place::Corner)
    }

    fn press(
        &mut self,
        session: &mut SheetsSession,
        response: &Response,
        place: Place,
        modifiers: egui::Modifiers,
        editable: bool,
        language: Language,
    ) -> Result<(), EditError> {
        let add = modifiers.command || modifiers.ctrl;
        let shift = modifiers.shift && !add;
        // Щелчок по листу во время ввода формулы вставляет ссылку.
        if let (Some(edit), Place::Cell(cell)) = (&mut self.edit, &place)
            && edit.prepare_reference(add, language)
        {
            edit.point(
                Range::cell(*cell),
                session.selection().sheet,
                session.model(),
            );
            self.drag = Drag::Reference(*cell);
            return Ok(());
        }
        self.finish(session, Finish::Keep, language)?;
        response.request_focus();
        let (last_row, last_column) = (self.rows.axis.count() - 1, self.columns.axis.count() - 1);
        let active = session.selection().active;
        if matches!(place, Place::Cell(_) | Place::Column(_) | Place::Row(_)) {
            self.multi.start(session, add, shift);
        } else {
            self.multi.reset();
        }
        self.picked = match place {
            Place::Object(id, _) => Some(id),
            Place::Button(id, _) => Some(ObjectId::Slicer(id)),
            _ => None,
        };
        self.drag = match place {
            Place::Object(id, grip) if editable => Drag::Object(id, grip, Vec2::ZERO),
            Place::Cell(cell) => {
                let cell = anchor(session.model().layout(session.selection().sheet), cell);
                let active = if shift { active } else { cell };
                select(session, active, cell);
                Drag::Cells
            }
            Place::Column(column) => {
                let first = if shift { active.column } else { column };
                select(session, Cell::new(0, first), Cell::new(last_row, column));
                Drag::Columns(first)
            }
            Place::Row(row) => {
                let first = if shift { active.row } else { row };
                select(session, Cell::new(first, 0), Cell::new(row, last_column));
                Drag::Rows(first)
            }
            Place::Corner => {
                select(session, Cell::default(), Cell::new(last_row, last_column));
                Drag::None
            }
            Place::Handle if editable => Drag::Fill(active),
            Place::ColumnEdge(column) if editable => {
                Drag::Width(column, self.columns.axis.size(column))
            }
            Place::RowEdge(row) if editable => Drag::Height(row, self.rows.axis.size(row)),
            _ => Drag::None,
        };
        self.multi.track(session);
        Ok(())
    }

    fn pull(
        &mut self,
        ui: &Ui,
        session: &mut SheetsSession,
        response: &Response,
        point: Pos2,
        areas: &Areas,
    ) {
        let delta = response.drag_delta();
        match &mut self.drag {
            Drag::Width(_, width) => {
                *width = (*width + f64::from(delta.x)).max(0.0);
                return;
            }
            Drag::Height(_, height) => {
                *height = (*height + f64::from(delta.y)).max(0.0);
                return;
            }
            Drag::Object(_, _, by) => {
                *by += delta;
                return;
            }
            Drag::None => return,
            _ => {}
        }
        // За краем окна лист прокручивается, пока кнопка нажата.
        let beyond = |value: f32, low: f32, high: f32| match value {
            value if value > high => f64::from(value - high).min(40.0),
            value if value < low => -f64::from(low - value).min(40.0),
            _ => 0.0,
        };
        let cells = areas.cells;
        let across = beyond(point.x, cells.left(), cells.right());
        let down = beyond(point.y, cells.top(), cells.bottom());
        if across != 0.0 || down != 0.0 {
            self.columns.scroll += across;
            self.rows.scroll += down;
            self.columns.clamp();
            self.rows.clamp();
            ui.ctx().request_repaint();
        }
        let inside = cells.shrink(1.0).clamp(point);
        let cell = self.cell_at(inside, cells);
        let active = session.selection().active;
        match self.drag {
            Drag::Cells => select(session, active, cell),
            Drag::Columns(first) => {
                let last = self.rows.axis.count() - 1;
                select(session, Cell::new(0, first), Cell::new(last, cell.column));
            }
            Drag::Rows(first) => {
                let last = self.columns.axis.count() - 1;
                select(session, Cell::new(first, 0), Cell::new(cell.row, last));
            }
            Drag::Fill(_) => self.drag = Drag::Fill(cell),
            Drag::Reference(start) => {
                if let Some(edit) = &mut self.edit {
                    let range = Range::new(start, cell);
                    edit.point(range, session.selection().sheet, session.model());
                }
            }
            _ => {}
        }
        self.multi.track(session);
    }

    fn drop_drag(
        &mut self,
        session: &mut SheetsSession,
        scale: f32,
        kind: SeriesKind,
    ) -> Result<(), EditError> {
        self.multi.finish(session);
        let target = self.fill_target(session.selection(), session.model());
        let sheet = session.selection().sheet;
        if let Drag::Object(id, grip, by) = self.drag {
            self.drag = Drag::None;
            return self.drop_object(session, (id, grip, by), scale);
        }
        let scale = f64::from(scale);
        match std::mem::take(&mut self.drag) {
            Drag::Fill(_) => {
                let Some(range) = target else { return Ok(()) };
                extend(session, range, kind)
            }
            Drag::Width(column, width) if width != self.columns.axis.size(column) => {
                let operation = Operation::SetWidth {
                    sheet,
                    column,
                    width: Some((width / scale).clamp(0.0, 1300.0)),
                };
                let label = Phrase::new("Ширина столбца", "Column width");
                session.commit(SheetsTransaction::single(label, operation))
            }
            Drag::Height(row, height) if height != self.rows.axis.size(row) => {
                let operation = Operation::SetHeight {
                    sheet,
                    row,
                    height: Some((height / scale).clamp(0.0, 409.0)),
                };
                let label = Phrase::new("Высота строки", "Row height");
                session.commit(SheetsTransaction::single(label, operation))
            }
            _ => Ok(()),
        }
    }

    fn double_click(
        &mut self,
        session: &mut SheetsSession,
        place: Option<Place>,
        language: Language,
    ) -> Result<(), EditError> {
        self.drag = Drag::None;
        match place {
            Some(Place::Cell(_)) if self.edit.is_none() && self.hands_over_doubles => {
                self.doubled = Some(session.selection().key());
                Ok(())
            }
            Some(Place::Cell(_)) if self.edit.is_none() => {
                session.model().check_cell(session.selection().key())?;
                self.edit = Some(Edit::existing(session, language));
                Ok(())
            }
            Some(Place::Object(ObjectId::Figure(id), _)) => {
                self.write_in(session, id, None);
                Ok(())
            }
            Some(Place::Handle) => match session.model().fill_down_range(session.selection()) {
                Some(range) => extend(session, range, SeriesKind::Auto),
                None => Ok(()),
            },
            _ => Ok(()),
        }
    }

    /// Маркер в углу выделения. За него тянут, чтобы продолжить ряд.
    pub(crate) fn handle(&self, selection: &Selection, book: &Workbook) -> Option<Rect> {
        let range = self.source(selection, book);
        // Столбец или строку целиком продолжать некуда.
        let is_endless =
            range.rows() >= self.rows.axis.count() || range.columns() >= self.columns.axis.count();
        if is_endless || self.edit.is_some() || !self.multi.previous.is_empty() {
            return None;
        }
        let rect = self.range_rect(range.start, range.end);
        let corner = rect.max - vec2(1.0, 1.0);
        Some(Rect::from_center_size(corner, vec2(6.0, 6.0)))
    }

    /// Диапазон, который заполнится после отпускания маркера: вдоль одной оси.
    pub(crate) fn fill_target(&self, selection: &Selection, book: &Workbook) -> Option<Range> {
        let Drag::Fill(cell) = self.drag else {
            return None;
        };
        let Range { start, end } = self.source(selection, book);
        // Насколько указатель вышел за образец по каждой оси.
        let beyond =
            |at: u32, from: u32, to: u32| from.saturating_sub(at).max(at.saturating_sub(to));
        let down = beyond(cell.row, start.row, end.row);
        let right = beyond(cell.column, start.column, end.column);
        if down == 0 && right == 0 {
            return None;
        }
        let (mut from, mut to) = (start, end);
        if down >= right {
            (from.row, to.row) = (start.row.min(cell.row), end.row.max(cell.row));
        } else {
            from.column = start.column.min(cell.column);
            to.column = end.column.max(cell.column);
        }
        Some(Range::new(from, to))
    }

    /// Образец ряда: выделение вместе с целыми объединёнными ячейками.
    pub(crate) fn source(&self, selection: &Selection, book: &Workbook) -> Range {
        let range = selection.range();
        let layout = book.layout(selection.sheet);
        layout.map_or(range, |layout| self.whole(range, layout))
    }

    /// Диапазон, расширенный до целых объединённых ячеек.
    pub(crate) fn whole(&self, range: Range, layout: &SheetLayout) -> Range {
        let mut current = range;
        loop {
            let mut next = current;
            for merged in &layout.merged {
                if touches(&next, merged) {
                    next = Range::new(
                        Cell::new(
                            next.start.row.min(merged.start.row),
                            next.start.column.min(merged.start.column),
                        ),
                        Cell::new(
                            next.end.row.max(merged.end.row),
                            next.end.column.max(merged.end.column),
                        ),
                    );
                }
            }
            if next == current {
                return current;
            }
            current = next;
        }
    }
}

/// Продолжает выделение на диапазон и выделяет результат.
fn extend(session: &mut SheetsSession, range: Range, kind: SeriesKind) -> Result<(), EditError> {
    let old = *session.selection();
    let mut source = old.range();
    if let Some(layout) = session.model().layout(old.sheet)
        && let Some(merged) = layout.merged_at(old.active).filter(|_| source.is_single())
    {
        source = merged;
    }
    let transaction = session.model().extend(old.sheet, source, range, kind);
    commit(session, transaction)?;
    let far = |at: u32, from: u32, to: u32| if at == from { to } else { from };
    let active = match range.contains(old.active) && old.range().is_single() {
        true => old.active,
        false => range.start,
    };
    // Ввод попадёт в прежнюю ячейку, поэтому противоположный угол — дальний.
    let anchor = Cell::new(
        far(active.row, range.start.row, range.end.row),
        far(active.column, range.start.column, range.end.column),
    );
    select(session, active, anchor);
    Ok(())
}

fn touches(a: &Range, b: &Range) -> bool {
    a.start.row <= b.end.row
        && b.start.row <= a.end.row
        && a.start.column <= b.end.column
        && b.start.column <= a.end.column
}

/// Ячейка, которой принадлежит значение объединённой области.
fn anchor(layout: Option<&SheetLayout>, cell: Cell) -> Cell {
    let merged = layout.and_then(|layout| layout.merged_at(cell));
    merged.map_or(cell, |range| range.start)
}

fn select(session: &mut SheetsSession, active: Cell, anchor: Cell) {
    let key = CellKey::new(session.selection().sheet, active);
    session.select(Selection {
        anchor,
        ..Selection::cell(key)
    });
}
