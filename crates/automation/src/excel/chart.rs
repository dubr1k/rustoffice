//! Диаграммы листа: `ChartObjects`, `Shapes.AddChart2` и `Chart`.
//!
//! Excel сначала заводит пустую диаграмму, а потом получает её данные. Модель
//! без данных её не хранит, поэтому заготовка ждёт `SetSourceData`.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_calc::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, SheetId};
use ro_i18n::Phrase;
use ro_sheets::charts::{Chart, ChartChange, ChartKind, Grouping, Labels, SeriesChange, Side};
use ro_sheets::{ChartAnchor, ChartEdit, ChartId, ChartObject, Corner, SeriesIn};

use super::Excel;
use super::thing::Thing;
use crate::color;
use crate::given::{arranged, given as present, needed, nothing, number, place, truth, whole};

/// Лист и номер диаграммы.
pub(super) type Place = (SheetId, ChartId);

const KIND: Phrase = Phrase::new(
    "такой вид диаграммы пока недоступен",
    "this kind of chart is not available yet",
);
const EMPTY: Phrase = Phrase::new(
    "у диаграммы ещё нет данных, сначала вызовите SetSourceData",
    "the chart has no data yet, call SetSourceData first",
);
const SHAPES: Phrase = Phrase::new(
    "макросы пока создают на листе только диаграммы, другие фигуры недоступны",
    "macros can only add charts to a sheet so far, other shapes are not available",
);
const SERIES: Phrase = Phrase::new(
    "данные ряда меняют вместе со всей диаграммой через SetSourceData",
    "change the data of a series together with the whole chart with SetSourceData",
);
const FILES: Phrase = Phrase::new(
    "макрос не сохраняет файлы и не печатает",
    "a macro does not save files or print",
);

/// Диаграмма, которой ещё не дали данных.
#[derive(Debug, Clone)]
pub(super) struct Blank {
    sheet: SheetId,
    /// Слева, сверху, ширина и высота в пунктах.
    rect: [f64; 4],
    name: Option<String>,
    change: ChartChange,
    /// Настоящий номер, когда данные появились.
    made: Option<ChartId>,
}

/// Номера заготовок идут с конца, где настоящих не бывает.
fn blank_index(id: ChartId) -> usize {
    (u32::MAX - id.0) as usize
}

/// Вид, группировка, линия, метки и сглаживание по номеру `XlChartType`.
struct Look {
    kind: ChartKind,
    grouping: Grouping,
    hole: f64,
    /// Есть ли линия и метки, если вид их различает.
    trace: Option<(bool, bool, bool)>,
}

fn look(number: i64) -> Option<Look> {
    use ChartKind as Kind;
    use Grouping::{Clustered, Percent, Stacked};

    let (kind, grouping) = match number {
        51 => (Kind::Column, Clustered),
        52 => (Kind::Column, Stacked),
        53 => (Kind::Column, Percent),
        57 => (Kind::Bar, Clustered),
        58 => (Kind::Bar, Stacked),
        59 => (Kind::Bar, Percent),
        4 | 65 => (Kind::Line, Clustered),
        63 | 66 => (Kind::Line, Stacked),
        64 | 67 => (Kind::Line, Percent),
        1 => (Kind::Area, Clustered),
        76 => (Kind::Area, Stacked),
        77 => (Kind::Area, Percent),
        5 | -4120 => (Kind::Pie, Clustered),
        -4169 | 72..=75 => (Kind::Scatter, Clustered),
        15 => (Kind::Bubble, Clustered),
        -4151 | 81 | 82 => (Kind::Radar, Clustered),
        88 | 89 => (Kind::Stock, Clustered),
        _ => return None,
    };
    Some(Look {
        kind,
        grouping,
        hole: if number == -4120 { 0.5 } else { 0.0 },
        trace: match number {
            4 | 63 | 64 => Some((true, false, false)),
            65..=67 => Some((true, true, false)),
            -4169 => Some((false, true, false)),
            72 => Some((true, true, true)),
            73 => Some((true, false, true)),
            74 => Some((true, true, false)),
            75 => Some((true, false, false)),
            _ => None,
        },
    })
}

