//! Оформление ячеек: шрифт, заливка, границы, выравнивание, размеры.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_calc::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range};
use ro_commands::Edit;
use ro_i18n::{Language, Phrase};
use ro_sheets::{
    BorderLine, BorderSides, CellBorder, CellFormat, HorizontalAlign, NumberFormat, SheetLine,
    VerticalAlign, Workbook,
};

use super::Excel;
use super::cells::chosen;
use super::thing::{Edge, Thing, Zone};
use crate::color;
use crate::given::{arranged, given as present, nothing};

/// Точек на экране в пункте и ширина знака обычного шрифта в точках.
const PIXELS: f64 = 96.0 / 72.0;
const LETTER: f64 = 7.0;
/// Поля ячейки в точках.
const PADDING: f64 = 5.0;

const NONE: i32 = -4142;
const AUTOMATIC: i32 = -4105;

const HORIZONTAL: Phrase = Phrase::new(
    "такое выравнивание ячейки пока не поддерживается",
    "this cell alignment is not supported yet",
);

/// Ширина столбца: знаки обычного шрифта и пункты.
pub(crate) fn letters(points: f64) -> f64 {
    let pixels = points * PIXELS;
    let own = match pixels < LETTER + PADDING {
        true => pixels / (LETTER + PADDING),
        false => (pixels - PADDING) / LETTER,
    };
    (own * 100.0).round() / 100.0
}

pub(super) fn points(letters: f64) -> f64 {
    let pixels = match letters < 1.0 {
        true => letters * (LETTER + PADDING),
        false => letters * LETTER + PADDING,
    };
    pixels.round() / PIXELS
}

fn color_value(color: Option<[u8; 3]>, blank: Value) -> Value {
    color.map_or(blank, color::to_value)
}

/// `LineStyle` и `Weight` линии.
pub(crate) fn line_style(line: BorderLine) -> (i32, i32) {
    const THIN: i32 = 2;
    const MEDIUM: i32 = -4138;
    match line {
        BorderLine::Hair => (1, 1),
        BorderLine::Thin => (1, THIN),
        BorderLine::Medium => (1, MEDIUM),
        BorderLine::Thick => (1, 4),
        BorderLine::Dotted => (-4118, THIN),
        BorderLine::Dashed => (-4115, THIN),
        BorderLine::MediumDashed => (-4115, MEDIUM),
        BorderLine::DashDot => (4, THIN),
        BorderLine::MediumDashDot => (4, MEDIUM),
        BorderLine::DashDotDot => (5, THIN),
        BorderLine::MediumDashDotDot => (5, MEDIUM),
        BorderLine::SlantDashDot => (13, MEDIUM),
        BorderLine::Double => (-4119, 4),
    }
}

fn border_line(style: i64, weight: i64) -> Result<Option<BorderLine>, Fault> {
    let is_medium = matches!(weight, -4138 | 4);
    Ok(Some(match style {
        -4142 => return Ok(None),
        1 => match weight {
            1 => BorderLine::Hair,
            2 => BorderLine::Thin,
            -4138 => BorderLine::Medium,
            4 => BorderLine::Thick,
            _ => return Err(Fault::ARGUMENT),
        },
        -4118 => BorderLine::Dotted,
        -4115 if is_medium => BorderLine::MediumDashed,
        -4115 => BorderLine::Dashed,
        4 if is_medium => BorderLine::MediumDashDot,
        4 => BorderLine::DashDot,
        5 if is_medium => BorderLine::MediumDashDotDot,
        5 => BorderLine::DashDotDot,
        13 => BorderLine::SlantDashDot,
        -4119 => BorderLine::Double,
        _ => return Err(Fault::ARGUMENT),
    }))
}

impl Edge {
    fn of(number: i64) -> Option<Self> {
        Some(match number {
            7 | 1 => Self::Left,
            10 | 2 => Self::Right,
            8 | 3 => Self::Top,
            9 | 4 => Self::Bottom,
            11 => Self::Vertical,
            12 => Self::Horizontal,
            _ => return None,
        })
    }

