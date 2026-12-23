//! Лист, разложенный по страницам для экспорта и печати.
//!
//! Бумагу, поля, масштаб, область и повтор заголовков задают параметры печати
//! листа. Без них страницы идут как в Excel: вниз, затем вправо, без сетки.

mod furniture;
mod split;

use egui::{Pos2, Rect, Ui, Vec2, pos2, vec2};
use ro_calc::{Cell, CellKey, SheetId};
use ro_sheets::{LinkTarget, PrintScale, PrintSetup, Selection, SheetsSession, Workbook};
use ro_view_kit::Kit;

use crate::view::SheetsView;
pub use furniture::SheetNames;
use split::{Lane, Stretch, stretches};

/// Место под буквы столбцов и номера строк в масштабе 100 %.
const HEADINGS: Vec2 = vec2(28.0, 15.0);

/// Один лист книги.
#[derive(Default)]
pub struct SheetPages {
    view: SheetsView,
    setup: PrintSetup,
    scale: f32,
    /// Столбцы и строки каждой страницы.
    pages: Vec<(Stretch, Stretch)>,
    /// Повторяемые столбцы и строки.
    titles: (Option<Stretch>, Option<Stretch>),
    /// Для чего посчитано деление: лист, параметры и состояние шрифтов.
    known: Option<(SheetId, PrintSetup, u64)>,
}

/// Часть страницы: отрезок листа и место, куда он ложится.
struct Piece {
    across: Stretch,
    down: Stretch,
    rect: Rect,
}

impl SheetPages {
    /// Размер страницы листа в пунктах.
    pub fn size(book: &Workbook, sheet: SheetId) -> (f32, f32) {
        let layout = book.layout(sheet);
        let (width, height) = layout.map_or_else(
            || PrintSetup::default().size(),
            |layout| layout.print.size(),
        );
        (width as f32, height as f32)
    }

    /// Делит лист на страницы. Повторяется, пока не загружены шрифты.
    pub fn arrange(&mut self, ui: &Ui, kit: &mut Kit, session: &mut SheetsSession, sheet: SheetId) {
        kit.fonts.update(ui.ctx());
        if session.selection().sheet != sheet {
            session.select(Selection::cell(CellKey::new(sheet, Cell::default())));
        }
        let layout = session.model().layout(sheet);
        let setup = layout.map(|layout| layout.print.clone());
        self.setup = setup.unwrap_or_default();
        let known = Some((sheet, self.setup.clone(), kit.fonts.generation()));
        if self.known == known {
            return self.measure(ui, kit, session, self.scale);
        }
        self.known = known;
        let (wide, tall) = match self.setup.scale {
            PrintScale::Percent(percent) => {
                self.measure(ui, kit, session, percent as f32 / 100.0);
                self.pages = self.plan(session.model(), sheet, 1.0).2;
                return;
            }
            PrintScale::Fit { wide, tall } => (wide, tall),
        };
        // Масштаб подбирается по размерам листа в 100 %, а округление ширин в
        // меньшем масштабе проверяется отдельно.
        let fits = |(across, down): (usize, usize)| {
            let within = |count: usize, limit: u32| limit == 0 || count <= limit as usize;
            within(across, wide) && within(down, tall)
        };
        self.measure(ui, kit, session, 1.0);
        let mut percent = 100;
        while percent > 10 {
            let (across, down, _) = self.plan(session.model(), sheet, percent as f32 / 100.0);
            if fits((across, down)) {
                break;
            }
            percent -= 1;
        }
        loop {
            self.measure(ui, kit, session, percent as f32 / 100.0);
            let (across, down, pages) = self.plan(session.model(), sheet, 1.0);
            self.pages = pages;
            if percent <= 10 || fits((across, down)) {
                break;
            }
            percent -= 1;
        }
    }

    fn measure(&mut self, ui: &Ui, kit: &mut Kit, session: &SheetsSession, scale: f32) {
        self.scale = scale;
        self.view.update(ui, kit, session, self.area(), scale);
        (self.view.columns.frozen, self.view.rows.frozen) = (0, 0);
    }

    /// Место между полями.
    fn area(&self) -> Rect {
        let (width, height) = self.setup.size();
        let [left, right, top, bottom, ..] = self.setup.margins.map(|inches| inches * 72.0);
        let size = vec2(
            (width - left - right) as f32,
            (height - top - bottom) as f32,
        );
        Rect::from_min_size(pos2(left as f32, top as f32), size.max(vec2(1.0, 1.0)))
    }

    fn headings(&self) -> Vec2 {
        match self.setup.has_headings {
            true => HEADINGS * self.scale,
            false => Vec2::ZERO,
        }
    }

