//! Диаграмма: вложенный поток записей за описанием её рамки.

use ro_calc::Cell;
use ro_charts::{AxisLook, Chart, ChartKind, Grouping, Labels, Paint, Series, Side};
use ro_codecs::bytes::Put;
use ro_ptg::Kind;

use super::loss::Loss;
use super::stream::Stream;
use super::{Book, colors, start, text};
use crate::ids;
use crate::ids::chart::{
    AREA, AREA_FORMAT, ATTACHED_LABEL, AXES_USED, AXIS, AXIS_EXT, AXIS_LINE, AXIS_PARENT, BAR,
    BEGIN, CATEGORY_RANGE, CHART, CHART_FORMAT, CHART_LINE, CHART_LINK, DATA_FORMAT, DATA_INDEX,
    DEFAULT_TEXT, END, FONT_INDEX, FRAME, LEGEND, LINE, LINE_FORMAT, LINK, MARKER_FORMAT,
    NUMBER_CODE, OBJECT_LINK, PIE, PIE_FORMAT, PLOT_AREA, PLOT_GROWTH, POSITION, RADAR, SCATTER,
    SERIES, SERIES_FORMAT, SERIES_GROUP, SERIES_TEXT, SHEET_PROPERTIES, TEXT, TICK, UNITS,
    VALUE_RANGE,
};

/// Пределы Excel 97–2003.
const MAX_SERIES: usize = 255;
const MAX_POINTS: usize = 32_000;
/// Точек, у которых цвет записывается отдельно.
const MAX_PAINTED: usize = 1000;
/// Номер точки, который означает весь ряд.
const WHOLE: u16 = 0xFFFF;
/// Цвета, которые выбирает программа: линия и фон.
const LINE_COLOR: u16 = 0x4D;
const BACK_COLOR: u16 = 0x4E;
/// Линии нет.
const NO_LINE: u16 = 5;

/// Ряды одного вида на одной паре осей.
struct Group {
    kind: ChartKind,
    is_secondary: bool,
    series: Vec<usize>,
}

struct Writer<'a, 'b, 'c> {
    chart: &'a Chart,
    book: &'a mut Book<'b>,
    output: &'c mut Stream,
}

pub fn write(chart: &Chart, size: (f64, f64), book: &mut Book, output: &mut Stream) {
    if chart.series.len() > MAX_SERIES {
        book.losses.add(Loss::Chart);
    }
    let groups = groups(chart);
    start(0x20, output);
    for id in [ids::HEADER, ids::FOOTER] {
        output.put(id, &[]);
    }
    output.word(ids::CENTER_ACROSS, 0);
    output.word(ids::CENTER_DOWN, 0);
    output.word(ids::PRINT_SIZE, 3);
    output.word(ids::PROTECT, 0);
    output.word(UNITS, 0);
    let mut writer = Writer {
        chart,
        book,
        output,
    };
    writer.whole(size, &groups);
    writer.cache();
    writer.output.put(ids::EOF, &[]);
}

/// Группы рядов: сначала первая пара осей, в ней сначала основной вид.
fn groups(chart: &Chart) -> Vec<Group> {
    let count = chart.series.len().min(MAX_SERIES);
    let has_two = chart.series.iter().take(count).any(|own| !own.is_secondary);
    let mut output = vec![Group {
        kind: chart.kind,
        is_secondary: false,
        series: Vec::new(),
    }];
    for (index, own) in chart.series.iter().take(count).enumerate() {
        let kind = chart.kind_of(index);
        let is_secondary = own.is_secondary && has_two && chart.kind.has_axes();
        let mut known = output.iter_mut();
        match known.find(|own| own.kind == kind && own.is_secondary == is_secondary) {
            Some(group) => group.series.push(index),
            None => output.push(Group {
                kind,
                is_secondary,
                series: vec![index],
            }),
        }
    }
    // Основной вид бывает целиком на второй оси.
    if output.iter().filter(|own| !own.is_secondary).count() > 1 {
        output.retain(|own| !own.series.is_empty());
    }
    output.sort_by_key(|own| own.is_secondary);
    output
}