    /// Номер стороны в границах ячейки.
    fn side(self) -> usize {
        match self {
            Self::Left | Self::All | Self::None => 0,
            Self::Right | Self::Vertical => 1,
            Self::Top => 2,
            Self::Bottom | Self::Horizontal => 3,
        }
    }
}

impl Excel {
    /// Общее свойство ячеек диапазона. Разные значения дают Null.
    fn common<T: PartialEq>(&self, zone: &Zone, read: impl Fn(&CellFormat) -> T) -> Option<T> {
        let own = self.inside(zone);
        let mut cells = own.ranges.iter().flat_map(|own| own.cells());
        let format = |cell: Cell| self.book().format(CellKey::new(zone.sheet, cell));
        let first = read(format(cells.next().unwrap_or(zone.first().start)));
        cells
            .all(|cell| read(format(cell)) == first)
            .then_some(first)
    }

    fn shared(&self, zone: &Zone, read: impl Fn(&CellFormat) -> Value) -> Value {
        // Значения языка не сравниваются, поэтому сравнивается их вид.
        let shown = self.common(zone, |own| format!("{:?}", read(own)));
        match shown {
            Some(_) => read(self.book().format(zone.key())),
            None => Value::Null,
        }
    }

    /// Целые столбцы и строки меняются до последней занятой ячейки.
    fn restyle(&mut self, zone: &Zone, change: impl Fn(&mut CellFormat)) -> Result<(), Fault> {
        let own = self.inside(zone);
        for range in &own.ranges {
            let edit = self.book().restyle(&chosen(zone, *range), &change);
            self.commit(edit)?;
        }
        Ok(())
    }

    pub(super) fn clear_formats(&mut self, zone: &Zone) -> Result<(), Fault> {
        for range in &zone.ranges {
            if self.book().has_merged(zone.sheet, *range) {
                let edit = self.book().unmerge(&chosen(zone, *range));
                self.commit(edit)?;
            }
        }
        let blank = self.book().formats[0].clone();
        self.restyle(zone, |format| {
            let origin = format.origin;
            *format = blank.clone();
            format.origin = origin;
        })
    }

