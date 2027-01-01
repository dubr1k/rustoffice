//! Запись диаграммы.

use ro_charts::{AxisLook, Chart, ChartKind, DataRange, Grouping, Labels, Series, Side};
use ro_codecs::xml::escape_text;
use ro_odf::attribute;
use ro_odf::units::hex;

use crate::read::swap;
use crate::{Address, KINDS, LOCAL};

struct Writer<'a> {
    address: Address<'a>,
    has_formula: bool,
    uses_local: bool,
    styles: String,
    count: usize,
    /// Столбцы внутренней таблицы: заголовок и ячейки. Первый — всегда подписи
    /// категорий, пусть и пустые: LibreOffice не считает его данными.
    columns: Vec<(String, Vec<Cell>)>,
}

#[derive(Clone)]
enum Cell {
    Text(String),
    Number(Option<f64>),
}

/// Содержимое вложенного документа. Размер в пунктах.
pub fn write(chart: &Chart, size: (f64, f64), address: Address<'_>) -> String {
    write_for_sheet(chart, size, address).0
}

/// Возвращает также признак того, что Calc не сможет обновлять ссылки на
/// ячейки. Источник данных у него один на всю диаграмму, включая подписи.
pub fn write_for_sheet(
    chart: &Chart,
    (width, height): (f64, f64),
    address: Address<'_>,
) -> (String, bool) {
    let mut chart = chart.clone();
    // Палитры темы в ODF нет, а своя у каждой программы другая.
    chart.fix_colors();
    if chart.kind == ChartKind::Stock {
        swap(&mut chart.series);
    }
    let mut writer = Writer {
        address,
        has_formula: false,
        uses_local: false,
        styles: String::new(),
        count: 0,
        columns: Vec::new(),
    };
    let body = writer.chart(&chart, width, height);
    let table = writer.table();
    let content = format!(
        "<office:automatic-styles>{}</office:automatic-styles><office:body><office:chart>{body}{table}</chart:chart></office:chart></office:body>",
        writer.styles
    );
    (content, writer.has_formula && writer.uses_local)
}

fn class(chart: &Chart, kind: ChartKind) -> &'static str {
    match kind {
        ChartKind::Column | ChartKind::Bar => "bar",
        ChartKind::Pie if chart.hole > 0.0 => "ring",
        kind => {
            let known = KINDS.iter().find(|(_, own)| *own == kind);
            known.map_or("bar", |(name, _)| name)
        }
    }
}

fn labels(labels: Labels) -> String {
    let number = match (labels.value, labels.percent) {
        (true, true) => "value-and-percentage",
        (true, false) => "value",
        (false, true) => "percentage",
        _ => "none",
    };
    format!(
        " chart:data-label-number=\"{number}\" chart:data-label-text=\"{}\"",
        labels.category
    )
}

fn fill(color: Option<[u8; 3]>) -> String {
    match color {
        Some(color) => format!(
            " draw:stroke=\"none\" draw:fill=\"solid\" draw:fill-color=\"{}\"",
            hex(color)
        ),
        None => " draw:stroke=\"none\" draw:fill=\"none\"".to_owned(),
    }
}

fn column_name(mut index: usize) -> String {
    let mut name = String::new();
    loop {
        name.insert(0, char::from(b'A' + (index % 26) as u8));
        match index / 26 {
            0 => return name,
            rest => index = rest - 1,
        }
    }
}

