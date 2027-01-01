//! Рисунки и диаграммы.

use std::collections::BTreeMap;

use ro_calc::Cell;
use ro_codecs::{raster, xml::escape_text};
use ro_i18n::Phrase;
use ro_ledger::Sheet;
use ro_odf::attribute;
use ro_sheets::{ChartAnchor, Corner, Placement};

use super::Writer;
use super::look::size;
use crate::formula::address::{from_excel, sheet_text};

impl Writer<'_> {
    /// Объекты листа целиком и объекты внутри ячеек.
    pub(super) fn drawings(&mut self, sheet: &Sheet) -> (String, BTreeMap<Cell, String>) {
        let extras = &sheet.extras;
        if !extras.figures.is_empty() {
            self.notice(Phrase::new(
                "Фигуры и надписи не перенесены",
                "Shapes and text boxes were not carried over",
            ));
        }
        let mut fixed = String::new();
        let mut objects: BTreeMap<Cell, String> = BTreeMap::new();
        let mut put = |anchor: &ChartAnchor, placement: Placement, start: String, inner: &str| {
            let (ChartAnchor::Cells { from, .. } | ChartAnchor::Sized { from, .. }) = anchor;
            let place = place(sheet, anchor, placement);
            let frame = format!("<draw:frame{start}{place}>{inner}</draw:frame>");
            match placement {
                Placement::Fixed => fixed += &frame,
                _ => objects.entry(from.cell).or_default().push_str(&frame),
            }
        };
        for picture in &extras.pictures {
            let Some(data) = &picture.data else {
                self.notice(Phrase::new(
                    "Часть рисунков не перенесена: их данных нет в книге",
                    "Some pictures were not carried over: the workbook has no data for them",
                ));
                continue;
            };
            if picture.rotation != 0 {
                self.notice(Phrase::new(
                    "Рисунки записаны без поворота",
                    "Pictures are written without rotation",
                ));
            }
            let extension = picture.resource.rsplit('.').next().unwrap_or_default();
            let extension = match extension {
                "jpg" => "jpeg",
                known => known,
            };
            let address = self.bundle.picture(&data.0, extension);
            let mut look = String::from(" draw:stroke=\"none\" draw:fill=\"none\"");
            if picture.crop != [0; 4]
                && let Some((width, height)) = raster::pixels(&data.0)
            {
                let share = |share: i32, whole: u32| {
                    // Точка — три четверти пункта.
                    size(f64::from(share) / 100_000.0 * f64::from(whole) * 0.75)
                };
                let [left, top, right, bottom] = picture.crop;
                look += &format!(
                    " fo:clip=\"rect({}, {}, {}, {})\"",
                    share(top, height),
                    share(right, width),
                    share(bottom, height),
                    share(left, width)
                );
            }
            let mirror = match picture.flips {
                (true, true) => "horizontal vertical",
                (true, false) => "horizontal",
                (false, true) => "vertical",
                (false, false) => "none",
            };
            look += &format!(" style:mirror=\"{mirror}\"");
            let body = format!("><style:graphic-properties{look}/>");
            let style = self.style("gr", "graphic", &body);
            let start = format!(
                "{}{}",
                attribute("draw:style-name", &style),
                attribute("draw:name", &picture.name)
            );
            let mut inner = format!(
                "<draw:image{} xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>",
                attribute("xlink:href", &address)
            );
            if !picture.description.is_empty() {
                inner += &format!("<svg:desc>{}</svg:desc>", escape_text(&picture.description));
            }
            put(&picture.anchor, picture.placement, start, &inner);
        }
        for object in &extras.charts {
            let size = sheet.size(&object.anchor);
            let address = |text: &str| from_excel(text);
            let (content, is_static) = ro_odf_chart::write_for_sheet(&object.chart, size, &address);
            if is_static {
                self.notice(Phrase::new(
                    "Часть диаграмм в Calc будет показывать сохранённые значения без обновления по ячейкам",
                    "Some charts in Calc will show saved values without updating from cells",
                ));
            }
            let address = self.bundle.chart(&content);
            let inner = format!(
                "<draw:object{} xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>",
                attribute("xlink:href", &address)
            );
            // Рамка без стиля у LibreOffice залита голубым.
            let body = "><style:graphic-properties draw:stroke=\"none\" draw:fill=\"none\"/>";
            let style = self.style("gr", "graphic", body);
            let start = format!(
                "{}{}",
                attribute("draw:style-name", &style),
                attribute("draw:name", &object.name)
            );
            put(&object.anchor, object.placement, start, &inner);
        }
        (fixed, objects)
    }
}

/// Место и размер рамки.
fn place(sheet: &Sheet, anchor: &ChartAnchor, placement: Placement) -> String {
    let (ChartAnchor::Cells { from, .. } | ChartAnchor::Sized { from, .. }) = anchor;
    let (x, y) = match placement {
        Placement::Fixed => sheet.point(from),
        // Внутри ячейки отступ считается от её угла.
        _ => (from.x, from.y),
    };
    let (width, height) = sheet.size(anchor);
    let mut output = format!(
        " svg:x=\"{}\" svg:y=\"{}\" svg:width=\"{}\" svg:height=\"{}\"",
        size(x),
        size(y),
        size(width),
        size(height)
    );
    // Дальний угол заставляет объект растягиваться вместе с ячейками.
    if let ChartAnchor::Cells { to, .. } = anchor
        && placement == Placement::MoveAndSize
    {
        let Corner { cell, x, y } = to;
        output += &attribute(
            "table:end-cell-address",
            &format!("{}.{cell}", sheet_text(&sheet.name)),
        );
        output += &format!(" table:end-x=\"{}\" table:end-y=\"{}\"", size(*x), size(*y));
    }
    output
}