    pub(super) fn of_font(
        &mut self,
        zone: &Zone,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        Ok(match member {
            "bold" => self.shared(zone, |own| Value::Boolean(own.bold)),
            "italic" => self.shared(zone, |own| Value::Boolean(own.italic)),
            "strikethrough" => self.shared(zone, |own| Value::Boolean(own.strike)),
            "underline" => self.shared(zone, |own| {
                Value::Long(if own.underline { 2 } else { NONE })
            }),
            "size" => self.shared(zone, |own| Value::Double(own.size)),
            "" | "name" => self.shared(zone, |own| Value::from(own.font.as_str())),
            "fontstyle" => self.shared(zone, |own| {
                Value::from(match (own.bold, own.italic) {
                    (false, false) => "Regular",
                    (true, false) => "Bold",
                    (false, true) => "Italic",
                    (true, true) => "Bold Italic",
                })
            }),
            "color" => self.shared(zone, |own| color_value(own.color, Value::Long(0))),
            "colorindex" => self.shared(zone, |own| {
                Value::Long(own.color.map_or(AUTOMATIC, color::index))
            }),
            "parent" => Thing::Range(zone.clone()).value(),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_font(
        &mut self,
        zone: &Zone,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "bold" => {
                let own = self.truth(value)?;
                self.restyle(zone, |format| format.bold = own)
            }
            "italic" => {
                let own = self.truth(value)?;
                self.restyle(zone, |format| format.italic = own)
            }
            "strikethrough" => {
                let own = self.truth(value)?;
                self.restyle(zone, |format| format.strike = own)
            }
            "underline" => {
                let own = match self.plain(value)? {
                    Value::Boolean(own) => own,
                    own => own.whole()? != i64::from(NONE),
                };
                self.restyle(zone, |format| format.underline = own)
            }
            "size" => {
                let own = self.number(value)?;
                if !(1.0..=409.0).contains(&own) {
                    return Err(Fault::ARGUMENT.about(member));
                }
                self.restyle(zone, |format| format.size = own)
            }
            "" | "name" => {
                let own = self.text(value)?;
                let at = self.whole_address(zone);
                let edit = ro_commands::Formatting {
                    at,
                    font: Some(own),
                    ..Default::default()
                };
                self.edit(&Edit::Format(edit))
            }
            "fontstyle" => {
                let own = self.text(value)?.to_lowercase();
                let bold = own.contains("bold") || own.contains("полужирный");
                let italic = own.contains("italic") || own.contains("курсив");
                self.restyle(zone, |format| (format.bold, format.italic) = (bold, italic))
            }
            "color" => {
                let own = color::from_value(&self.plain(value)?)?;
                self.restyle(zone, |format| format.color = Some(own))
            }
            "colorindex" | "themecolor" => {
                let own = color::indexed(&self.plain(value)?)?;
                self.restyle(zone, |format| format.color = own)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Первая область без пустых целых строк и столбцов: столько же меняют
    /// остальные свойства.
    fn whole_address(&self, zone: &Zone) -> String {
        self.address(zone.sheet, self.inside(zone).first())
    }

    pub(super) fn of_interior(
        &mut self,
        zone: &Zone,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        Ok(match member {
            "color" => self.shared(zone, |own| color_value(own.fill, Value::Long(0x00FF_FFFF))),
            "colorindex" => {
                self.shared(zone, |own| Value::Long(own.fill.map_or(NONE, color::index)))
            }
            "pattern" => self.shared(zone, |own| {
                Value::Long(if own.fill.is_some() { 1 } else { NONE })
            }),
            "parent" => Thing::Range(zone.clone()).value(),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_interior(
        &mut self,
        zone: &Zone,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let value = self.plain(value)?;
        let fill = match member {
            // Число «нет» принимают и `Color`, и `ColorIndex`, и `Pattern`.
            "color" if value.whole()? == i64::from(NONE) => None,
            "color" => Some(color::from_value(&value)?),
            "colorindex" => color::indexed(&value)?,
            "pattern" => match value.whole()? {
                -4142 => None,
                // Сплошная заливка без цвета ещё ничего не меняет.
                1 | -4105 => return Ok(()),
                _ => return Err(self.unsupported(PATTERN)),
            },
            "patterncolorindex" | "patterncolor" | "tintandshade" | "patterntintandshade" => {
                return Ok(());
            }
            _ => return Err(Fault::MEMBER.about(member)),
        };
        self.restyle(zone, |format| format.fill = fill)
    }

    pub(super) fn of_borders(
        &mut self,
        zone: &Zone,
        edge: Edge,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        if edge == Edge::All {
            match member {
                "" | "item" => {
                    let [index] = arranged(given, ["index"])?;
                    let number = index.whole()?;
                    // Диагоналей модель не хранит, но макросы их снимают.
                    let edge = match number {
                        5 | 6 => return Ok(Thing::Borders(zone.clone(), Edge::None).value()),
                        number => Edge::of(number).ok_or(Fault::ARGUMENT)?,
                    };
                    return Ok(Thing::Borders(zone.clone(), edge).value());
                }
                "count" => return Ok(Value::Long(6)),
                _ => {}
            }
        }
        nothing(given)?;
        let own = match edge {
            Edge::None => None,
            _ => self.border_at(zone, edge),
        };
        Ok(match member {
            "linestyle" => Value::Long(own.map_or(NONE, |own| line_style(own.line).0)),
            "weight" => Value::Long(own.map_or(2, |own| line_style(own.line).1)),
            "color" => color_value(own.and_then(|own| own.color), Value::Long(0)),
            "colorindex" => Value::Long(match own {
                None => NONE,
                Some(own) => own.color.map_or(AUTOMATIC, color::index),
            }),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    /// Линия у первой ячейки, которой касается сторона.
    fn border_at(&self, zone: &Zone, edge: Edge) -> Option<CellBorder> {
        let own = zone.first();
        let cell = match edge {
            Edge::Right => Cell::new(own.start.row, own.end.column),
            Edge::Bottom => Cell::new(own.end.row, own.start.column),
            _ => own.start,
        };
        let borders = |cell| self.book().format(CellKey::new(zone.sheet, cell)).borders;
        let side = edge.side();
        borders(cell)[side].or_else(|| {
            // Общую линию может хранить соседняя ячейка.
            let (down, right) = [(0, -1), (0, 1), (-1, 0), (1, 0)][side];
            let next = super::thing::moved(cell, down, right)?;
            borders(next)[[1, 0, 3, 2][side]]
        })
    }

    fn draw(&mut self, zone: &Zone, edge: Edge, border: Option<CellBorder>) -> Result<(), Fault> {
        let zone = self.inside(zone);
        for range in &zone.ranges {
            let whole = |sides| (*range, sides);
            let parts: Vec<(Range, BorderSides)> = match edge {
                Edge::None => Vec::new(),
                Edge::All => vec![whole(BorderSides::All)],
                Edge::Left => vec![whole(BorderSides::Left)],
                Edge::Right => vec![whole(BorderSides::Right)],
                Edge::Top => vec![whole(BorderSides::Top)],
                Edge::Bottom => vec![whole(BorderSides::Bottom)],
                // Внутренние линии — правые стороны столбцов без последнего.
                Edge::Vertical => (range.start.column..range.end.column)
                    .map(|column| {
                        let start = Cell::new(range.start.row, column);
                        let end = Cell::new(range.end.row, column);
                        (Range::new(start, end), BorderSides::Right)
                    })
                    .collect(),
                Edge::Horizontal => (range.start.row..range.end.row)
                    .map(|row| {
                        let start = Cell::new(row, range.start.column);
                        let end = Cell::new(row, range.end.column);
                        (Range::new(start, end), BorderSides::Bottom)
                    })
                    .collect(),
            };
            for (range, sides) in parts {
                let edit = self
                    .book()
                    .set_borders(&chosen(&zone, range), sides, border);
                self.commit(edit)?;
            }
        }
        Ok(())
    }

    pub(super) fn set_border(
        &mut self,
        zone: &Zone,
        edge: Edge,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let value = self.plain(value)?;
        let own = self.border_at(zone, edge);
        let (style, weight) = own.map_or((1, 2), |own| line_style(own.line));
        let color = own.and_then(|own| own.color);
        let drawn = |style: i64, weight: i64, color| -> Result<Option<CellBorder>, Fault> {
            Ok(border_line(style, weight)?.map(|line| CellBorder { line, color }))
        };
        let border = match member {
            "" | "linestyle" => {
                let style = value.whole()?;
                let weight = if style == 1 { i64::from(weight) } else { 2 };
                drawn(style, weight, color)?
            }
            "weight" => drawn(i64::from(style), value.whole()?, color)?,
            "color" => {
                let color = Some(color::from_value(&value)?);
                drawn(i64::from(style), i64::from(weight), color)?
            }
            "colorindex" => match value.whole()? {
                -4142 => None,
                _ => {
                    let color = color::indexed(&value)?;
                    drawn(i64::from(style), i64::from(weight), color)?
                }
            },
            "tintandshade" | "themecolor" => return Ok(()),
            _ => return Err(Fault::MEMBER.about(member)),
        };
        self.draw(zone, edge, border)
    }

    pub(super) fn border_around(&mut self, zone: &Zone, given: &[Given]) -> Result<Value, Fault> {
        const NAMES: [&str; 5] = ["linestyle", "weight", "colorindex", "color", "themecolor"];
        let [style, weight, index, own, _] = arranged(given, NAMES)?;
        let style = crate::given::whole(&style)?.unwrap_or(1);
        let weight = crate::given::whole(&weight)?.unwrap_or(2);
        let mut color = present(&index).map_or(Ok(None), color::indexed)?;
        if let Some(own) = present(&own) {
            color = Some(color::from_value(own)?);
        }
        let border = border_line(style, weight)?.map(|line| CellBorder { line, color });
        for range in &self.inside(zone).ranges {
            let edit = self
                .book()
                .set_borders(&chosen(zone, *range), BorderSides::Outline, border);
            self.commit(edit)?;
        }
        Ok(Value::Boolean(true))
    }

    /// Свойства диапазона, которые относятся к виду.
    pub(super) fn look(&self, zone: &Zone, member: &str) -> Result<Value, Fault> {
        let own = zone.first();
        let layout = self.book().layout(zone.sheet).ok_or(Fault::OBJECT)?;
        // Размеры и отступы считаются по видимым строкам и столбцам.
        let width = |column: u32| match layout.hidden_columns.contains(&column) {
            true => 0.0,
            false => layout.width(column),
        };
        let height = |row: u32| match self.is_row_hidden(zone, row) {
            true => 0.0,
            false => *layout.heights.get(&row).unwrap_or(&layout.default_height),
        };
        Ok(match member {
            "numberformat" => self.shared(zone, |own| Value::from(own.number.code())),
            "numberformatlocal" => self.shared(zone, |own| {
                Value::from(match (own.number.is_general(), self.language) {
                    (true, Language::Russian) => "Основной",
                    _ => own.number.code(),
                })
            }),
            "horizontalalignment" => self.shared(zone, |own| {
                Value::Long(match own.horizontal {
                    HorizontalAlign::General => 1,
                    HorizontalAlign::Left => -4131,
                    HorizontalAlign::Center => -4108,
                    HorizontalAlign::Right => -4152,
                })
            }),
            "verticalalignment" => self.shared(zone, |own| {
                Value::Long(match own.vertical {
                    VerticalAlign::Top => -4160,
                    VerticalAlign::Center => -4108,
                    VerticalAlign::Bottom => -4107,
                })
            }),
            "wraptext" => self.shared(zone, |own| Value::Boolean(own.wrap)),
            "locked" => self.shared(zone, |own| Value::Boolean(own.is_locked)),
            "formulahidden" => self.shared(zone, |own| Value::Boolean(own.hides_formula)),
            "columnwidth" => {
                let first = layout.width(own.start.column);
                let mut all = own.start.column..=own.end.column;
                match all.all(|column| layout.width(column) == first) {
                    true => Value::Double(letters(first)),
                    false => Value::Null,
                }
            }
            "rowheight" => {
                let first = height(own.start.row);
                let last = own.end.row.min(own.start.row.saturating_add(100_000));
                match (own.start.row..=last).all(|row| height(row) == first) {
                    true => Value::Double(first),
                    false => Value::Null,
                }
            }
            "width" => {
                let columns = own.start.column..=own.end.column;
                Value::Double(columns.map(width).sum())
            }
            "height" => {
                let rows = own.start.row..=own.end.row;
                Value::Double(rows.map(height).sum())
            }
            "left" => Value::Double((0..own.start.column).map(width).sum()),
            "top" => Value::Double((0..own.start.row).map(height).sum()),
            "hidden" => {
                let is_hidden = match own.rows() == MAX_ROWS {
                    true => layout.hidden_columns.contains(&own.start.column),
                    false => self.is_row_hidden(zone, own.start.row),
                };
                Value::Boolean(is_hidden)
            }
            "style" => Value::from("Normal"),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn is_row_hidden(&self, zone: &Zone, row: u32) -> bool {
        let data = self.book().book.sheet(zone.sheet);
        data.is_some_and(|own| own.hidden_rows.contains(&row) || own.filtered_rows.contains(&row))
    }

    pub(super) fn set_look(
        &mut self,
        zone: &Zone,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "numberformat" | "numberformatlocal" => {
                let code = self.text(value)?;
                let code = match code.to_lowercase().as_str() {
                    "основной" | "general" => "General".to_owned(),
                    _ => code,
                };
                let number = NumberFormat::new(&code);
                self.restyle(zone, |format| format.number = number.clone())
            }
            "horizontalalignment" => {
                let own = match self.whole(value)? {
                    1 => HorizontalAlign::General,
                    -4131 | 2 => HorizontalAlign::Left,
                    -4108 | 3 => HorizontalAlign::Center,
                    -4152 | 4 => HorizontalAlign::Right,
                    _ => return Err(self.unsupported(HORIZONTAL)),
                };
                self.restyle(zone, |format| format.horizontal = own)
            }
            "verticalalignment" => {
                let own = match self.whole(value)? {
                    -4160 => VerticalAlign::Top,
                    -4108 => VerticalAlign::Center,
                    -4107 => VerticalAlign::Bottom,
                    _ => return Err(self.unsupported(HORIZONTAL)),
                };
                self.restyle(zone, |format| format.vertical = own)
            }
            "wraptext" => {
                let own = self.truth(value)?;
                self.restyle(zone, |format| format.wrap = own)
            }
            "locked" => {
                let own = self.truth(value)?;
                self.restyle(zone, |format| format.is_locked = own)
            }
            "formulahidden" => {
                let own = self.truth(value)?;
                self.restyle(zone, |format| format.hides_formula = own)
            }
            "columnwidth" => {
                let own = self.number(value)?;
                if !(0.0..=255.0).contains(&own) {
                    return Err(Fault::ARGUMENT.about(member));
                }
                if own == 0.0 {
                    return self.hide(zone, SheetLine::Columns, true);
                }
                self.resize_lines(zone, SheetLine::Columns, points(own))
            }
            "rowheight" => {
                let own = self.number(value)?;
                if !(0.0..=409.5).contains(&own) {
                    return Err(Fault::ARGUMENT.about(member));
                }
                if own == 0.0 {
                    return self.hide(zone, SheetLine::Rows, true);
                }
                self.resize_lines(zone, SheetLine::Rows, own)
            }
            "hidden" => {
                let is_hidden = self.truth(value)?;
                let own = zone.first();
                let line = match (own.rows() == MAX_ROWS, own.columns() == MAX_COLUMNS) {
                    (true, _) => SheetLine::Columns,
                    (_, true) => SheetLine::Rows,
                    _ => return Err(self.unsupported(LINES)),
                };
                self.hide(zone, line, is_hidden)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Ширина столбцов или высота строк в пунктах.
    pub(super) fn resize_lines(
        &mut self,
        zone: &Zone,
        line: SheetLine,
        size: f64,
    ) -> Result<(), Fault> {
        for range in &zone.ranges {
            let (start, end) = (range.start, range.end);
            let lines = match line {
                SheetLine::Rows => {
                    Range::new(Cell::new(start.row, 0), Cell::new(end.row, MAX_COLUMNS - 1))
                }
                SheetLine::Columns => Range::new(
                    Cell::new(0, start.column),
                    Cell::new(MAX_ROWS - 1, end.column),
                ),
            };
            let is_row = line == SheetLine::Rows;
            self.edit(&Edit::SetSize {
                at: self.address(zone.sheet, lines),
                width: (!is_row).then_some(size),
                height: is_row.then_some(size),
            })?;
        }
        Ok(())
    }

    fn hide(&mut self, zone: &Zone, line: SheetLine, is_hidden: bool) -> Result<(), Fault> {
        for range in &zone.ranges {
            let (first, last) = match line {
                SheetLine::Rows => (range.start.row, range.end.row),
                SheetLine::Columns => (range.start.column, range.end.column),
            };
            let known = self.book().hidden_lines(zone.sheet, line);
            // Показ того, что и так видно, у редактора — отказ, а в Excel нет.
            let is_done = match is_hidden {
                true => (first..=last).all(|own| known.contains(&own)),
                false => known.range(first..=last).next().is_none(),
            };
            if is_done {
                continue;
            }
            let act = if is_hidden {
                Workbook::hide_lines
            } else {
                Workbook::show_lines
            };
            let edit = act(self.book(), zone.sheet, line, first, last);
            self.commit(edit)?;
        }
        Ok(())
    }
}

const PATTERN: Phrase = Phrase::new(
    "узорная заливка ячеек пока не поддерживается",
    "pattern fills are not supported yet",
);
const LINES: Phrase = Phrase::new(
    "скрыть можно только целые строки или столбцы",
    "only whole rows or columns can be hidden",
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_are_counted_in_letters() {
        assert_eq!(letters(48.0), 8.43);
        assert_eq!(points(8.43), 48.0);
        assert_eq!(letters(points(20.0)), 20.0);
    }

    #[test]
    fn border_styles_survive_the_round_trip() {
        for line in [BorderLine::Thin, BorderLine::Thick, BorderLine::Double] {
            let (style, weight) = line_style(line);
            let own = border_line(style.into(), weight.into());
            assert_eq!(own.unwrap(), Some(line));
        }
    }
}