fn chart_type(own: &Chart) -> i32 {
    let by_group = |numbers: [i32; 3]| match own.grouping {
        Grouping::Clustered => numbers[0],
        Grouping::Stacked => numbers[1],
        Grouping::Percent => numbers[2],
    };
    match own.kind {
        ChartKind::Column => by_group([51, 52, 53]),
        ChartKind::Bar => by_group([57, 58, 59]),
        ChartKind::Line => by_group([4, 63, 64]),
        ChartKind::Area => by_group([1, 76, 77]),
        ChartKind::Pie if own.hole > 0.0 => -4120,
        ChartKind::Pie => 5,
        ChartKind::Scatter => -4169,
        ChartKind::Bubble => 15,
        ChartKind::Radar => -4151,
        ChartKind::Stock => 88,
    }
}

const SIDES: [(i64, Side); 4] = [
    (-4107, Side::Bottom),
    (-4131, Side::Left),
    (-4152, Side::Right),
    (-4160, Side::Top),
];

/// Дополняет ещё не применённые правки заготовки новыми.
fn merged(old: ChartChange, new: ChartChange) -> ChartChange {
    let mut series = old.series;
    series.extend(new.series);
    ChartChange {
        kind: new.kind.or(old.kind),
        grouping: new.grouping.or(old.grouping),
        hole: new.hole.or(old.hole),
        title: new.title.or(old.title),
        legend: new.legend.or(old.legend),
        labels: new.labels.or(old.labels),
        scheme: new.scheme.or(old.scheme),
        across_title: new.across_title.or(old.across_title),
        up_title: new.up_title.or(old.up_title),
        second_title: new.second_title.or(old.second_title),
        grid: new.grid.or(old.grid),
        low: new.low.or(old.low),
        high: new.high.or(old.high),
        series,
    }
}

impl Excel {
    /// Угол объекта по расстояниям от начала листа.
    fn corner_at(&self, sheet: SheetId, left: f64, top: f64) -> Corner {
        let Some(layout) = self.book().layout(sheet) else {
            return Corner::default();
        };
        let zone = self.zone(sheet, Range::cell(Cell::default()));
        let (mut x, mut y) = (left.max(0.0), top.max(0.0));
        let (mut column, mut row) = (0, 0);
        while column < MAX_COLUMNS - 1 {
            let width = match layout.hidden_columns.contains(&column) {
                true => 0.0,
                false => layout.width(column),
            };
            if x < width {
                break;
            }
            x -= width;
            column += 1;
        }
        while row < MAX_ROWS - 1 {
            let height = match self.is_row_hidden(&zone, row) {
                true => 0.0,
                false => *layout.heights.get(&row).unwrap_or(&layout.default_height),
            };
            if y < height {
                break;
            }
            y -= height;
            row += 1;
        }
        Corner {
            cell: Cell::new(row, column),
            x,
            y,
        }
    }

    /// Расстояния угла от начала листа.
    fn far(&self, sheet: SheetId, corner: Corner) -> Result<(f64, f64), Fault> {
        let zone = self.zone(sheet, Range::cell(corner.cell));
        let left = self.look(&zone, "left")?.number()?;
        let top = self.look(&zone, "top")?.number()?;
        Ok((left + corner.x, top + corner.y))
    }

    fn rect(&self, (sheet, id): Place) -> Result<[f64; 4], Fault> {
        let own = match self.known_chart(id) {
            Ok(own) => own,
            Err(_) => return Ok(self.blank(id)?.rect),
        };
        match own.anchor {
            ChartAnchor::Sized {
                from,
                width,
                height,
            } => {
                let (left, top) = self.far(sheet, from)?;
                Ok([left, top, width, height])
            }
            ChartAnchor::Cells { from, to } => {
                let (left, top) = self.far(sheet, from)?;
                let (right, bottom) = self.far(sheet, to)?;
                Ok([left, top, right - left, bottom - top])
            }
        }
    }

    fn blank(&self, id: ChartId) -> Result<&Blank, Fault> {
        self.blanks.get(blank_index(id)).ok_or(Fault::OBJECT)
    }

    /// Номер в книге. У заготовки его ещё нет.
    fn real(&self, id: ChartId) -> Option<ChartId> {
        match self.blanks.get(blank_index(id)) {
            Some(own) => own.made,
            None => Some(id),
        }
    }

