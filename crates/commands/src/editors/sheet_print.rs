//! Параметры печати листа для CLI и MCP.

use ro_calc::{SheetId, syntax::quote_sheet};
use ro_i18n::{Language, Phrase, tr};
use ro_sheets::{Paper, PrintScale, PrintSetup, SheetLine, Workbook};
use serde_json::{Value, json};

use super::message;
use crate::print::{Centering, Orientation, PageOrder, PrintEdit};
use crate::scratch::Scratch;
use crate::{Change, CommandError};

/// Как поле с записью меняет параметры. `None` — запись непонятна.
type Step = fn(PrintSetup, &str) -> Option<PrintSetup>;

const REPEAT: Phrase = Phrase::new(
    "repeat_rows записывают как 1:2, repeat_columns — как A:B",
    "repeat_rows looks like 1:2, repeat_columns looks like A:B",
);
const BREAKS: Phrase = Phrase::new(
    "row_breaks — номера строк через запятую, column_breaks — буквы столбцов",
    "row_breaks takes row numbers separated by commas, column_breaks takes column letters",
);

fn invalid(russian: &'static str, english: &'static str) -> CommandError {
    CommandError::invalid(&Phrase::new(russian, english))
}

pub(super) fn set(
    scratch: &mut Scratch<Workbook>,
    edit: &PrintEdit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let sheet = super::sheet_list::named(book, &edit.at)?;
    let known = book.layout(sheet).map(|layout| layout.print.clone());
    let known = known.unwrap_or_default();
    let changed = changed(&known, edit)?;
    let action = book.set_print(sheet, changed.clone());
    scratch.commit(action.map_err(|error| message(&error))?)?;
    let name = scratch.model().book.sheet(sheet);
    Ok(vec![Change {
        at: name.map_or_else(String::new, |sheet| quote_sheet(&sheet.name).to_string()),
        before: summary(&known, language),
        after: summary(&changed, language),
        ..Change::default()
    }])
}

fn changed(known: &PrintSetup, edit: &PrintEdit) -> Result<PrintSetup, CommandError> {
    let mut setup = known.clone();
    if let Some(name) = &edit.paper {
        let unknown = || {
            invalid(
                "paper принимает A3, A4, A5, A6, B4, B5, Letter, Legal, Executive и Tabloid",
                "paper takes A3, A4, A5, A6, B4, B5, Letter, Legal, Executive and Tabloid",
            )
        };
        setup.paper = Paper::named(name).ok_or_else(unknown)?.code;
    }
    if let Some(orientation) = edit.orientation {
        setup.is_landscape = orientation == Orientation::Landscape;
    }
    setup.scale = match (edit.scale, edit.fit_wide, edit.fit_tall) {
        (None, None, None) => setup.scale,
        (Some(percent), None, None) => PrintScale::Percent(percent),
        (None, wide, tall) => PrintScale::Fit {
            wide: wide.unwrap_or(0),
            tall: tall.unwrap_or(0),
        },
        _ => {
            return Err(invalid(
                "scale не сочетается с fit_wide и fit_tall",
                "scale does not go with fit_wide and fit_tall",
            ));
        }
    };
    let margins = [
        edit.margin_left,
        edit.margin_right,
        edit.margin_top,
        edit.margin_bottom,
        edit.header_distance,
        edit.footer_distance,
    ];
    for (own, points) in setup.margins.iter_mut().zip(margins) {
        if let Some(points) = points {
            *own = points / 72.0;
        }
    }
    if let Some(center) = edit.center {
        setup.is_centered = [
            matches!(center, Centering::Horizontal | Centering::Both),
            matches!(center, Centering::Vertical | Centering::Both),
        ];
    }
    setup.has_grid = edit.gridlines.unwrap_or(setup.has_grid);
    setup.has_headings = edit.headings.unwrap_or(setup.has_headings);
    if let Some(order) = edit.order {
        setup.goes_across = order == PageOrder::Across;
    }
    for (own, text) in [
        (&mut setup.header, &edit.header),
        (&mut setup.footer, &edit.footer),
    ] {
        if let Some(text) = text {
            own.clone_from(text);
        }
    }
    let steps = [
        (
            &edit.area,
            Phrase::new(
                "area — диапазоны этого листа через запятую, например A1:F40",
                "area takes ranges of this sheet separated by commas, for example A1:F40",
            ),
            PrintSetup::with_areas as Step,
        ),
        (&edit.repeat_rows, REPEAT, |own, text| {
            own.with_titles(SheetLine::Rows, text)
        }),
        (&edit.repeat_columns, REPEAT, |own, text| {
            own.with_titles(SheetLine::Columns, text)
        }),
        (&edit.row_breaks, BREAKS, |own, text| {
            own.with_breaks(SheetLine::Rows, text)
        }),
        (&edit.column_breaks, BREAKS, |own, text| {
            own.with_breaks(SheetLine::Columns, text)
        }),
    ];
    for (text, reason, step) in steps {
        if let Some(text) = text {
            setup = step(setup, text).ok_or_else(|| CommandError::invalid(&reason))?;
        }
    }
    Ok(setup)
}

