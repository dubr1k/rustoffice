//! Лист диаграммы.

use ro_codecs::bytes::Bytes;

use crate::color::Color;
use crate::lost::{Loss, Lost};
use crate::read::sheet::Source;
use crate::record::{Fields, Records};
use crate::xml::{Tag, close, root};
use crate::{XlsbError, ids, page, protection};

pub fn read(
    part: &str,
    data: &[u8],
    source: &Source,
    lost: &mut Lost,
) -> Result<String, XlsbError> {
    // Записи идут в том же порядке, что и элементы разметки.
    let mut output = root("chartsheet");
    let mut hash = None;
    for record in Records::open(part, data)? {
        let input = record.data;
        let piece = match record.id {
            ids::CHART_SHEET_PROPERTIES => properties(input).unwrap_or_default(),
            ids::BEGIN_CHART_VIEWS => "<sheetViews>".to_owned(),
            ids::BEGIN_CHART_VIEW => view(input).unwrap_or_default(),
            ids::END_CHART_VIEWS => "</sheetViews>".to_owned(),
            ids::CHART_SHEET_PROTECTION_ISO => {
                hash = protection::read_chart_hash(input);
                continue;
            }
            ids::CHART_SHEET_PROTECTION => {
                protection::read_chart(input, hash.take()).unwrap_or_default()
            }
            ids::BEGIN_CHART_CUSTOM_VIEWS => {
                lost.add(Loss::CustomView);
                continue;
            }
            ids::MARGINS => page::read_margins(input).unwrap_or_default(),
            ids::CHART_SHEET_PAGE => {
                page::read_chart_setup(input, |id| source.keeps(id)).unwrap_or_default()
            }
            ids::BEGIN_HEADER => page::read_header(input).unwrap_or_default(),
            ids::DRAWING => source.link("drawing", input),
            ids::LEGACY_DRAWING => source.link("legacyDrawing", input),
            ids::LEGACY_HEADER_DRAWING => source.link("legacyDrawingHF", input),
            ids::BACKGROUND => source.link("picture", input),
            _ => continue,
        };
        output.push_str(&piece);
    }
    close("chartsheet", &mut output);
    Ok(output)
}

fn properties(mut input: Bytes) -> Option<String> {
    let is_published = input.u16()? & 1 != 0;
    let color = Color::read(&mut input)?;
    let name = input.string()?;
    let mut content = String::new();
    if let Some(color) = color.filter(|color| !color.is_auto()) {
        color.write("tabColor", &mut content);
    }
    let mut output = String::new();
    Tag::new("sheetPr")
        .off("published", is_published)
        .maybe_text("codeName", (!name.is_empty()).then_some(name.as_str()))
        .around(&content, &mut output);
    Some(output)
}

fn view(mut input: Bytes) -> Option<String> {
    let is_selected = input.u16()? & 1 != 0;
    let scale = input.u32()?;
    let book = input.u32()?;
    let mut output = String::new();
    Tag::new("sheetView")
        .on("tabSelected", is_selected)
        .maybe("zoomScale", (scale != 0).then_some(scale))
        .on("zoomToFit", scale == 0)
        .with("workbookViewId", book)
        .empty(&mut output);
    Some(output)
}