    /// Страницы и сколько их в ширину и в высоту у самой большой области.
    /// `shrink` — во сколько раз ещё уменьшились бы измеренные размеры.
    fn plan(
        &mut self,
        book: &Workbook,
        sheet: SheetId,
        shrink: f32,
    ) -> (usize, usize, Vec<(Stretch, Stretch)>) {
        let (columns, rows) = (&self.view.columns.axis, &self.view.rows.axis);
        let span = |axis: &ro_grid::Axis, lines: (u32, u32)| {
            (
                axis.start(lines.0),
                axis.start(lines.1) + axis.size(lines.1),
            )
        };
        self.titles = (
            self.setup.title_columns.map(|own| span(columns, own)),
            self.setup.title_rows.map(|own| span(rows, own)),
        );
        let areas: Vec<(Stretch, Stretch)> = match self.setup.areas.is_empty() {
            true => {
                let end = self.used(book, sheet);
                let whole = end.map(|end| ((0.0, f64::from(end.x)), (0.0, f64::from(end.y))));
                whole.into_iter().collect()
            }
            false => {
                let areas = self.setup.areas.iter();
                let areas = areas.map(|area| {
                    let across = span(columns, (area.start.column, area.end.column));
                    (across, span(rows, (area.start.row, area.end.row)))
                });
                // Целые столбцы печатаются до последней занятой строки.
                let end = self.used(book, sheet).unwrap_or_default();
                let cut = |(from, to): Stretch, end: f32, whole: f64| match to >= whole {
                    true => (from, to.min(f64::from(end)).max(from)),
                    false => (from, to),
                };
                let (width, height) = (columns.total(), rows.total());
                areas
                    .map(|(across, down)| (cut(across, end.x, width), cut(down, end.y, height)))
                    .collect()
            }
        };
        let room = (self.area().size() - self.headings()) / shrink;
        // При подгонке Excel ставленные вручную разрывы не соблюдает.
        let is_free = matches!(self.setup.scale, PrintScale::Percent(_));
        let breaks = |axis: &ro_grid::Axis, lines: &std::collections::BTreeSet<u32>| {
            let lines = lines.iter().filter(|_| is_free);
            lines.map(|line| axis.start(*line)).collect::<Vec<f64>>()
        };
        let across = Lane {
            axis: columns,
            room: f64::from(room.x),
            title: self.titles.0,
            breaks: breaks(columns, &self.setup.column_breaks),
        };
        let down = Lane {
            axis: rows,
            room: f64::from(room.y),
            title: self.titles.1,
            breaks: breaks(rows, &self.setup.row_breaks),
        };
        let (mut wide, mut tall, mut pages) = (0, 0, Vec::new());
        for (columns, rows) in areas {
            let (columns, rows) = (stretches(&across, columns), stretches(&down, rows));
            (wide, tall) = (wide.max(columns.len()), tall.max(rows.len()));
            if self.setup.goes_across {
                let own = rows.iter();
                pages.extend(own.flat_map(|row| columns.iter().map(move |column| (*column, *row))));
            } else {
                let own = columns.iter();
                pages.extend(own.flat_map(|column| rows.iter().map(move |row| (*column, *row))));
            }
        }
        (wide, tall, pages)
    }

    /// Правый нижний угол занятой части. `None` — лист пуст.
    fn used(&self, book: &Workbook, sheet: SheetId) -> Option<Vec2> {
        let layout = book.layout(sheet)?;
        let data = book.book.sheet(sheet);
        let mut end = data
            .filter(|data| data.cell_count() > 0)
            .map(|data| data.extent());
        let mut include = |cell: Cell| {
            let known = end.unwrap_or(cell);
            end = Some(Cell::new(
                known.row.max(cell.row),
                known.column.max(cell.column),
            ));
        };
        for (cell, style) in &layout.styles {
            let format = book.formats.get(style.0 as usize);
            // Число знаков или шрифт пустой ячейки на бумаге не видны.
            if format.is_some_and(|format| format.fill.is_some() || format.borders != [None; 4]) {
                include(*cell);
            }
        }
        for range in &layout.merged {
            include(range.end);
        }
        let cell = |cell: Cell| {
            let (columns, rows) = (&self.view.columns.axis, &self.view.rows.axis);
            let x = columns.start(cell.column) + columns.size(cell.column);
            let y = rows.start(cell.row) + rows.size(cell.row);
            vec2(x as f32, y as f32)
        };
        let scroll = vec2(
            self.view.columns.scroll as f32,
            self.view.rows.scroll as f32,
        );
        let charts = layout.charts.iter().map(|chart| &chart.anchor);
        let pictures = layout.pictures.iter().map(|picture| &picture.anchor);
        let figures = layout.figures.iter().map(|figure| &figure.anchor);
        let corners = charts.chain(pictures).chain(figures).map(|anchor| {
            let rect = self.view.anchor_rect(anchor, self.scale);
            rect.max.to_vec2() + scroll
        });
        let end = corners
            .chain(end.map(cell))
            .reduce(|one, other| one.max(other))?;
        (end.x > 0.0 && end.y > 0.0).then_some(end)
    }

