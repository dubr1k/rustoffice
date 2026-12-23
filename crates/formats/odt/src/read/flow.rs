//! Абзацы, списки и разделы текста.

use ro_codecs::xml::NodeId;
use ro_i18n::Phrase;
use ro_manuscript::{Block, MAX_DEPTH, NO_LIST, Paragraph, ParagraphLook, TextLook};

use super::inline::Strand;
use super::lists::Item;
use super::{Place, Reader, look};

impl Reader<'_> {
    /// Содержимое элемента: абзацы, списки, таблицы и вложенные разделы.
    pub(super) fn flow(&mut self, place: Place<'_>, node: NodeId, blocks: &mut Vec<Block>) {
        if place.depth > MAX_DEPTH {
            return;
        }
        for child in place.part.elements(node) {
            match place.part.name(child) {
                ("text", "p" | "h") => self.paragraph(place, child, None, blocks),
                ("text", "list") => self.list(place, child, None, blocks),
                ("text", "numbered-paragraph") => {
                    self.flow(place.inside(), child, blocks);
                }
                ("table", "table") => {
                    if place.is_top {
                        self.turn_for(place, child, "table", blocks.len());
                    }
                    self.table(place.inside(), child, blocks);
                }
                ("text", "section") => self.columns(place, child, blocks),
                (
                    "text",
                    "table-of-content" | "illustration-index" | "table-index" | "object-index"
                    | "user-index" | "alphabetical-index" | "bibliography",
                ) => {
                    if let Some(body) = place.part.child(child, "text:index-body") {
                        self.flow(place, body, blocks);
                    }
                    self.notice(Phrase::new(
                        "Оглавления и указатели стали обычным текстом",
                        "Tables of contents and indexes became plain text",
                    ));
                }
                ("text", "index-title") => self.flow(place, child, blocks),
                ("text", "change-start") => {
                    let id = place.part.attribute(child, "text:change-id");
                    self.begin_change(&id.unwrap_or_default());
                }
                ("text", "change-end") => self.revision = None,
                ("draw", _) => {
                    let mut strand = Strand::default();
                    self.shape(place, child, &mut strand);
                    let floats = std::mem::take(&mut strand.paragraph);
                    if !floats.is_empty() {
                        blocks.push(Block::Paragraph(floats));
                    }
                    blocks.append(&mut strand.after);
                }
                ("office", "forms") if place.part.elements(child).next().is_some() => {
                    self.notice(Phrase::new(
                        "Поля форм не перенесены",
                        "Form controls were not carried over",
                    ));
                }
                _ => {}
            }
        }
    }

    pub(super) fn paragraph(
        &mut self,
        place: Place<'_>,
        node: NodeId,
        item: Option<Item>,
        blocks: &mut Vec<Block>,
    ) {
        let part = place.part;
        let name = part.attribute(node, "text:style-name").unwrap_or_default();
        if place.is_top {
            self.turn_for(place, node, "paragraph", blocks.len());
        }
        let sheet = &self.file.styles;
        let style = sheet.find(place.scope, "paragraph", &name);
        let mut paragraph = Paragraph::default();
        let mut text = TextLook::default();
        let mut ends_page = false;
        match style {
            Some(style) if style.is_automatic => {
                text = look::text(sheet, style);
                paragraph.look = look::paragraph(sheet, style);
                let parent = style.parent.as_deref();
                paragraph.style = parent.and_then(|parent| self.style("paragraph", parent));
            }
            Some(style) => paragraph.style = self.style("paragraph", &style.name),
            None => {}
        }
        for style in sheet.lineage(place.scope, "paragraph", &name) {
            if let Some(kind) = style.get("paragraph", "fo:break-after") {
                ends_page = kind == "page";
                break;
            }
        }
        if part.is(node, "text:h") {
            let level = part.number(node, "text:outline-level").unwrap_or(1);
            let level = level.clamp(1, 9) as u8 - 1;
            if self.output.heading(&paragraph) != Some(level + 1) {
                paragraph.look.outline = Some(level);
            }
            if item.is_none() && !part.flag(node, "text:is-list-header") {
                paragraph.look.list = self.outline.map(|list| (list, level));
            }
        }
        match item {
            Some(item) if item.has_marker => paragraph.look.list = Some((item.list, item.level)),
            Some(item) => self.indent(item, &mut paragraph.look),
            None => {}
        }
        if std::mem::replace(&mut self.breaks_after, ends_page) {
            paragraph.look.page_break = Some(true);
        }
        let mut strand = Strand {
            paragraph,
            ..Strand::default()
        };
        self.inline(place, node, &text, &mut strand);
        let mut paragraph = strand.paragraph;
        paragraph.mark = text;
        paragraph.mark.revision = self.revision.clone();
        blocks.push(Block::Paragraph(paragraph));
        blocks.append(&mut strand.after);
    }

    /// Абзац пункта без своего номера стоит вровень с текстом пункта.
    fn indent(&self, item: Item, look: &mut ParagraphLook) {
        let level = self.output.lists.get(item.list);
        let level = level.and_then(|list| list.levels.get(usize::from(item.level)));
        if let Some(level) = level {
            look.start = look.start.or(Some(level.start_indent));
            look.first = look.first.or(Some(0));
        }
        look.list = Some((NO_LIST, 0));
    }
}
