//! Блоки: абзацы, таблицы и обёртки вокруг них.

use ro_codecs::xml::NodeId;
use ro_manuscript::{
    Block, LineBuilder, MAX_DEPTH, Manuscript, NO_LIST, Paragraph, ParagraphLook, Piece, Section,
    TextLook,
};
use ro_opc::OpcError;

use super::{Part, Reader};

/// Уже прочитанные блоки и разделы.
#[derive(Default)]
struct Flow {
    blocks: Vec<Block>,
    sections: Vec<Section>,
    line: LineBuilder,
    /// Место последнего абзаца с промежутком «авто» после него и признак
    /// списка.
    auto: Option<(usize, bool)>,
}

impl Flow {
    /// Соседние промежутки «авто» сливаются в один, а в списке их нет.
    fn join(&mut self, paragraph: &mut Paragraph, autos: [bool; 2], is_list: bool) {
        let last = self.blocks.len().checked_sub(1);
        let known = self.auto.take().filter(|(at, _)| Some(*at) == last);
        if autos[0]
            && let Some((at, was_list)) = known
        {
            paragraph.look.before = Some(0);
            if was_list
                && is_list
                && let Block::Paragraph(last) = &mut self.blocks[at]
            {
                last.look.after = Some(0);
            }
        }
        if autos[1] {
            self.auto = Some((self.blocks.len(), is_list));
        }
    }
}

impl Reader<'_> {
    pub(super) fn document(
        &mut self,
        part: &Part,
        body: NodeId,
        manuscript: &mut Manuscript,
    ) -> Result<(), OpcError> {
        let mut flow = Flow::default();
        self.flow(part, body, &mut flow)?;
        if let Some(node) = part.child(body, "sectPr") {
            let last = self.section(part, node, flow.blocks.len())?;
            flow.sections.push(last);
        }
        manuscript.blocks = flow.blocks;
        manuscript.sections = flow.sections;
        Ok(())
    }

    /// Содержимое ячейки, колонтитула, сноски или надписи.
    pub(super) fn blocks(&mut self, part: &Part, node: NodeId) -> Result<Vec<Block>, OpcError> {
        if self.depth >= MAX_DEPTH {
            return Ok(Vec::new());
        }
        self.depth += 1;
        let mut flow = Flow::default();
        let result = self.flow(part, node, &mut flow);
        self.depth -= 1;
        result.map(|()| flow.blocks)
    }

    fn flow(&mut self, part: &Part, node: NodeId, flow: &mut Flow) -> Result<(), OpcError> {
        for child in part.tree.elements(node) {
            match part.tree.local_name(child) {
                "p" => self.paragraph(part, child, flow)?,
                "tbl" => {
                    let table = self.table(part, child)?;
                    flow.blocks.push(Block::Table(table));
                }
                "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo" => {
                    self.flow(part, child, flow)?;
                }
                "AlternateContent" => {
                    if let Some(choice) = part.tree.elements(child).next() {
                        self.flow(part, choice, flow)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn paragraph(&mut self, part: &Part, node: NodeId, flow: &mut Flow) -> Result<(), OpcError> {
        let own = part.child(node, "pPr");
        let mut paragraph = Paragraph::default();
        if let Some(own) = own {
            paragraph.style = part.value(own, "pStyle");
            paragraph.look = self.paragraph_look(part, own);
            if let Some(mark) = part.child(own, "rPr") {
                paragraph.mark = self.text_look(part, mark);
            }
        }
        let mut aside = Vec::new();
        let mut line = std::mem::take(&mut flow.line);
        self.inline(part, node, None, &mut line, &mut aside)?;
        let (pieces, next) = line.finish();
        paragraph.pieces = pieces;
        flow.line = next;
        let known = self.autos.get(&paragraph.style);
        let known = known.copied().unwrap_or_default();
        let direct = own.map(|own| super::look::autos(part, own));
        let direct = direct.unwrap_or_default();
        let autos = std::array::from_fn(|side| direct[side].or(known[side]) == Some(true));
        let list = paragraph.look.list.or_else(|| {
            let known = self.looks.get(&paragraph.style)?;
            known.list
        });
        flow.join(
            &mut paragraph,
            autos,
            list.is_some_and(|own| own.0 != NO_LIST),
        );
        flow.blocks.push(Block::Paragraph(paragraph));
        flow.blocks.append(&mut aside);
        if let Some(node) = own.and_then(|own| part.child(own, "sectPr")) {
            let section = self.section(part, node, flow.blocks.len())?;
            flow.sections.push(section);
        }
        Ok(())
    }

    /// Подкладывает оформление из стиля таблицы под прямое. Стиль абзаца
    /// важнее стиля таблицы, а общие настройки документа — нет.
    pub(super) fn underlay(&self, blocks: &mut [Block], text: &TextLook, look: &ParagraphLook) {
        for block in blocks {
            let Block::Paragraph(paragraph) = block else {
                continue;
            };
            let known = self.looks.get(&paragraph.style);
            let known = known.cloned().unwrap_or_default();
            let own = &mut paragraph.look;
            own.align = own.align.or(look.align.filter(|_| known.align.is_none()));
            own.before = own
                .before
                .or(look.before.filter(|_| known.before.is_none()));
            own.after = own.after.or(look.after.filter(|_| known.after.is_none()));
            own.leading = own
                .leading
                .or(look.leading.filter(|_| known.leading.is_none()));
            if !text.is_empty() {
                paragraph.mark = paragraph.mark.over(text);
                under(&mut paragraph.pieces, text);
            }
        }
    }
}

fn under(pieces: &mut [Piece], base: &TextLook) {
    for piece in pieces {
        match piece {
            Piece::Text(_, look) => *look = look.over(base),
            Piece::Field(_, inner) | Piece::Link(_, inner) => under(inner, base),
            _ => {}
        }
    }
}
