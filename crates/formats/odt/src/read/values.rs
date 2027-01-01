//! Сохранённые значения ячеек Writer. Формулы из ODT не выполняются.

use ro_codecs::xml::NodeId;
use ro_i18n::Phrase;
use ro_manuscript::{Block, Paragraph, TextLook};
use ro_odf::Part;

use super::Reader;

impl Reader<'_> {
    pub(super) fn saved_value(&mut self, part: &Part, node: NodeId, blocks: &mut Vec<Block>) {
        if part.attribute(node, "table:formula").is_some() {
            self.notice(Phrase::new(
                "Формулы таблиц ODT не перенесены. В ячейках остаются результаты из файла, без сохранённого результата ячейка пуста",
                "ODT table formulas were omitted. Cells retain the saved results and stay empty if none were stored",
            ));
        }
        // У явного абзаца, даже пустого, приоритет над внутренним значением.
        if !blocks.is_empty() {
            return;
        }
        let key = match part.attribute(node, "office:value-type").as_deref() {
            Some("float" | "percentage" | "currency") => "office:value",
            Some("date") => "office:date-value",
            Some("time") => "office:time-value",
            Some("boolean") => "office:boolean-value",
            Some("string") | None => "office:string-value",
            _ => return,
        };
        let Some(value) = part.attribute(node, key).filter(|text| !text.is_empty()) else {
            return;
        };
        self.notice(Phrase::new(
            "Ячейки без текста заполнены сохранёнными значениями без форматирования",
            "Cell values without display text were copied as plain text in their stored form",
        ));
        let mut paragraph = Paragraph::default();
        paragraph.push(&value, &TextLook::default());
        blocks.push(Block::Paragraph(paragraph));
    }
}