fn is_drawn_by_line(kind: ChartKind) -> bool {
    matches!(
        kind,
        ChartKind::Line | ChartKind::Scatter | ChartKind::Radar | ChartKind::Stock
    )
}

impl Writer<'_, '_, '_> {
    fn begin(&mut self) {
        self.output.put(BEGIN, &[]);
    }

    fn end(&mut self) {
        self.output.put(END, &[]);
    }

    fn words(&mut self, id: u16, values: &[u16]) {
        let mut data = Vec::new();
        values.iter().for_each(|value| data.put_u16(*value));
        self.output.put(id, &data);
    }

    fn whole(&mut self, (width, height): (f64, f64), groups: &[Group]) {
        let mut data = vec![0; 8];
        for side in [width, height] {
            data.put_i32((side.clamp(1.0, 32_000.0) * 65_536.0).round() as i32);
        }
        self.output.put(CHART, &data);
        self.begin();
        self.words(ids::ZOOM, &[1, 1]);
        self.words(PLOT_GROWTH, &[0, 1, 0, 1]);
        self.frame(self.chart.background);
        // По номеру записи ряда находятся и его сохранённые значения.
        for index in 0..self.chart.series.len().min(MAX_SERIES) {
            let place = groups.iter().position(|own| own.series.contains(&index));
            let place = place.unwrap_or(0);
            self.series(index, groups[place].kind, place as u16);
        }
        // Показываются только видимые ячейки, пустые пропускаются.
        self.output.put(SHEET_PROPERTIES, &[0x0A, 0, 0, 0]);
        for kind in [2, 3] {
            self.words(DEFAULT_TEXT, &[kind]);
            self.label(None, None, 0);
        }
        let has_second = groups.iter().any(|own| own.is_secondary);
        self.words(AXES_USED, &[1 + u16::from(has_second)]);
        self.axes(groups, false);
        if has_second {
            self.axes(groups, true);
        }
        let title = self.chart.title.as_deref().filter(|own| !own.is_empty());
        if title.is_some() || self.chart.series.len() == 1 {
            // Без отметки об удалении Excel подпишет единственный ряд сам.
            self.label(title, Some(1), 0);
        }
        self.end();
    }

    /// Рамка с заливкой. Без цвета фон прозрачный.
    fn frame(&mut self, fill: Option<[u8; 3]>) {
        self.words(FRAME, &[0, 3]);
        self.begin();
        self.no_line();
        self.area(fill);
        self.end();
    }

    fn no_line(&mut self) {
        self.line_format(None, NO_LINE, 0x08);
    }

    /// Линия: цвет, вид и признаки. Без цвета его выбирает программа.
    fn line_format(&mut self, color: Option<[u8; 3]>, style: u16, flags: u16) {
        let mut data = Vec::new();
        colors::plain(color.unwrap_or_default(), &mut data);
        data.put_u16(style);
        data.put_u16(if color.is_some() { 0 } else { 0xFFFF });
        data.put_u16(flags);
        data.put_u16(color.map_or(LINE_COLOR, |color| self.book.colors.index(color)));
        self.output.put(LINE_FORMAT, &data);
    }

    fn area(&mut self, fill: Option<[u8; 3]>) {
        let mut data = Vec::new();
        colors::plain(fill.unwrap_or([0xFF; 3]), &mut data);
        colors::plain([0xFF; 3], &mut data);
        data.put_u16(u16::from(fill.is_some()));
        data.put_u16(0);
        data.put_u16(fill.map_or(BACK_COLOR, |color| self.book.colors.index(color)));
        data.put_u16(LINE_COLOR);
        self.output.put(AREA_FORMAT, &data);
    }

    /// Ссылка ряда на ячейки. `None` — ссылки нет или она не записывается.
    fn link(&mut self, role: u8, formula: Option<&str>, is_own: bool) {
        let text = formula.filter(|own| !own.is_empty());
        let tokens = text.and_then(|text| {
            let text = text.trim_start_matches('=');
            let own = self.book.links.encode(text, Kind::Name, Cell::default())?;
            own.extra.is_empty().then_some(own.tokens)
        });
        if text.is_some() && tokens.is_none() {
            self.book.losses.add(Loss::Chart);
        }
        let kind = match (&tokens, is_own) {
            (Some(_), _) => 2,
            (None, true) => 1,
            (None, false) => 0,
        };
        let tokens = tokens.unwrap_or_default();
        let mut data = vec![role, kind, 0, 0, 0, 0];
        data.put_u16(tokens.len() as u16);
        data.put(&tokens);
        self.output.put(LINK, &data);
    }

    fn named(&mut self, name: &str) {
        let mut data = vec![0, 0];
        text::short(name, &mut data);
        self.output.put(SERIES_TEXT, &data);
    }

    fn series(&mut self, index: usize, kind: ChartKind, group: u16) {
        let own = &self.chart.series[index];
        let is_numeric = self.chart.kind.is_numeric();
        let count = own.values.points.len();
        let across = match is_numeric {
            true => own.positions.points.len(),
            false => own.categories.points.len(),
        };
        if count.max(across) > MAX_POINTS {
            self.book.losses.add(Loss::Chart);
        }
        let short = |count: usize| count.min(MAX_POINTS) as u16;
        let kinds = if is_numeric { 1 } else { 3 };
        let sizes = short(own.sizes.points.len());
        self.words(
            SERIES,
            &[kinds, 1, short(across.max(count)), short(count), 1, sizes],
        );
        self.begin();
        let title = own.title();
        self.link(0, own.name.formula.as_deref(), !title.is_empty());
        if !title.is_empty() {
            self.named(&title);
        }
        self.link(1, own.values.formula.as_deref(), true);
        match is_numeric {
            true => self.link(2, own.positions.formula.as_deref(), across > 0),
            false => self.link(2, own.categories.formula.as_deref(), across > 0),
        }
        self.link(3, own.sizes.formula.as_deref(), sizes > 0);
        let color = self.chart.series_color(index);
        self.data_format(own, kind, (WHOLE, index as u16), color);
        for (point, color) in self.points(own, index) {
            self.data_format(own, kind, (point as u16, index as u16), color);
        }
        self.words(SERIES_GROUP, &[group]);
        self.end();
    }

    /// Точки, цвет которых отличается от цвета ряда.
    fn points(&self, own: &Series, index: usize) -> Vec<(usize, [u8; 3])> {
        let count = own.values.points.len().min(MAX_PAINTED);
        if self.chart.is_varied() {
            let color = |point: usize| {
                let known = own.colors.get(&point).copied();
                known.unwrap_or_else(|| self.chart.color(Paint::Accent(point)))
            };
            return (0..count).map(|point| (point, color(point))).collect();
        }
        let base = self.chart.series_color(index);
        let colors = own.colors.iter().filter(|(_, color)| **color != base);
        let colors = colors.filter(|(point, _)| **point < MAX_POINTS);
        colors.map(|(point, color)| (*point, *color)).collect()
    }

    /// Вид ряда или одной его точки.
    fn data_format(
        &mut self,
        own: &Series,
        kind: ChartKind,
        (point, index): (u16, u16),
        color: [u8; 3],
    ) {
        self.words(DATA_FORMAT, &[point, index, index, 0]);
        self.begin();
        let is_line = is_drawn_by_line(kind);
        let trace = own.trace;
        if is_line && (!trace.line || kind == ChartKind::Stock) {
            self.no_line();
        } else {
            self.line_format(Some(color), 0, 0);
        }
        if is_line {
            // Заливку линии выбирает программа.
            self.output.put(
                AREA_FORMAT,
                &[0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0, 1, 0, 1, 0, 8, 0, 9, 0],
            );
        } else {
            self.area(Some(color));
        }
        self.words(PIE_FORMAT, &[0]);
        if is_line {
            self.words(SERIES_FORMAT, &[u16::from(trace.smooth)]);
            self.marker(trace.marker, index, color);
        }
        let labels = own.labels.unwrap_or(self.chart.labels);
        if point == WHOLE && !labels.is_empty() {
            let is_share = kind == ChartKind::Pie;
            self.words(ATTACHED_LABEL, &[labelled(labels, is_share)]);
        }
        self.end();
    }

    fn marker(&mut self, is_shown: bool, index: u16, color: [u8; 3]) {
        // Квадрат, ромб, треугольник и круг хорошо различимы.
        const KINDS: [u16; 4] = [8, 1, 2, 3];
        let kind = KINDS[usize::from(index) % KINDS.len()];
        let mut data = Vec::new();
        colors::plain(color, &mut data);
        colors::plain(color, &mut data);
        data.put_u16(if is_shown { kind } else { 0 });
        data.put_u16(0);
        let color = self.book.colors.index(color);
        data.put_u16(color);
        data.put_u16(color);
        // Поперечник в двадцатых долях пункта.
        data.put_u32(100);
        self.output.put(MARKER_FORMAT, &data);
    }

    /// Надпись: название диаграммы или оси. `link` — к чему она относится.
    fn label(&mut self, title: Option<&str>, link: Option<u16>, turn: u16) {
        let mut flags = 0x80;
        if link.is_some() && title.is_none() {
            // Надпись удалена.
            flags |= 0x40;
        }
        let mut data = vec![2, 2, 1, 0];
        colors::plain(self.chart.ink.unwrap_or_default(), &mut data);
        data.put(&[0; 16]);
        data.put_u16(flags | u16::from(self.chart.ink.is_none()));
        let ink = self.chart.ink.map(|color| self.book.colors.index(color));
        data.put_u16(ink.unwrap_or(LINE_COLOR));
        data.put_u16(0);
        data.put_u16(turn);
        self.output.put(TEXT, &data);
        self.begin();
        self.position((2, 2), [0; 4]);
        if link == Some(1) && title.is_some() {
            let usual = self.book.usual_font();
            let font = ro_ledger::Font {
                size: usual.size * 1.3,
                bold: true,
                ..usual
            };
            if let Some(font) = self.book.fonts.index(&font) {
                self.words(FONT_INDEX, &[font]);
            }
        }
        self.link(0, None, true);
        if let Some(title) = title {
            self.named(title);
        }
        if let Some(link) = link {
            self.words(OBJECT_LINK, &[link, 0, 0]);
        }
        self.end();
    }

    fn position(&mut self, (start, end): (u16, u16), sides: [u16; 4]) {
        let [x, y, width, height] = sides;
        self.words(POSITION, &[start, end, x, 0, y, 0, width, 0, height, 0]);
    }

    /// Пара осей и группы рядов на ней.
    fn axes(&mut self, groups: &[Group], is_secondary: bool) {
        let mut data = u16::from(is_secondary).to_le_bytes().to_vec();
        data.put(&[0; 16]);
        self.output.put(AXIS_PARENT, &data);
        self.begin();
        self.position((2, 2), [400, 500, 3000, 2900]);
        let chart = self.chart;
        if chart.kind != ChartKind::Pie {
            let hidden = AxisLook {
                is_hidden: true,
                ..AxisLook::default()
            };
            let (across, up) = match is_secondary {
                true => (&hidden, &chart.second),
                false => (&chart.across, &chart.up),
            };
            let is_area = groups.iter().all(|own| own.kind == ChartKind::Area);
            self.axis(0, across, (is_secondary, is_area));
            self.axis(1, up, (is_secondary, is_area));
            // Ось значений лежачей диаграммы идёт понизу.
            let is_lying = chart.kind == ChartKind::Bar;
            for (axis, link, is_upright) in [(up, 2, !is_lying), (across, 3, is_lying)] {
                if let Some(title) = axis.title.as_deref().filter(|own| !own.is_empty()) {
                    self.label(Some(title), Some(link), if is_upright { 90 } else { 0 });
                }
            }
        }
        if !is_secondary {
            self.output.put(PLOT_AREA, &[]);
            self.frame(chart.field);
        }
        let all = groups.iter().enumerate();
        for (place, group) in all.filter(|(_, own)| own.is_secondary == is_secondary) {
            self.group(group, place as u16);
        }
        self.end();
    }

    fn axis(&mut self, kind: u16, own: &AxisLook, (is_secondary, is_area): (bool, bool)) {
        let mut data = kind.to_le_bytes().to_vec();
        data.put(&[0; 16]);
        self.output.put(AXIS, &data);
        self.begin();
        if kind == 0 && !self.chart.kind.is_numeric() {
            // Столбцы стоят между делениями, вторая ось значений — справа.
            let flags = u16::from(!is_area) | u16::from(is_secondary) << 1;
            self.words(CATEGORY_RANGE, &[1, 1, 1, flags]);
            self.words(AXIS_EXT, &[0, 0, 1, 0, 1, 0, 0, 0, 0xEF]);
        } else {
            self.value_range(own);
        }
        if kind == 1 && self.chart.is_percent {
            self.words(NUMBER_CODE, &[9]);
        }
        self.tick(own);
        self.words(AXIS_LINE, &[0]);
        if own.is_hidden {
            self.no_line();
        } else {
            self.line_format(None, 0, 0x0D);
        }
        if own.grid {
            self.words(AXIS_LINE, &[1]);
            let color = self.chart.color(Paint::Grid);
            self.line_format(Some(color), 0, 0);
        }
        self.end();
    }

    fn value_range(&mut self, own: &AxisLook) {
        let is_known = |own: &f64| own.is_finite();
        let mut limits = (own.low.filter(is_known), own.high.filter(is_known));
        if let (Some(low), Some(high)) = limits
            && low >= high
        {
            limits = (None, None);
        }
        let mut data = Vec::new();
        data.put_f64(limits.0.unwrap_or(0.0));
        data.put_f64(limits.1.unwrap_or(0.0));
        data.put(&[0; 24]);
        let flags = 0x11C | u16::from(limits.0.is_none()) | u16::from(limits.1.is_none()) << 1;
        data.put_u16(flags);
        self.output.put(VALUE_RANGE, &data);
    }

    /// Деления и подписи оси.
    fn tick(&mut self, own: &AxisLook) {
        let (mark, place) = if own.is_hidden { (0, 0) } else { (2, 3) };
        let mut data = vec![mark, 0, place, 1];
        colors::plain(self.chart.ink.unwrap_or_default(), &mut data);
        data.put(&[0; 16]);
        let ink = self.chart.ink.map(|color| self.book.colors.index(color));
        data.put_u16(0x22 | u16::from(ink.is_none()));
        data.put_u16(ink.unwrap_or(LINE_COLOR));
        data.put_u16(0);
        self.output.put(TICK, &data);
    }

    fn group(&mut self, own: &Group, place: u16) {
        let chart = self.chart;
        let mut data = vec![0; 16];
        data.put_u16(u16::from(chart.is_varied()));
        data.put_u16(place);
        self.output.put(CHART_FORMAT, &data);
        self.begin();
        // Доли — это накопление, приведённое к целому.
        let stacked = match (own.kind == chart.kind, chart.grouping) {
            (false, _) | (_, Grouping::Clustered) => 0,
            (_, Grouping::Stacked) => 1,
            (_, Grouping::Percent) => 3,
        };
        match own.kind {
            ChartKind::Column | ChartKind::Bar => {
                let overlap = match stacked {
                    0 => (chart.overlap * 100.0).round().clamp(-100.0, 100.0) as i16,
                    _ => 100,
                };
                let gap = (chart.gap * 100.0).round().clamp(0.0, 500.0) as u16;
                // Нахлёст записывается с обратным знаком.
                let overlap = (-overlap).cast_unsigned();
                let flags = u16::from(own.kind == ChartKind::Bar) | stacked << 1;
                self.words(BAR, &[overlap, gap, flags]);
            }
            ChartKind::Line => self.words(LINE, &[stacked]),
            ChartKind::Stock => self.words(LINE, &[0]),
            ChartKind::Area => self.words(AREA, &[stacked]),
            ChartKind::Pie => {
                let hole = match chart.hole {
                    hole if hole > 0.0 => (hole * 100.0).round().clamp(10.0, 90.0) as u16,
                    _ => 0,
                };
                self.words(PIE, &[0, hole, 2]);
            }
            ChartKind::Scatter => self.words(SCATTER, &[100, 1, 0]),
            ChartKind::Bubble => self.words(SCATTER, &[100, 1, 1]),
            ChartKind::Radar => self.words(RADAR, &[1, 0]),
        }
        self.output.put(CHART_LINK, &[0; 10]);
        if place == 0
            && let Some(side) = chart.legend
        {
            self.legend(side);
        }
        if own.kind == ChartKind::Stock {
            // Отрезки от наименьшей цены до наибольшей.
            self.words(CHART_LINE, &[1]);
            self.line_format(None, 0, 0x09);
        }
        self.end();
    }

    fn legend(&mut self, side: Side) {
        // Место в тысячных долях от четверти диаграммы, вид и направление.
        let (place, kind, flags) = match side {
            Side::Bottom => ([1500, 3700], 0, 0x0F),
            Side::Top => ([1500, 300], 2, 0x0F),
            Side::Right => ([3400, 1700], 3, 0x1F),
            Side::Left => ([50, 1700], 4, 0x1F),
        };
        let mut data = Vec::new();
        for value in [place[0], place[1], 500, 300] {
            data.put_i32(value);
        }
        data.put(&[kind, 1]);
        data.put_u16(flags);
        self.output.put(LEGEND, &data);
        self.begin();
        self.position((5, 2), [place[0] as u16, place[1] as u16, 0, 0]);
        self.label(None, None, 0);
        self.end();
    }

    /// Сохранённые значения: строка — номер точки, столбец — номер ряда.
    fn cache(&mut self) {
        let chart = self.chart;
        let series = || chart.series.iter().take(MAX_SERIES);
        let points = series().map(|own| own.values.points.len()).max();
        let mut data = vec![0; 4];
        data.put_u32(points.unwrap_or(0).min(MAX_POINTS) as u32);
        data.put_u16(0);
        data.put_u16(series().count() as u16);
        data.put_u16(0);
        self.output.put(ids::DIMENSIONS, &data);
        for kind in 1..=3 {
            self.words(DATA_INDEX, &[kind]);
            for (column, own) in series().enumerate() {
                match kind {
                    1 => self.numbers(column, &own.values.points),
                    2 if chart.kind.is_numeric() => self.numbers(column, &own.positions.points),
                    2 => self.names(column, &own.categories.points),
                    _ => self.numbers(column, &own.sizes.points),
                }
            }
        }
    }

    fn numbers(&mut self, column: usize, points: &[Option<f64>]) {
        for (row, value) in points.iter().take(MAX_POINTS).enumerate() {
            if let Some(value) = value.filter(|own| own.is_finite()) {
                let mut data = place(row, column);
                data.put_f64(value);
                self.output.put(ids::NUMBER, &data);
            }
        }
    }

    fn names(&mut self, column: usize, points: &[String]) {
        for (row, value) in points.iter().take(MAX_POINTS).enumerate() {
            let mut data = place(row, column);
            text::long(value, 255, &mut data);
            self.output.put(ids::LABEL, &data);
        }
    }
}

fn place(row: usize, column: usize) -> Vec<u8> {
    let mut data = Vec::new();
    data.put_u16(row as u16);
    data.put_u16(column as u16);
    data.put_u16(0);
    data
}

/// Подписи точек. Доли бывают только у круговой.
fn labelled(own: Labels, is_share: bool) -> u16 {
    let percent = own.percent && is_share;
    let both = percent && own.category;
    u16::from(own.value)
        | u16::from(percent) << 1
        | u16::from(both) << 2
        | u16::from(own.category) << 4
}