    pub fn count(&self) -> usize {
        self.pages.len()
    }

    /// Рисует страницу с левого верхнего угла окна.
    pub fn draw<'a>(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        (session, sheet): (&mut SheetsSession, SheetId),
        page: usize,
        names: &SheetNames,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) {
        self.arrange(ui, kit, session, sheet);
        let book = session.model();
        for piece in self.pieces(page) {
            self.turn_to(&piece);
            self.view.highlight(book);
            let (place, size) = ((book, sheet), piece.rect.size());
            self.view
                .load_pictures(ui.ctx(), place, size, self.scale, resource);
            let has_grid = self.setup.has_grid;
            self.view
                .paint_print(ui, kit, place, (piece.rect, self.scale, has_grid));
            if self.setup.has_headings {
                self.paint_headings(ui, &piece);
            }
        }
        self.paint_bands(ui, kit, (book, sheet), names);
    }

    /// Повторяемые заголовки и сама страница, все на своих местах.
    fn pieces(&self, page: usize) -> Vec<Piece> {
        let Some((across, down)) = self.pages.get(page).copied() else {
            return Vec::new();
        };
        let whole = self.area();
        let title = |own: Option<Stretch>, page: Stretch| own.filter(|own| own.1 <= page.0 + 0.01);
        let titles = (title(self.titles.0, across), title(self.titles.1, down));
        let length = |own: Option<Stretch>| own.map_or(0.0, |(from, to)| (to - from) as f32);
        let used = self.headings()
            + vec2(
                length(titles.0) + length(Some(across)),
                length(titles.1) + length(Some(down)),
            );
        let free = (whole.size() - used).max(Vec2::ZERO) / 2.0;
        let shift = |is_on: bool, free: f32| if is_on { free } else { 0.0 };
        let [x, y] = self.setup.is_centered;
        let corner = whole.min + vec2(shift(x, free.x), shift(y, free.y)) + self.headings();
        let mut lanes = (Vec::new(), Vec::new());
        lanes.0.extend(titles.0.map(|own| (own, corner.x)));
        lanes.1.extend(titles.1.map(|own| (own, corner.y)));
        lanes.0.push((across, corner.x + length(titles.0)));
        lanes.1.push((down, corner.y + length(titles.1)));
        // Текст последнего столбца может выступать до поля, если автор не
        // назвал область печати.
        let last = self.pages.iter().map(|page| page.0.1).fold(0.0, f64::max);
        let may_overflow = self.setup.areas.is_empty() && !x && across.1 >= last;
        let mut output = Vec::new();
        for (down, top) in &lanes.1 {
            for (across, left) in &lanes.0 {
                let mut width = (across.1 - across.0) as f32;
                if may_overflow && across.1 >= last {
                    width = width.max(whole.right() - left);
                }
                let size = vec2(width, (down.1 - down.0) as f32);
                output.push(Piece {
                    across: *across,
                    down: *down,
                    rect: Rect::from_min_size(pos2(*left, *top), size),
                });
            }
        }
        output
    }

    /// Ставит вид на часть листа.
    fn turn_to(&mut self, piece: &Piece) {
        let size = piece.rect.size();
        (self.view.columns.scroll, self.view.columns.view) = (piece.across.0, f64::from(size.x));
        (self.view.rows.scroll, self.view.rows.view) = (piece.down.0, f64::from(size.y));
    }

    /// Адреса ячеек страницы.
    pub fn links(&mut self, book: &Workbook, sheet: SheetId, page: usize) -> Vec<(Rect, String)> {
        let Some(layout) = book.layout(sheet) else {
            return Vec::new();
        };
        let mut output = Vec::new();
        for piece in self.pieces(page) {
            self.turn_to(&piece);
            let view = Rect::from_min_size(Pos2::ZERO, piece.rect.size());
            for link in &layout.links {
                let LinkTarget::Address(target) = &link.target else {
                    continue;
                };
                let rect = self.view.range_rect(link.range.start, link.range.end);
                let rect = rect.intersect(view);
                if rect.is_positive() {
                    output.push((rect.translate(piece.rect.min.to_vec2()), target.clone()));
                }
            }
        }
        output
    }
}
