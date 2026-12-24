//! Проверяем по ячейкам, а не только по длине кэша. Внешние ссылки не открываем.
use crate::ChartBookError;
use ro_calc::{Cell, CellKey, Environment, Value};
use ro_charts::{Chart, DataRange};
use ro_codecs::Limits;
use ro_sheets::Workbook;
use ro_xlsx::XlsxFile;

pub(crate) fn matches_book(chart: &Chart, book: &Workbook) -> Result<(), ChartBookError> {
    let home = CellKey::new(
        book.first_sheet().ok_or(ChartBookError::Broken)?,
        Cell::default(),
    );
    let keys = |formula: &str| book.source_cells(formula, home);
    let text = |data: &DataRange<String>| {
        let Some(formula) = &data.formula else {
            return true;
        };
        let Some(cells) = keys(formula) else {
            return false;
        };
        cells.len() == data.points.len()
            && cells
                .into_iter()
                .zip(&data.points)
                .all(|(key, label)| book.source_label(key) == *label)
    };
    let numbers = |data: &DataRange<Option<f64>>| {
        let Some(formula) = &data.formula else {
            return true;
        };
        let Some(cells) = keys(formula) else {
            return false;
        };
        cells.len() == data.points.len()
            && cells.into_iter().zip(&data.points).all(|(key, expected)| {
                let value = match book.book.value(key) {
                    Value::Number(n) => Some(n),
                    Value::Bool(v) => Some(f64::from(u8::from(v))),
                    _ => None,
                };
                value == *expected
            })
    };
    for series in &chart.series {
        if !(text(&series.name)
            && text(&series.categories)
            && numbers(&series.values)
            && numbers(&series.positions)
            && numbers(&series.sizes))
        {
            return Err(ChartBookError::Mismatch);
        }
    }
    Ok(())
}

pub(crate) fn written(
    wanted: &Chart,
    shown: &Chart,
    bytes: std::sync::Arc<[u8]>,
) -> Result<(), ChartBookError> {
    let same = wanted.series.len() == shown.series.len()
        && wanted.series.iter().zip(&shown.series).all(|(a, b)| {
            a.name == b.name
                && a.categories == b.categories
                && a.values == b.values
                && a.positions == b.positions
                && a.sizes == b.sizes
        });
    if !same {
        return Err(ChartBookError::Mismatch);
    }
    let (_, book) = XlsxFile::open(bytes, Limits::default(), Environment::default())?;
    matches_book(shown, &book)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SeriesIn, create, edit};
    use ro_charts::{ChartChange, DataCell::*};
    use ro_shapes::Theme;
    #[test]
    fn data_edit_checks_each_series_and_reopened_workbook() {
        let theme = Theme::default();
        let change = ChartChange::default();
        let mut table = vec![
            vec![Blank, Text("План".into()), Text("Факт".into())],
            vec![Text("Май".into()), Number(12.), Number(3.)],
            vec![Text("Июнь".into()), Number(7.), Blank],
        ];
        let (chart, source) =
            create(&table, Some(SeriesIn::Columns), &change, &theme, 1100).unwrap();
        table[0][2] = Text("Итог".into());
        table[1][0] = Text("Апрель".into());
        table[2][2] = Number(42.);
        let (new, file) = edit((&chart, &source), &change, Some((&table, None)), &theme).unwrap();
        assert_eq!(new.table(), table);
        let bytes = file.workbook.as_ref().unwrap().1.clone();
        let (_, book) = XlsxFile::open(bytes, Limits::default(), Environment::default()).unwrap();
        let home = book.first_sheet().unwrap();
        assert_eq!(
            book.book.value(CellKey::new(home, Cell::new(2, 2))),
            Value::Number(42.)
        );
        for n in 0..3 {
            let mut stale = new.clone();
            let series = &mut stale.series[1];
            match n {
                0 => series.values.points[1] = Some(41.),
                1 => series.name.points[0] = "Факт".into(),
                _ => series.categories.points[0] = "Май".into(),
            }
            assert!(matches!(
                edit((&stale, &file), &change, Some((&table, None)), &theme),
                Err(ChartBookError::Mismatch)
            ));
        }
        let (rows, _) = edit(
            (&new, &file),
            &change,
            Some((&table, Some(SeriesIn::Rows))),
            &theme,
        )
        .unwrap();
        assert_eq!(rows.series[0].title(), "Апрель");
        assert_eq!(rows.series[1].values.points, [Some(7.), Some(42.)]);
    }
}

#[cfg(test)]
#[test]
fn adding_a_workbook_keeps_color_relationship_and_appearance() {
    use ro_charts::{ChartAppearance, ChartChange, ChartSource, DataCell::*};
    use ro_drawing::{Palette, chart};
    use ro_shapes::Theme;
    let theme = Theme::default();
    let change = ChartChange::default();
    let table = vec![
        vec![Blank, Text("A".into())],
        vec![Text("B".into()), Number(12.)],
    ];
    let (mut original, _) = crate::create(&table, None, &change, &theme, 1100).unwrap();
    original.series[0].color = None;
    original.series[0].accent = Some(1);
    let source=ChartSource{
        content:chart::create(&original,None,None).into_bytes().into(),
        workbook:None,style:None,
        colors:Some(ChartAppearance{
            relation:"http://schemas.microsoft.com/office/2011/relationships/chartColorStyle".into(),
            id:"rId1".into(),
            content:br#"<cs:colorStyle xmlns:cs="http://schemas.microsoft.com/office/drawing/2012/chartStyle" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" meth="cycle"><a:srgbClr val="FF0000"/><a:srgbClr val="123456"/></cs:colorStyle>"#.as_slice().into()
        })
    };
    chart::apply_appearance(
        &mut original,
        &source,
        &Palette::of(&theme),
        &Limits::default(),
    );
    let mut next = table;
    next[1][1] = Number(42.);
    let (shown, saved) =
        crate::edit((&original, &source), &change, Some((&next, None)), &theme).unwrap();
    assert_eq!(shown.table(), next);
    assert_eq!(shown.series[0].accent, Some(1));
    assert_eq!(shown.series_color(0), [18, 52, 86]);
    assert_eq!(saved.colors, source.colors);
    assert_eq!(saved.workbook.as_ref().unwrap().0, "rId2");
}
