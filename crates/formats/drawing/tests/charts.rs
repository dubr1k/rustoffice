//! Запись диаграмм: новая читается такой же, правка не трогает остальное.

use ro_charts::{
    Chart, ChartChange, ChartKind, DataRange, Grouping, Labels, Scheme, Series, SeriesChange, Side,
};
use ro_codecs::Limits;
use ro_codecs::xml::XmlTree;
use ro_drawing::{Palette, chart};

fn read(bytes: &[u8]) -> Chart {
    let tree = XmlTree::parse("chart", bytes, &Limits::default()).unwrap();
    chart::read(&tree, &Palette::default()).unwrap()
}

fn sample() -> Chart {
    let series = |column: &str, name: &str, values: [f64; 3]| Series {
        name: DataRange {
            formula: Some(format!("Sheet1!${column}$1")),
            points: vec![name.into()],
        },
        categories: DataRange {
            formula: Some("Sheet1!$A$2:$A$4".into()),
            points: ["Янв", "Фев", "Мар"].map(String::from).to_vec(),
        },
        values: DataRange {
            formula: Some(format!("Sheet1!${column}$2:${column}$4")),
            points: values.map(Some).to_vec(),
        },
        ..Series::default()
    };
    let mut chart = Chart {
        title: Some("Итоги & планы".into()),
        legend: Some(Side::Bottom),
        series: vec![
            series("B", "План", [1.0, 2.0, 3.0]),
            series("C", "Факт", [2.0, 1.0, 4.0]),
        ],
        ..Chart::default()
    };
    chart.fix_colors();
    chart
}

/// Номера рядов появляются только при чтении из файла.
fn plain(mut chart: Chart) -> Chart {
    chart
        .series
        .iter_mut()
        .for_each(|own| (own.origin, own.accent) = (None, None));
    chart
}

#[test]
fn every_new_kind_is_read_back() {
    for kind in ChartKind::ALL
        .into_iter()
        .filter(|kind| *kind != ChartKind::Stock)
    {
        let change = ChartChange {
            kind: Some(kind),
            up_title: kind.has_axes().then(|| "Рубли".into()),
            labels: Some(Labels {
                value: true,
                ..Labels::default()
            }),
            ..ChartChange::default()
        };
        let wanted = sample().changed(&change).unwrap();
        let text = chart::create(&wanted, None, None);
        assert_eq!(plain(read(text.as_bytes())), wanted, "{kind:?}");
    }
}

#[test]
fn update_keeps_what_the_model_does_not_describe() {
    let trend = "<c:trendline><c:trendlineType val=\"linear\"/></c:trendline>";
    let text =
        chart::create(&sample(), None, None).replacen("<c:cat>", &format!("{trend}<c:cat>"), 1);
    let old = read(text.as_bytes());
    let change = ChartChange {
        title: Some("Новое".into()),
        grouping: Some(Grouping::Stacked),
        scheme: Some(Scheme::Shades(1)),
        legend: Some(None),
        low: Some(Some(-5.0)),
        ..ChartChange::default()
    };
    let wanted = old.changed(&change).unwrap();
    let limits = Limits::default();
    let palette = Palette::default();
    let output = chart::update(text.as_bytes(), &palette, &wanted, &limits).unwrap();
    assert_eq!(plain(read(&output)), plain(wanted.clone()));
    assert!(String::from_utf8(output.clone()).unwrap().contains(trend));
    // Ряд поверх столбцов на второй оси.
    let line = ChartChange {
        series: vec![SeriesChange {
            index: 1,
            kind: Some(ChartKind::Line),
            is_secondary: Some(true),
            ..SeriesChange::default()
        }],
        ..ChartChange::default()
    };
    let wanted = read(&output).changed(&line).unwrap();
    let output = chart::update(&output, &palette, &wanted, &limits).unwrap();
    let new = read(&output);
    assert_eq!(new.kind_of(1), ChartKind::Line);
    assert!(new.series[1].is_secondary && !new.series[0].is_secondary);
    assert_eq!(new.up.low, Some(-5.0));
}

/// Office красит ряд по его номеру `c:idx`, а не по месту среди рядов.
#[test]
fn number_of_a_series_chooses_its_color_and_survives_a_change() {
    let palette = Palette::default();
    let mut source = sample();
    source.series.iter_mut().for_each(|own| own.color = None);
    let text = chart::create(&source, None, None)
        .replacen("<c:idx val=\"0\"/>", "<c:idx val=\"7\"/>", 1)
        .replacen("<c:idx val=\"1\"/>", "<c:idx val=\"0\"/>", 1);
    let old = read(text.as_bytes());
    let colors = [0, 1].map(|index| source.series_color(index));
    assert_eq!(old.series_color(1), colors[0]);
    assert!(!colors.contains(&old.series_color(0)));
    let change = ChartChange {
        title: Some("Новое".into()),
        ..ChartChange::default()
    };
    let wanted = old.changed(&change).unwrap();
    let limits = Limits::default();
    let output = chart::update(text.as_bytes(), &palette, &wanted, &limits).unwrap();
    let new = read(&output);
    assert_eq!(new.title.as_deref(), Some("Новое"));
    assert_eq!(new.series, old.series);
}