    fn known_chart(&self, id: ChartId) -> Result<&ChartObject, Fault> {
        let own = self.real(id).ok_or_else(|| self.unsupported(EMPTY))?;
        let own = self.book().chart_place(own).ok_or(Fault::OBJECT)?;
        Ok(own.1)
    }

    fn edit_chart(&mut self, id: ChartId, edit: &ChartEdit) -> Result<(), Fault> {
        let own = self.real(id).ok_or_else(|| self.unsupported(EMPTY))?;
        let edit = self.book().edit_chart(own, edit);
        self.commit(edit)
    }

    /// Меняет вид диаграммы или запоминает его для заготовки.
    fn restyle_chart(&mut self, id: ChartId, change: ChartChange) -> Result<(), Fault> {
        if self.real(id).is_some() {
            return self.edit_chart(id, &ChartEdit::Look(Box::new(change)));
        }
        let own = self.blanks.get_mut(blank_index(id)).ok_or(Fault::OBJECT)?;
        own.change = merged(std::mem::take(&mut own.change), change);
        Ok(())
    }

    fn resize_chart(&mut self, (sheet, id): Place, rect: [f64; 4]) -> Result<(), Fault> {
        if self.real(id).is_none() {
            let own = self.blanks.get_mut(blank_index(id)).ok_or(Fault::OBJECT)?;
            own.rect = rect;
            return Ok(());
        }
        let [left, top, width, height] = rect;
        let from = self.corner_at(sheet, left, top);
        self.edit_chart(
            id,
            &ChartEdit::Place(ChartAnchor::Sized {
                from,
                width,
                height,
            }),
        )
    }

    /// Новая заготовка. Возвращает объект `ChartObject`.
    fn add_chart(
        &mut self,
        sheet: SheetId,
        places: [&Value; 4],
        kind: Option<i64>,
    ) -> Result<ChartId, Fault> {
        let mut rect = [0.0, 0.0, 360.0, 216.0];
        for (own, value) in rect.iter_mut().zip(places) {
            *own = number(value, self.locale())?.unwrap_or(*own);
        }
        let id = u32::MAX - u32::try_from(self.blanks.len()).map_err(|_| Fault::MEMORY)?;
        self.blanks.push(Blank {
            sheet,
            rect,
            name: None,
            change: ChartChange::default(),
            made: None,
        });
        let id = ChartId(id);
        if let Some(kind) = kind {
            self.set_type(id, kind)?;
        }
        Ok(id)
    }

    /// Даёт диаграмме данные. Заготовка при этом появляется на листе.
    fn feed(
        &mut self,
        (sheet, id): Place,
        (source, range): (SheetId, Range),
        by: Option<SeriesIn>,
    ) -> Result<(), Fault> {
        if self.real(id).is_some() {
            return self.edit_chart(
                id,
                &ChartEdit::Data {
                    sheet: source,
                    range,
                    by,
                },
            );
        }
        let blank = self.blank(id)?.clone();
        let at = CellKey::new(blank.sheet, Cell::default());
        // Вид рядов применяется, когда сами ряды уже есть.
        let (mut early, mut late) = (blank.change, ChartChange::default());
        std::mem::swap(&mut early.series, &mut late.series);
        let edit = self
            .book()
            .insert_chart((source, range), by, &early, Some(at));
        self.commit(edit)?;
        let made = self.book().charts_on(blank.sheet).last().map(|own| own.id);
        let index = blank_index(id);
        self.blanks[index].made = made;
        self.resize_chart((sheet, id), blank.rect)?;
        if let Some(name) = blank.name {
            self.edit_chart(id, &ChartEdit::Rename(name))?;
        }
        let count = self.known_chart(id)?.chart.series.len();
        late.series.retain(|own| own.index < count);
        match late.series.is_empty() {
            true => Ok(()),
            false => self.restyle_chart(id, late),
        }
    }

    fn set_type(&mut self, id: ChartId, kind: i64) -> Result<(), Fault> {
        let own = look(kind).ok_or_else(|| self.unsupported(KIND))?;
        let is_pie = own.kind == ChartKind::Pie;
        // У заготовки число рядов неизвестно, лишние отбросит `feed`.
        let count = match self.known_chart(id) {
            Ok(own) => own.chart.series.len(),
            Err(_) => 32,
        };
        let series = own.trace.map(|(has_line, has_markers, is_smooth)| {
            let own = (0..count).map(move |index| SeriesChange {
                index,
                has_line: Some(has_line),
                has_markers: Some(has_markers),
                is_smooth: Some(is_smooth),
                ..SeriesChange::default()
            });
            own.collect::<Vec<_>>()
        });
        self.restyle_chart(
            id,
            ChartChange {
                kind: Some(own.kind),
                grouping: (!is_pie).then_some(own.grouping),
                hole: is_pie.then_some(own.hole),
                series: series.unwrap_or_default(),
                ..ChartChange::default()
            },
        )
    }

