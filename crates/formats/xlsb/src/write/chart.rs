//! Лист диаграммы.

use ro_codecs::bytes::Put;
use ro_codecs::xml::XmlTree;

use crate::color::Color;
use crate::record::{PutFields, put};
use crate::write::sheet::put_drawings;
use crate::xml::Element;
use crate::{ids, page, protection};

pub fn data(tree: &XmlTree) -> Vec<u8> {
    let sheet = Element::root(tree);
    let mut output = Vec::new();
    put(&mut output, ids::BEGIN_SHEET, &[]);
    let node = sheet.child("sheetPr");
    let mut data = Vec::new();
    data.put_u16(u16::from(
        node.is_none_or(|node| node.flag("published", true)),
    ));
    let color = node.and_then(|node| node.child("tabColor"));
    Color::put_required(color.and_then(Color::of), &mut data);
    let name = node.and_then(|node| node.attribute("codeName"));
    data.put_string(&name.unwrap_or_default());
    put(&mut output, ids::CHART_SHEET_PROPERTIES, &data);
    put(&mut output, ids::BEGIN_CHART_VIEWS, &[]);
    let list = sheet.child("sheetViews");
    for view in list.into_iter().flat_map(|list| list.all("sheetView")) {
        let mut data = Vec::new();
        data.put_u16(u16::from(view.flag("tabSelected", false)));
        let fits = view.flag("zoomToFit", false);
        let scale = view.number("zoomScale").unwrap_or(100);
        data.put_u32(if fits { 0 } else { scale });
        data.put_u32(view.number("workbookViewId").unwrap_or(0));
        put(&mut output, ids::BEGIN_CHART_VIEW, &data);
        put(&mut output, ids::END_CHART_VIEW, &[]);
    }
    put(&mut output, ids::END_CHART_VIEWS, &[]);
    protection::put_chart(sheet, &mut output);
    page::put_margins(sheet, &mut output);
    page::put_chart_setup(sheet, &mut output);
    page::put_header(sheet, &mut output);
    put_drawings(sheet, &mut output);
    put(&mut output, ids::END_SHEET, &[]);
    output
}
