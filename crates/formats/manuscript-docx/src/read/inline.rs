//! Содержимое строк: текст, поля, ссылки, сноски и рисунки.

use std::sync::Arc;

use ro_codecs::xml::NodeId;
use ro_manuscript::{Align, Block, Break, LineBuilder, Piece, Revision, RevisionKind};
use ro_math_format::omml;
use ro_opc::{OpcError, ns};

use super::{Loss, Part, Reader};

impl Reader<'_> {
    pub(super) fn inline(
        &mut self,
        part: &Part,
        node: NodeId,
        revision: Option<&Revision>,
        line: &mut LineBuilder,
        aside: &mut Vec<Block>,
    ) -> Result<(), OpcError> {
        let tree = &part.tree;
        for child in tree.elements(node) {
            let name = tree.local_name(child);
            if tree.namespace(child) == ns::MATH {
                // Свойства формул текста не содержат.
                if let Some(equation) = name
                    .starts_with("oMath")
                    .then(|| omml::read(tree, child))
                    .flatten()
                {
                    let side = omml::alignment(tree, child);
                    let side = side.map(|side| match side {
                        omml::Side::Start => Align::Start,
                        omml::Side::Center => Align::Center,
                        omml::Side::End => Align::End,
                    });
                    line.piece(Piece::Equation(Arc::new(equation), side));
                } else if name.starts_with("oMath") {
                    let texts = tree.descendants_named(child, ns::MATH, "t");
                    let text: String = texts.map(|node| tree.text(node)).collect();
                    line.text(&text, &Default::default());
                    self.losses.insert(Loss::Math);
                }
                continue;
            }
            match name {
                "r" => self.run(part, child, revision, line, aside)?,
                "ins" | "moveTo" | "del" | "moveFrom" => {
                    let kind = match name {
                        "ins" | "moveTo" => RevisionKind::Inserted,
                        _ => RevisionKind::Deleted,
                    };
                    let revision = Revision {
                        kind,
                        author: part.attribute(child, "author").unwrap_or_default(),
                        date: part.attribute(child, "date").unwrap_or_default(),
                    };
                    self.inline(part, child, Some(&revision), line, aside)?;
                }
                "hyperlink" => {
                    let mut inner = LineBuilder::default();
                    self.inline(part, child, revision, &mut inner, aside)?;
                    let target = target(part, child);
                    line.nest(inner, |pieces| match target {
                        Some(target) => vec![Piece::Link(target, pieces)],
                        None => pieces,
                    });
                }
                "fldSimple" => {
                    line.begin();
                    line.code(&part.attribute(child, "instr").unwrap_or_default());
                    line.separate();
                    self.inline(part, child, revision, line, aside)?;
                    line.end();
                }
                "bookmarkStart" => {
                    if let Some(name) = part.attribute(child, "name") {
                        let id = part.attribute(child, "id").unwrap_or_default();
                        self.bookmarks.insert(id, name.clone());
                        line.piece(Piece::BookmarkStart(name));
                    }
                }
                "bookmarkEnd" => {
                    let id = part.attribute(child, "id").unwrap_or_default();
                    if let Some(name) = self.bookmarks.remove(&id) {
                        line.piece(Piece::BookmarkEnd(name));
                    }
                }
                "commentRangeStart" | "commentRangeEnd" => {
                    let id = part.attribute(child, "id").unwrap_or_default();
                    if let Some(index) = self.comments.get(&id) {
                        line.piece(match name {
                            "commentRangeStart" => Piece::CommentStart(*index),
                            _ => Piece::CommentEnd(*index),
                        });
                        self.ranged.insert(*index);
                    }
                }
                "AlternateContent" => {
                    if let Some(choice) = tree.elements(child).next() {
                        self.inline(part, choice, revision, line, aside)?;
                    }
                }
                "sdt" | "sdtContent" | "smartTag" | "customXml" | "dir" | "bdo" => {
                    self.inline(part, child, revision, line, aside)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn run(
        &mut self,
        part: &Part,
        node: NodeId,
        revision: Option<&Revision>,
        line: &mut LineBuilder,
        aside: &mut Vec<Block>,
    ) -> Result<(), OpcError> {
        let tree = &part.tree;
        let own = part.child(node, "rPr");
        let mut look = own.map(|own| self.text_look(part, own)).unwrap_or_default();
        look.revision = revision.cloned();
        for child in tree.elements(node) {
            match tree.local_name(child) {
                "t" | "delText" => line.text(&tree.text(child), &look),
                "tab" | "ptab" => line.text("\t", &look),
                "noBreakHyphen" => line.text("\u{2011}", &look),
                "softHyphen" => line.text("\u{AD}", &look),
                "cr" => line.piece(Piece::Break(Break::Line)),
                "br" => line.piece(Piece::Break(
                    match part.attribute(child, "type").as_deref() {
                        Some("page") => Break::Page,
                        Some("column") => Break::Column,
                        _ => Break::Line,
                    },
                )),
                "sym" => {
                    let code = part.attribute(child, "char").unwrap_or_default();
                    let symbol = u32::from_str_radix(code.trim(), 16).ok();
                    if let Some(symbol) = symbol.and_then(char::from_u32) {
                        let mut look = look.clone();
                        look.font = part.attribute(child, "font").or(look.font);
                        line.text(symbol.encode_utf8(&mut [0; 4]), &look);
                    }
                }
                "fldChar" => match part.attribute(child, "fldCharType").as_deref() {
                    Some("begin") => line.begin(),
                    Some("separate") => line.separate(),
                    Some("end") => line.end(),
                    _ => {}
                },
                "instrText" | "delInstrText" => line.code(&tree.text(child)),
                name @ ("footnoteReference" | "endnoteReference") => {
                    let id = part.attribute(child, "id").unwrap_or_default();
                    let key = (name == "endnoteReference", id);
                    if let Some(index) = self.notes.get(&key) {
                        let mut look = look.clone();
                        look.style = None;
                        line.piece(Piece::Note(*index, look));
                    }
                }
                "commentReference" => {
                    let id = part.attribute(child, "id").unwrap_or_default();
                    // Примечание к точке: начала и конца в файле нет.
                    if let Some(index) = self.comments.get(&id).copied()
                        && self.ranged.insert(index)
                    {
                        line.piece(Piece::CommentStart(index));
                        line.piece(Piece::CommentEnd(index));
                    }
                }
                "drawing" => self.drawing(part, child, line, aside)?,
                "pict" | "object" => self.legacy(part, child, line, aside)?,
                "AlternateContent" => {
                    let mut choices = tree.elements(child);
                    let choice = choices.next();
                    for inner in choice.into_iter().flat_map(|choice| tree.elements(choice)) {
                        match tree.local_name(inner) {
                            "drawing" => self.drawing(part, inner, line, aside)?,
                            "pict" | "object" => self.legacy(part, inner, line, aside)?,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// Адрес ссылки вместе с местом внутри него.
fn target(part: &Part, node: NodeId) -> Option<String> {
    let id = part.tree.attribute_ns(node, ns::REL, "id");
    let relation = id.and_then(|id| part.related.get(id.as_ref()));
    let mut target = relation.map(|one| one.target.clone()).unwrap_or_default();
    if let Some(place) = part.attribute(node, "anchor") {
        target = format!("{target}#{place}");
    }
    (!target.is_empty()).then_some(target)
}