impl Writer<'_> {
    /// Заводит стиль и возвращает атрибут со ссылкой на него.
    fn style(&mut self, chart: &str, graphic: &str, text: &str) -> String {
        self.count += 1;
        let name = format!("ch{}", self.count);
        self.styles += &format!("<style:style style:name=\"{name}\" style:family=\"chart\">");
        for (group, props) in [("chart", chart), ("graphic", graphic), ("text", text)] {
            if !props.is_empty() {
                self.styles += &format!("<style:{group}-properties{props}/>");
            }
        }
        self.styles += "</style:style>";
        format!(" chart:style-name=\"{name}\"")
    }

    fn title(&mut self, title: Option<&String>, size: u32, ink: &str) -> String {
        let Some(title) = title else {
            return String::new();
        };
        let style = self.style("", "", &format!("{ink} fo:font-size=\"{size}pt\""));
        format!(
            "<chart:title{style}><text:p>{}</text:p></chart:title>",
            escape_text(title)
        )
    }

    fn chart(&mut self, chart: &Chart, width: f64, height: f64) -> String {
        let ink = chart.ink.map(|color| attribute("fo:color", &hex(color)));
        let ink = ink.unwrap_or_default();
        let background = self.style("", &fill(chart.background), &ink);
        let mut output = self.title(chart.title.as_ref(), 13, &ink);
        if let Some(side) = chart.legend {
            let place = match side {
                Side::Right => "end",
                Side::Left => "start",
                Side::Top => "top",
                Side::Bottom => "bottom",
            };
            let style = self.style("", &fill(None), &format!("{ink} fo:font-size=\"10pt\""));
            output += &format!("<chart:legend chart:legend-position=\"{place}\"{style}/>");
        }
        let mut plot = labels(chart.labels);
        if chart.kind == ChartKind::Bar {
            plot += " chart:vertical=\"true\"";
        }
        plot += match chart.grouping {
            Grouping::Clustered => "",
            Grouping::Stacked => " chart:stacked=\"true\"",
            Grouping::Percent => " chart:percentage=\"true\" chart:stacked=\"true\"",
        };
        if chart.kind == ChartKind::Scatter {
            let has_lines = chart.series.iter().any(|series| series.trace.line);
            plot += &format!(" chart:lines=\"{has_lines}\"");
        }
        let plot = self.style(&plot, "", "");
        output += &format!("<chart:plot-area{plot}>");
        output += &self.axes(chart, &ink);
        for series in &chart.series {
            output += &self.series(chart, series);
        }
        let wall = self.style("", &fill(chart.field), "");
        // Без ссылки на родительскую книгу Calc заменит адреса диапазонов
        // ссылками на встроенную копию данных при первом же сохранении.
        let source = if self.has_formula && !self.uses_local {
            " xlink:href=\"..\" xlink:type=\"simple\""
        } else {
            ""
        };
        format!(
            "<chart:chart svg:width=\"{width:.2}pt\" svg:height=\"{height:.2}pt\"{source} chart:class=\"chart:{}\"{background}>{output}<chart:wall{wall}/></chart:plot-area>",
            class(chart, chart.kind)
        )
    }

    fn axes(&mut self, chart: &Chart, ink: &str) -> String {
        let mut output = String::new();
        let mut one = |writer: &mut Self,
                       axis: &AxisLook,
                       dimension: &str,
                       name: &str,
                       inner: &str| {
            let mut look = format!(
                " chart:display-label=\"{0}\" chart:visible=\"{0}\"",
                !axis.is_hidden
            );
            for (name, bound) in [("minimum", axis.low), ("maximum", axis.high)] {
                if let Some(bound) = bound {
                    look += &format!(" chart:{name}=\"{bound}\"");
                }
            }
            // Без этого LibreOffice ведёт круг против часовой стрелки.
            let turned = match chart.kind {
                ChartKind::Pie => "primary-y",
                ChartKind::Radar => "primary-x",
                _ => "",
            };
            if name == turned {
                look += " chart:reverse-direction=\"true\"";
            }
            if name == "primary-y" {
                look += &format!(
                    " chart:gap-width=\"{:.0}\" chart:overlap=\"{:.0}\"",
                    chart.gap * 100.0,
                    chart.overlap * 100.0
                );
            }
            let style = writer.style(&look, "", &format!("{ink} fo:font-size=\"10pt\""));
            output += &format!(
                "<chart:axis chart:dimension=\"{dimension}\" chart:name=\"{name}\"{style}>"
            );
            output += &writer.title(axis.title.as_ref(), 9, ink);
            output += inner;
            if axis.grid {
                let line = " draw:stroke=\"solid\" svg:stroke-width=\"0.75pt\" svg:stroke-color=\"#d9d9d9\"";
                let style = writer.style("", line, "");
                output += &format!("<chart:grid{style} chart:class=\"major\"/>");
            }
            output += "</chart:axis>";
        };
        let named = chart.series.iter().map(|series| &series.categories);
        let named = named
            .into_iter()
            .find(|own| !own.points.is_empty() || own.formula.is_some());
        let named = named.filter(|_| !chart.kind.is_numeric());
        let categories = named.map(|own| {
            let place = attribute("table:cell-range-address", &self.texts(own));
            format!("<chart:categories{place}/>")
        });
        let categories = categories.unwrap_or_else(|| {
            // Без подписей LibreOffice оставляет ось пустой, Office считает точки.
            let names = chart.categories().into_iter().map(Cell::Text);
            let names = names.filter(|_| !chart.kind.is_numeric()).collect();
            self.columns.push((String::new(), names));
            String::new()
        });
        one(self, &chart.across, "x", "primary-x", &categories);
        one(self, &chart.up, "y", "primary-y", "");
        if chart.series.iter().any(|series| series.is_secondary) {
            one(self, &chart.second, "y", "secondary-y", "");
        }
        output
    }

    fn series(&mut self, chart: &Chart, series: &Series) -> String {
        let kind = series
            .overlay
            .filter(|kind| kind.overlays(chart.kind))
            .unwrap_or(chart.kind);
        let mut look = series.labels.map(labels).unwrap_or_default();
        let color = series.color.map(hex);
        let is_drawn = matches!(
            kind,
            ChartKind::Line | ChartKind::Scatter | ChartKind::Radar
        );
        let mut graphic = match kind {
            ChartKind::Pie => " draw:stroke=\"none\"".to_owned(),
            _ => String::new(),
        };
        if is_drawn {
            look += match series.trace.marker {
                true => " chart:symbol-type=\"automatic\"",
                false => " chart:symbol-type=\"none\"",
            };
            if series.trace.smooth {
                look += " chart:interpolation=\"cubic-spline\"";
            }
            graphic = match series.trace.line {
                true => " draw:stroke=\"solid\" svg:stroke-width=\"2.25pt\"".to_owned(),
                false => " draw:stroke=\"none\"".to_owned(),
            };
        }
        if let Some(color) = &color {
            graphic += &format!(
                " draw:fill=\"solid\" draw:fill-color=\"{color}\" svg:stroke-color=\"{color}\""
            );
        }
        let style = self.style(&look, &graphic, "");
        let mut output = format!("<chart:series{style}");
        let name = self.name(&series.name);
        let title = series.title();
        let values = self.numbers(&title, &series.values);
        let mut domains = Vec::new();
        let place = match chart.kind {
            ChartKind::Bubble => {
                domains.push(values);
                domains.push(self.numbers("X", &series.positions));
                self.numbers("Size", &series.sizes)
            }
            ChartKind::Scatter => {
                domains.push(self.numbers("X", &series.positions));
                values
            }
            _ => values,
        };
        output += &attribute("chart:values-cell-range-address", &place);
        if let Some(name) = name {
            output += &attribute("chart:label-cell-address", &name);
        }
        output += &format!(" chart:class=\"chart:{}\"", class(chart, kind));
        if series.is_secondary {
            output += " chart:attached-axis=\"secondary-y\"";
        }
        output.push('>');
        for domain in domains {
            output += &format!(
                "<chart:domain{}/>",
                attribute("table:cell-range-address", &domain)
            );
        }
        output += &self.points(series);
        output + "</chart:series>"
    }

    /// Точки со своими цветами и промежутки между ними.
    fn points(&mut self, series: &Series) -> String {
        let mut output = String::new();
        let mut at = 0;
        let skip = |output: &mut String, count: usize| {
            if count > 0 {
                *output += &format!("<chart:data-point chart:repeated=\"{count}\"/>");
            }
        };
        for (index, color) in &series.colors {
            if *index >= series.values.points.len() {
                break;
            }
            skip(&mut output, index - at);
            let color = attribute("draw:fill-color", &hex(*color));
            let style = self.style("", &format!(" draw:fill=\"solid\"{color}"), "");
            output += &format!("<chart:data-point{style}/>");
            at = index + 1;
        }
        skip(&mut output, series.values.points.len().saturating_sub(at));
        output
    }

    fn link(&mut self, formula: Option<&String>) -> Option<String> {
        let known = formula.and_then(|formula| (self.address)(formula));
        self.has_formula |= formula.is_some();
        self.uses_local |= known.is_none();
        known
    }

    /// Адрес данных в документе, а без него — во внутренней таблице.
    fn place(&mut self, formula: Option<&String>, title: &str, cells: Vec<Cell>) -> String {
        let count = cells.len();
        self.columns.push((title.to_owned(), cells));
        self.link(formula).unwrap_or_else(|| {
            let column = column_name(self.columns.len() - 1);
            format!("{LOCAL}.${column}$2:.${column}${}", count.max(1) + 1)
        })
    }

    fn texts(&mut self, data: &DataRange<String>) -> String {
        let cells = data.points.iter().cloned().map(Cell::Text).collect();
        self.place(data.formula.as_ref(), "", cells)
    }

    fn numbers(&mut self, title: &str, data: &DataRange<Option<f64>>) -> String {
        let cells = data.points.iter().copied().map(Cell::Number).collect();
        self.place(data.formula.as_ref(), title, cells)
    }

    /// Имя ряда стоит в заголовке столбца, который сейчас будет добавлен.
    fn name(&mut self, data: &DataRange<String>) -> Option<String> {
        if data.points.is_empty() && data.formula.is_none() {
            return None;
        }
        self.link(data.formula.as_ref()).or_else(|| {
            let column = column_name(self.columns.len());
            (!data.points.is_empty()).then(|| format!("{LOCAL}.${column}$1"))
        })
    }

    fn table(&self) -> String {
        let text = |text: &str| {
            format!(
                "<table:table-cell office:value-type=\"string\"><text:p>{}</text:p></table:table-cell>",
                escape_text(text)
            )
        };
        let mut output = format!(
            "<table:table table:name=\"{LOCAL}\"><table:table-header-columns><table:table-column/></table:table-header-columns><table:table-columns><table:table-column table:number-columns-repeated=\"{}\"/></table:table-columns><table:table-header-rows><table:table-row>",
            self.columns.len().saturating_sub(1).max(1)
        );
        output += &self
            .columns
            .iter()
            .map(|(title, _)| text(title))
            .collect::<String>();
        output += "</table:table-row></table:table-header-rows><table:table-rows>";
        let count = self.columns.iter().map(|(_, cells)| cells.len()).max();
        for row in 0..count.unwrap_or(0) {
            output += "<table:table-row>";
            for (_, cells) in &self.columns {
                output += &match cells.get(row) {
                    Some(Cell::Text(own)) => text(own),
                    Some(Cell::Number(Some(number))) => format!(
                        "<table:table-cell office:value-type=\"float\" office:value=\"{number}\"><text:p>{number}</text:p></table:table-cell>"
                    ),
                    _ => "<table:table-cell/>".to_owned(),
                };
            }
            output += "</table:table-row>";
        }
        output + "</table:table-rows></table:table>"
    }
}