    pub(super) fn of_charts(
        &mut self,
        sheet: SheetId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let known = self.book().charts_on(sheet);
        match member {
            "count" => Ok(Value::count(known.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let own = match self.plain(needed(present(&index))?)? {
                    Value::Text(name) => {
                        let name = name.to_lowercase();
                        let mut known = known.iter();
                        known.find(|own| own.name.to_lowercase() == name)
                    }
                    own => known.get(place(&own, known.len())?),
                };
                let own = own.ok_or(Fault::SUBSCRIPT)?;
                Ok(Thing::Holder(sheet, own.id).value())
            }
            "add" => {
                let names = ["left", "top", "width", "height"];
                let [left, top, width, height] = arranged(given, names)?;
                let id = self.add_chart(sheet, [&left, &top, &width, &height], None)?;
                Ok(Thing::Holder(sheet, id).value())
            }
            "delete" => {
                nothing(given)?;
                let known: Vec<ChartId> = known.iter().map(|own| own.id).collect();
                for id in known {
                    self.edit_chart(id, &ChartEdit::Remove)?;
                }
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// `Worksheet.Shapes`: из фигур доступны только диаграммы.
    pub(super) fn of_shapes(
        &mut self,
        sheet: SheetId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let (style, own): (usize, [Value; 7]) = match member {
            "addchart" => {
                let names = ["xlcharttype", "left", "top", "width", "height"];
                let [kind, left, top, width, height] = arranged(given, names)?;
                let (one, two) = (Value::Missing, Value::Missing);
                (0, [kind, left, top, width, height, one, two])
            }
            "addchart2" => {
                let names = [
                    "style",
                    "xlcharttype",
                    "left",
                    "top",
                    "width",
                    "height",
                    "newlayout",
                ];
                (1, arranged(given, names)?)
            }
            "count" | "" | "item" => return self.of_charts(sheet, member, given),
            _ => return Err(self.unsupported(SHAPES)),
        };
        let kind = whole(&own[style])?.filter(|own| *own != -1);
        let places = [
            &own[style + 1],
            &own[style + 2],
            &own[style + 3],
            &own[style + 4],
        ];
        let id = self.add_chart(sheet, places, kind)?;
        // Excel сразу берёт данные вокруг выделения, если они там есть.
        let zone = self.selected()?;
        let range = match zone.is_single() {
            true => {
                let data = self.book().book.sheet(zone.sheet);
                data.map(|own| own.region(zone.first().start))
            }
            false => Some(zone.first()),
        };
        let data = self.book().book.sheet(zone.sheet);
        let range = range.filter(|own| data.is_some_and(|data| data.has_content(*own)));
        if let Some(range) = range {
            // Непригодные данные — не ошибка: их зададут позже.
            let _ = self.feed((sheet, id), (zone.sheet, range), None);
        }
        Ok(Thing::Holder(sheet, id).value())
    }

    pub(super) fn of_holder(
        &mut self,
        own: Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let (sheet, id) = own;
        match member {
            "chart" => Ok(Thing::Chart(sheet, id).value()),
            "" | "name" => Ok(Value::text(match self.known_chart(id) {
                Ok(own) => own.name.clone(),
                Err(_) => self.blank(id)?.name.clone().unwrap_or_default(),
            })),
            "left" | "top" | "width" | "height" => {
                let [left, top, width, height] = self.rect(own)?;
                Ok(Value::Double(match member {
                    "left" => left,
                    "top" => top,
                    "width" => width,
                    _ => height,
                }))
            }
            "topleftcell" => {
                let [left, top, ..] = self.rect(own)?;
                let cell = self.corner_at(sheet, left, top).cell;
                Ok(Thing::Range(self.zone(sheet, Range::cell(cell))).value())
            }
            "index" => {
                let real = self.real(id).ok_or_else(|| self.unsupported(EMPTY))?;
                let mut known = self.book().charts_on(sheet).iter();
                let index = known.position(|own| own.id == real);
                Ok(Value::count(index.ok_or(Fault::OBJECT)? + 1))
            }
            "activate" | "select" => Ok(Value::Boolean(true)),
            "haschart" => Ok(Value::Boolean(true)),
            "delete" => {
                // Заготовки на листе ещё нет, удалять нечего.
                if self.real(id).is_some() {
                    self.edit_chart(id, &ChartEdit::Remove)?;
                }
                Ok(Value::Empty)
            }
            "parent" => Ok(Thing::Sheet(sheet).value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_holder(
        &mut self,
        own: Place,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "name" => {
                let name = self.text(value)?;
                match self.real(own.1) {
                    Some(_) => self.edit_chart(own.1, &ChartEdit::Rename(name)),
                    None => {
                        let index = blank_index(own.1);
                        self.blanks.get_mut(index).ok_or(Fault::OBJECT)?.name = Some(name);
                        Ok(())
                    }
                }
            }
            "left" | "top" | "width" | "height" => {
                let mut rect = self.rect(own)?;
                let index = match member {
                    "left" => 0,
                    "top" => 1,
                    "width" => 2,
                    _ => 3,
                };
                rect[index] = self.number(value)?;
                self.resize_chart(own, rect)
            }
            "placement" | "roundedcorners" | "shadow" => Ok(()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_chart(
        &mut self,
        own: Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let (sheet, id) = own;
        match member {
            "setsourcedata" => {
                let [source, by] = arranged(given, ["source", "plotby"])?;
                let Some(Thing::Range(source)) = source.foreign() else {
                    return Err(Fault::TYPE);
                };
                let source = self.current(source)?;
                let by = match whole(&by)? {
                    None => None,
                    Some(1) => Some(SeriesIn::Rows),
                    Some(2) => Some(SeriesIn::Columns),
                    Some(_) => return Err(Fault::ARGUMENT),
                };
                self.feed(own, (source.sheet, source.first()), by)?;
                Ok(Value::Empty)
            }
            "charttitle" => Ok(Thing::ChartTitle(sheet, id).value()),
            "legend" => Ok(Thing::Legend(sheet, id).value()),
            "axes" => {
                let [kind, group] = arranged(given, ["type", "axisgroup"])?;
                if whole(&group)?.is_some_and(|own| own != 1) {
                    return Err(self.unsupported(KIND));
                }
                match whole(&kind)? {
                    Some(1) => Ok(Thing::Axis(sheet, id, true).value()),
                    Some(2) => Ok(Thing::Axis(sheet, id, false).value()),
                    _ => Err(Fault::ARGUMENT),
                }
            }
            "seriescollection" | "fullseriescollection" => {
                let [index] = arranged(given, ["index"])?;
                let Some(index) = present(&index) else {
                    return Ok(Thing::SeriesList(sheet, id).value());
                };
                self.series(own, index)
            }
            "applydatalabels" => {
                let labels = Labels {
                    value: true,
                    ..Labels::default()
                };
                self.restyle_chart(
                    id,
                    ChartChange {
                        labels: Some(labels),
                        ..ChartChange::default()
                    },
                )?;
                Ok(Value::Empty)
            }
            "parent" => Ok(Thing::Holder(sheet, id).value()),
            "delete" => self.of_holder(own, "delete", given),
            "activate" | "select" | "refresh" | "clearstyle" => Ok(Value::Empty),
            "export" | "printout" | "exportasfixedformat" => Err(self.unsupported(FILES)),
            _ => {
                nothing(given)?;
                let chart = &self.known_chart(id)?.chart;
                Ok(match member {
                    "charttype" => Value::Long(chart_type(chart)),
                    "hastitle" => Value::Boolean(chart.title.is_some()),
                    "haslegend" => Value::Boolean(chart.legend.is_some()),
                    "" | "name" => Value::text(self.known_chart(id)?.name.clone()),
                    _ => return Err(Fault::MEMBER.about(member)),
                })
            }
        }
    }

    pub(super) fn set_chart(
        &mut self,
        own: Place,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let id = own.1;
        let known = self.known_chart(id).ok().map(|own| own.chart.clone());
        let mut change = ChartChange::default();
        match member {
            "charttype" => {
                let kind = self.whole(value)?;
                return self.set_type(id, kind);
            }
            "hastitle" => {
                let has_title = known.and_then(|own| own.title).is_some();
                change.title = match (self.truth(value)?, has_title) {
                    (true, true) => return Ok(()),
                    (true, false) => Some(self.language.pick("Название", "Title").to_owned()),
                    (false, _) => Some(String::new()),
                };
            }
            "haslegend" => {
                let side = known.and_then(|own| own.legend).unwrap_or(Side::Right);
                change.legend = Some(self.truth(value)?.then_some(side));
            }
            "name" => return self.set_holder(own, member, value),
            "chartstyle" | "plotvisibleonly" | "displayblanksas" => return Ok(()),
            _ => return Err(Fault::MEMBER.about(member)),
        }
        self.restyle_chart(id, change)
    }

    /// `ChartTitle` и `AxisTitle` хранят один текст.
    pub(super) fn of_title(&mut self, (sheet, id): Place, member: &str) -> Result<Value, Fault> {
        match member {
            "" | "text" | "caption" => {
                let title = match self.known_chart(id) {
                    Ok(own) => own.chart.title.clone(),
                    Err(_) => self.blank(id)?.change.title.clone(),
                };
                Ok(Value::text(title.unwrap_or_default()))
            }
            // `ChartTitle.Characters.Text` — тот же текст.
            "characters" => Ok(Thing::ChartTitle(sheet, id).value()),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_title(
        &mut self,
        own: Place,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        match member {
            "" | "text" | "caption" => {
                let title = self.text(value)?;
                self.restyle_chart(
                    own.1,
                    ChartChange {
                        title: Some(title),
                        ..ChartChange::default()
                    },
                )
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_legend(&mut self, own: Place, member: &str) -> Result<Value, Fault> {
        let side = self.known_chart(own.1)?.chart.legend;
        match member {
            "position" => {
                let side = side.ok_or(Fault::OBJECT)?;
                let known = SIDES.iter().find(|(_, own)| *own == side);
                Ok(Value::Long(
                    known.map_or(-4152, |(number, _)| *number as i32),
                ))
            }
            "delete" => {
                self.set_chart(own, "haslegend", &Value::Boolean(false))?;
                Ok(Value::Empty)
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_legend(
        &mut self,
        own: Place,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        if member != "position" {
            return Err(Fault::MEMBER.about(member));
        }
        let number = self.whole(value)?;
        let known = SIDES.iter().find(|(own, _)| *own == number);
        let (_, side) = *known.ok_or(Fault::ARGUMENT)?;
        self.restyle_chart(
            own.1,
            ChartChange {
                legend: Some(Some(side)),
                ..ChartChange::default()
            },
        )
    }

    /// Ось: горизонтальная, если `is_across`.
    pub(super) fn of_axis(
        &mut self,
        (sheet, id): Place,
        is_across: bool,
        member: &str,
    ) -> Result<Value, Fault> {
        if member == "axistitle" {
            return Ok(Thing::Axis(sheet, id, is_across).value());
        }
        let chart = &self.known_chart(id)?.chart;
        let own = if is_across { &chart.across } else { &chart.up };
        let bound = |own: Option<f64>| own.map_or(Value::Double(0.0), Value::Double);
        Ok(match member {
            "hastitle" => Value::Boolean(own.title.is_some()),
            "" | "text" | "caption" => Value::text(own.title.clone().unwrap_or_default()),
            "characters" => Thing::Axis(sheet, id, is_across).value(),
            "minimumscale" => bound(own.low),
            "maximumscale" => bound(own.high),
            "minimumscaleisauto" => Value::Boolean(own.low.is_none()),
            "maximumscaleisauto" => Value::Boolean(own.high.is_none()),
            "hasmajorgridlines" => Value::Boolean(own.grid),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_axis(
        &mut self,
        own: Place,
        is_across: bool,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let mut change = ChartChange::default();
        let mut title = |text: String| match is_across {
            true => change.across_title = Some(text),
            false => change.up_title = Some(text),
        };
        match member {
            "" | "text" | "caption" => title(self.text(value)?),
            "hastitle" => {
                let known = self.of_axis(own, is_across, "hastitle").ok();
                let has_title = matches!(known, Some(Value::Boolean(true)));
                match (self.truth(value)?, has_title) {
                    (true, true) => return Ok(()),
                    (true, false) => {
                        title(self.language.pick("Название оси", "Axis Title").to_owned());
                    }
                    (false, _) => title(String::new()),
                }
            }
            // Границы и сетку модель меняет только у оси значений.
            "minimumscale" if !is_across => change.low = Some(Some(self.number(value)?)),
            "maximumscale" if !is_across => change.high = Some(Some(self.number(value)?)),
            "minimumscaleisauto" if !is_across => {
                if !self.truth(value)? {
                    return Ok(());
                }
                change.low = Some(None);
            }
            "maximumscaleisauto" if !is_across => {
                if !self.truth(value)? {
                    return Ok(());
                }
                change.high = Some(None);
            }
            "hasmajorgridlines" if !is_across => change.grid = Some(self.truth(value)?),
            "hasminorgridlines" | "majorunitisauto" | "minorunitisauto" => return Ok(()),
            _ => return Err(self.unsupported(KIND)),
        }
        self.restyle_chart(own.1, change)
    }

    fn series(&self, (sheet, id): Place, index: &Value) -> Result<Value, Fault> {
        let known = &self.known_chart(id)?.chart.series;
        let index = match self.plain(index)? {
            Value::Text(name) => {
                let found = known.iter().position(|own| own.title() == *name);
                found.ok_or(Fault::SUBSCRIPT)?
            }
            own => place(&own, known.len())?,
        };
        Ok(Thing::Series(sheet, id, index).value())
    }

    pub(super) fn of_series_list(
        &mut self,
        own: Place,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::count(match self.known_chart(own.1) {
                Ok(own) => own.chart.series.len(),
                Err(_) => 0,
            })),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                self.series(own, needed(present(&index))?)
            }
            "newseries" | "add" | "extend" => Err(self.unsupported(SERIES)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_series(
        &mut self,
        (_, id): Place,
        index: usize,
        member: &str,
    ) -> Result<Value, Fault> {
        let chart = &self.known_chart(id)?.chart;
        let own = chart.series.get(index).ok_or(Fault::OBJECT)?;
        Ok(match member {
            "" | "name" => Value::text(own.title()),
            "charttype" => Value::Long(chart_type(&Chart {
                kind: own.overlay.unwrap_or(chart.kind),
                ..chart.clone()
            })),
            "axisgroup" => Value::Long(if own.is_secondary { 2 } else { 1 }),
            "color" => own.color.map_or(Value::Null, color::to_value),
            _ => return Err(Fault::MEMBER.about(member)),
        })
    }

    pub(super) fn set_series(
        &mut self,
        own: Place,
        index: usize,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let mut series = SeriesChange {
            index,
            ..SeriesChange::default()
        };
        match member {
            "charttype" => {
                let kind = look(self.whole(value)?).ok_or_else(|| self.unsupported(KIND))?;
                series.kind = Some(kind.kind);
            }
            "axisgroup" => series.is_secondary = Some(self.whole(value)? == 2),
            "smooth" => series.is_smooth = truth(&self.plain(value)?, self.locale())?,
            "markerstyle" => series.has_markers = Some(self.whole(value)? != -4142),
            "name" | "values" | "xvalues" | "formula" => return Err(self.unsupported(SERIES)),
            _ => return Err(Fault::MEMBER.about(member)),
        }
        self.restyle_chart(
            own.1,
            ChartChange {
                series: vec![series],
                ..ChartChange::default()
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_survive_the_round_trip() {
        for number in [51, 52, 59, 4, 77, 5, -4120, 15] {
            let own = look(number).unwrap();
            let chart = Chart {
                kind: own.kind,
                grouping: own.grouping,
                hole: own.hole,
                ..Chart::default()
            };
            assert_eq!(i64::from(chart_type(&chart)), number);
        }
        assert!(look(-4100).is_none());
    }

    #[test]
    fn later_changes_of_a_blank_chart_win() {
        let title = |text: &str| ChartChange {
            title: Some(text.to_owned()),
            ..ChartChange::default()
        };
        let own = merged(title("Раньше"), title("Позже"));
        assert_eq!(own.title.as_deref(), Some("Позже"));
        let own = merged(own, ChartChange::default());
        assert_eq!(own.title.as_deref(), Some("Позже"));
    }
}