fn paper(setup: &PrintSetup) -> String {
    let known = Paper::of(setup.paper);
    known.map_or_else(|| format!("#{}", setup.paper), |own| own.name.to_owned())
}

fn summary(setup: &PrintSetup, language: Language) -> String {
    let side = match setup.is_landscape {
        true => language.pick("альбомная", "landscape"),
        false => language.pick("книжная", "portrait"),
    };
    let scale = match setup.scale {
        PrintScale::Percent(percent) => format!("{percent} %"),
        PrintScale::Fit { wide, tall } => {
            let count = |count: u32| match count {
                0 => "∞".to_owned(),
                count => count.to_string(),
            };
            let (wide, tall) = (count(wide), count(tall));
            tr!(
                language,
                "страниц в ширину {wide}, в высоту {tall}",
                "pages wide {wide}, tall {tall}"
            )
        }
    };
    let area = match setup.areas.is_empty() {
        true => language.pick("весь лист", "the whole sheet").to_owned(),
        false => setup.area_text(),
    };
    format!("{}, {side}, {scale}, {area}", paper(setup))
}

/// Параметры для обзора книги. Обычные не перечисляются.
pub(super) fn details(book: &Workbook, sheet: SheetId) -> Option<Value> {
    let setup = &book.layout(sheet)?.print;
    let usual = PrintSetup::default();
    if *setup == usual {
        return None;
    }
    let mut output = json!({
        "paper": paper(setup),
        "orientation": if setup.is_landscape { "landscape" } else { "portrait" },
    });
    let mut put = |name: &str, value: Value| output[name] = value;
    match setup.scale {
        PrintScale::Percent(100) => {}
        PrintScale::Percent(percent) => put("scale", percent.into()),
        PrintScale::Fit { wide, tall } => {
            for (name, count) in [("fit_wide", wide), ("fit_tall", tall)] {
                if count > 0 {
                    put(name, count.into());
                }
            }
        }
    }
    let names = [
        "margin_left",
        "margin_right",
        "margin_top",
        "margin_bottom",
        "header_distance",
        "footer_distance",
    ];
    for ((name, own), usual) in names.iter().zip(setup.margins).zip(usual.margins) {
        if own != usual {
            put(name, ((own * 7200.0).round() / 100.0).into());
        }
    }
    match setup.is_centered {
        [false, false] => {}
        [true, false] => put("center", "horizontal".into()),
        [false, true] => put("center", "vertical".into()),
        [true, true] => put("center", "both".into()),
    }
    for (name, is_on) in [
        ("gridlines", setup.has_grid),
        ("headings", setup.has_headings),
    ] {
        if is_on {
            put(name, true.into());
        }
    }
    if setup.goes_across {
        put("order", "across".into());
    }
    let texts = [
        ("header", setup.header.clone()),
        ("footer", setup.footer.clone()),
        ("area", setup.area_text()),
        ("repeat_rows", setup.titles_text(SheetLine::Rows)),
        ("repeat_columns", setup.titles_text(SheetLine::Columns)),
        ("row_breaks", setup.breaks_text(SheetLine::Rows)),
        ("column_breaks", setup.breaks_text(SheetLine::Columns)),
    ];
    for (name, text) in texts {
        if !text.is_empty() {
            put(name, text.into());
        }
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omitted_settings_stay_and_empty_text_clears() {
        let edit = PrintEdit {
            area: Some("A1:F40, H:I".into()),
            fit_wide: Some(1),
            repeat_rows: Some("1".into()),
            row_breaks: Some("21,45".into()),
            ..PrintEdit::default()
        };
        let first = changed(&PrintSetup::default(), &edit).unwrap();
        assert_eq!(first.areas.len(), 2);
        assert_eq!(first.scale, PrintScale::Fit { wide: 1, tall: 0 });
        assert_eq!(first.title_rows, Some((0, 0)));
        assert_eq!(first.row_breaks, [20, 44].into());
        let clear = PrintEdit {
            area: Some(String::new()),
            ..PrintEdit::default()
        };
        let second = changed(&first, &clear).unwrap();
        assert!(second.areas.is_empty());
        assert_eq!(second.title_rows, first.title_rows);
        let wrong = PrintEdit {
            row_breaks: Some("B".into()),
            ..PrintEdit::default()
        };
        assert!(changed(&first, &wrong).is_err());
    }
}