#[cfg(test)]
mod tests {
    use ro_codecs::Limits;
    use ro_odf::{Bundle, Family, OdfFile};

    use super::*;

    #[test]
    fn columns_are_named() {
        assert_eq!(column_name(0), "A");
        assert_eq!(column_name(27), "AB");
    }

    /// Без заголовочного столбца LibreOffice рисует пустые оси.
    #[test]
    fn libre_office_finds_data_and_direction() {
        let numbers = |points: [f64; 2]| DataRange {
            formula: None,
            points: points.map(Some).to_vec(),
        };
        let chart = |kind| Chart {
            kind,
            series: vec![Series {
                positions: numbers([1.0, 2.0]),
                values: numbers([3.0, 4.0]),
                ..Series::default()
            }],
            ..Chart::default()
        };
        for kind in [ChartKind::Column, ChartKind::Scatter] {
            let output = write(&chart(kind), (300.0, 200.0), &|_| None);
            assert!(output.contains(
                "<table:table-header-columns><table:table-column/></table:table-header-columns>"
            ));
            assert!(output.contains("values-cell-range-address=\"local-table.$"));
            assert!(!output.contains("local-table.$A$"), "{output}");
        }
        let is_clockwise = |kind| {
            let output = write(&chart(kind), (300.0, 200.0), &|_| None);
            output.contains("chart:reverse-direction=\"true\"")
        };
        assert!(is_clockwise(ChartKind::Pie) && is_clockwise(ChartKind::Radar));
        assert!(!is_clockwise(ChartKind::Column));
    }

