//! Высота строк с переносом текста, если она не задана в книге.

use std::collections::HashMap;

use egui::{Color32, Ui};
use ro_calc::{CellKey, SheetId};
use ro_grid::Axis;
use ro_sheets::Workbook;
use ro_view_kit::Kit;

use crate::grid::{PADDING, glyphs, indent, layout};

/// Больше ячеек после каждой правки не измеряем: набор стал бы заметно
/// медленнее. Остальные строки остаются обычной высоты.
const MAX_CELLS: usize = 2000;

pub(crate) fn heights(
    ui: &Ui,
    kit: &mut Kit,
    book: &Workbook,
    sheet: SheetId,
    columns: &Axis,
    scale: f32,
) -> HashMap<u32, f64> {
    let mut output: HashMap<u32, f64> = HashMap::new();
    let Some(known) = book.layout(sheet) else {
        return output;
    };
    let wrapped = known.styles.iter().filter(|(cell, style)| {
        let format = book.formats.get(style.0 as usize);
        format.is_some_and(|format| format.wrap)
            && !known.heights.contains_key(&cell.row)
            // Excel тоже не подбирает высоту по объединённым ячейкам.
            && known.merged_at(**cell).is_none()
    });
    let filled = wrapped.filter(|(cell, _)| {
        let value = book.book.value(CellKey::new(sheet, **cell));
        !value.is_blank()
    });
    for (cell, _) in filled.take(MAX_CELLS) {
        let key = CellKey::new(sheet, *cell);
        let shown = book.shown(key, kit.language);
        let edge = 2.0 * PADDING + indent(book.format(key), scale);
        let width = columns.size(cell.column) as f32 - edge;
        if shown.is_number || width <= 0.0 {
            continue;
        }
        let glyphs = glyphs(ui, kit, book.format(key), Color32::BLACK, scale);
        let galley = layout(ui, &shown.text, &glyphs, width.max(1.0));
        let height = f64::from(galley.size().y + 2.0).ceil();
        let known = output.entry(cell.row).or_insert(0.0);
        *known = known.max(height);
    }
    output
}