    #[test]
    fn series_take_their_colors_from_the_theme() {
        let series = Series {
            values: DataRange {
                formula: None,
                points: vec![Some(1.0), Some(2.0)],
            },
            ..Series::default()
        };
        let mut chart = Chart {
            series: vec![series.clone(), series],
            accents: vec![[1, 2, 3], [4, 5, 6]],
            ..Chart::default()
        };
        let output = write(&chart, (300.0, 200.0), &|_| None);
        assert!(output.contains("#010203") && output.contains("#040506"));
        // У круга цвета темы достаются точкам.
        chart.kind = ChartKind::Pie;
        chart.series.pop();
        let output = write(&chart, (300.0, 200.0), &|_| None);
        assert!(output.contains("#010203") && output.contains("#040506"));
    }

    #[test]
    fn a_chart_survives() {
        let numbers = |points: [f64; 3]| DataRange {
            formula: None,
            points: points.map(Some).to_vec(),
        };
        let words = |points: &[&str]| DataRange {
            formula: None,
            points: points.iter().map(|own| (*own).to_owned()).collect(),
        };
        let chart = Chart {
            kind: ChartKind::Column,
            grouping: Grouping::Stacked,
            title: Some("Продажи".to_owned()),
            legend: Some(Side::Bottom),
            series: vec![
                Series {
                    name: words(&["Север"]),
                    categories: words(&["а", "б", "в"]),
                    values: numbers([1.0, 2.5, 3.0]),
                    color: Some([10, 20, 30]),
                    ..Series::default()
                },
                Series {
                    name: words(&["Юг"]),
                    values: numbers([4.0, 5.0, 6.0]),
                    overlay: Some(ChartKind::Line),
                    is_secondary: true,
                    ..Series::default()
                },
            ],
            ..Chart::default()
        };
        let mut bundle = Bundle::default();
        let address = bundle.chart(&write(&chart, (300.0, 200.0), &|_| None));
        let empty = "<office:body><office:spreadsheet/></office:body>";
        let bytes = bundle
            .finish(Family::Table, empty, "", &Default::default())
            .unwrap();
        let file = OdfFile::open(bytes, Limits::default()).unwrap();
        let (part, styles) = file.object(&address).unwrap();
        let again = crate::read(&part, &styles, &|_| None).unwrap();
        assert_eq!(again.title.as_deref(), Some("Продажи"));
        assert_eq!((again.kind, again.grouping), (chart.kind, chart.grouping));
        assert_eq!(again.legend, chart.legend);
        for (own, other) in again.series.iter().zip(&chart.series) {
            assert_eq!(own.title(), other.title());
            assert_eq!(own.values.points, other.values.points);
            assert_eq!(own.overlay, other.overlay);
            assert_eq!(own.is_secondary, other.is_secondary);
        }
        assert_eq!(again.series[0].categories.points, ["а", "б", "в"]);
        assert_eq!(again.series[0].color, Some([10, 20, 30]));
    }
}
