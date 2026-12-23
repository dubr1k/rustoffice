//! Нынешние обсуждения PowerPoint: ответы внутри примечания, отметка о решении
//! и привязка к фигуре.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_opc::ns;
use ro_slides::{Comment, Remark, ShapeId, Slide, free_section_id};

use super::authors::Authors;
use super::{append, by_source};
use crate::read::comments::{nodes, replies};
use crate::read::number;
use crate::read::shapes::shape_nodes;
use ro_drawing::children::Children;

/// Порядок внутри `cm`. Привязка бывает одной из первых.
const ORDER: &[&str] = &[
    "sldMkLst",
    "sldLayoutMkLst",
    "sldMasterMkLst",
    "deMkLst",
    "txBodyMkLst",
    "txMkLst",
    "tcMkLst",
    "trMkLst",
    "gridColMkLst",
    "unknownAnchor",
    "pos",
    "replyLst",
    "txBody",
    "extLst",
];
const SLIDE_MARK: &str = "http://schemas.microsoft.com/office/powerpoint/2013/main/command";
const SHAPE_MARK: &str = "http://schemas.microsoft.com/office/drawing/2013/main/command";

struct Writer<'a> {
    /// Префикс элементов части.
    p: String,
    /// XML слайда, на фигуры которого ссылаются примечания.
    page: &'a XmlTree,
    slide: &'a Slide,
    authors: &'a mut Authors,
    /// Занятые идентификаторы.
    taken: Vec<String>,
}

pub(super) fn update(
    tree: &XmlTree,
    page: &XmlTree,
    slide: &Slide,
    origin: &[Comment],
    authors: &mut Authors,
    patch: &mut Patch,
) {
    let all = tree.descendants(tree.root());
    let mut writer = Writer {
        p: tree.prefix(tree.root()).to_owned(),
        page,
        slide,
        authors,
        taken: all
            .filter(|node| matches!(tree.local_name(*node), "cm" | "reply"))
            .filter_map(|node| Some(tree.attribute(node, "id")?.into_owned()))
            .collect(),
    };
    for (old, node) in origin.iter().zip(nodes(tree, false)) {
        match by_source(&slide.comments, old.thread.remark.source) {
            Some(new) if new != old => writer.change(tree, node, old, new, patch),
            Some(_) => {}
            None => patch.delete(tree.span(node)),
        }
    }
    let new = slide.comments.iter();
    let added: String = new
        .filter(|comment| comment.thread.remark.source.is_none())
        .map(|comment| writer.comment(comment))
        .collect();
    if !added.is_empty() {
        append(tree, tree.root(), &added, patch);
    }
}

impl Writer<'_> {
    fn change(
        &mut self,
        tree: &XmlTree,
        node: NodeId,
        old: &Comment,
        new: &Comment,
        patch: &mut Patch,
    ) {
        if new.thread.is_resolved != old.thread.is_resolved {
            let status = if new.thread.is_resolved {
                "resolved"
            } else {
                "active"
            };
            patch.set_attribute(tree, node, "status", Some(status));
        }
        let mut children = Children::new(tree, node, ORDER);
        if new.thread.remark.text != old.thread.remark.text {
            children.set(&["txBody"], self.body(&new.thread.remark.text));
        }
        let known = replies(tree, node);
        for (old, node) in old.thread.replies.iter().zip(&known) {
            let mut replies = new.thread.replies.iter();
            match replies.find(|reply| reply.source == old.source) {
                Some(reply) if reply.text != old.text => {
                    let mut children = Children::new(tree, *node, ORDER);
                    children.set(&["txBody"], self.body(&reply.text));
                    children.write(patch);
                }
                Some(_) => {}
                None => patch.delete(tree.span(*node)),
            }
        }
        let new = new
            .thread
            .replies
            .iter()
            .filter(|reply| reply.source.is_none());
        let added: String = new
            .map(|reply| self.remark(reply, "reply", "", ""))
            .collect();
        if !added.is_empty() {
            let mut all = tree.elements(node);
            match all.find(|node| tree.local_name(*node) == "replyLst") {
                Some(list) => append(tree, list, &added, patch),
                None => {
                    let p = &self.p;
                    let list = format!("<{p}replyLst>{added}</{p}replyLst>");
                    children.set(&["replyLst"], list);
                }
            }
        }
        children.write(patch);
    }

    fn comment(&mut self, comment: &Comment) -> String {
        let mut inside = self.anchor(comment.anchor(self.slide).map(|shape| shape.id));
        let p = self.p.clone();
        if let Some((x, y)) = comment.at {
            inside.push_str(&format!("<{p}pos x=\"{x}\" y=\"{y}\"/>"));
        }
        if !comment.thread.replies.is_empty() {
            let all = comment.thread.replies.iter();
            let all: String = all
                .map(|reply| self.remark(reply, "reply", "", ""))
                .collect();
            inside.push_str(&format!("<{p}replyLst>{all}</{p}replyLst>"));
        }
        let status = if comment.thread.is_resolved {
            " status=\"resolved\""
        } else {
            ""
        };
        self.remark(&comment.thread.remark, "cm", status, &inside)
    }

    fn remark(&mut self, remark: &Remark, tag: &str, status: &str, inside: &str) -> String {
        let taken: Vec<&str> = self.taken.iter().map(String::as_str).collect();
        let seed = format!(
            "{}/{}/{}",
            self.slide.id, remark.signature.created, remark.text
        );
        let id = free_section_id(&seed, &taken);
        self.taken.push(id.clone());
        let author = self.authors.id(&remark.signature.author);
        let created = escape_attribute(&remark.signature.created);
        let (p, body) = (&self.p, self.body(&remark.text));
        format!(
            "<{p}{tag} id=\"{id}\" authorId=\"{author}\"{status} created=\"{created}\">{inside}{body}</{p}{tag}>"
        )
    }

    fn body(&self, text: &str) -> String {
        let p = &self.p;
        let line = |line: &str| match line {
            "" => "<a:p/>".to_owned(),
            line => format!(
                "<a:p><a:r><a:rPr/><a:t>{}</a:t></a:r></a:p>",
                escape_text(line)
            ),
        };
        let lines: String = text.split('\n').map(line).collect();
        format!(
            "<{p}txBody xmlns:a=\"{}\"><a:bodyPr/><a:lstStyle/>{lines}</{p}txBody>",
            ns::DRAWING
        )
    }

    /// Привязка к слайду или к фигуре верхнего уровня.
    fn anchor(&self, shape: Option<ShapeId>) -> String {
        let own = |list: NodeId, name: &str| {
            let mut all = self.page.descendants(list);
            let node = all.find(|node| self.page.local_name(*node) == "creationId")?;
            Some(self.page.attribute(node, name)?.into_owned())
        };
        // Метка слайда лежит в расширениях `cSld`, метки фигур туда не входят.
        let common = self.page.child(self.page.root(), ns::SLIDE, "cSld");
        let common = common.and_then(|node| self.page.child(node, ns::SLIDE, "extLst"));
        let creation = common.and_then(|list| own(list, "val"));
        let creation = creation.map(|id| format!(" cId=\"{}\"", escape_attribute(&id)));
        let slide = format!(
            "<pc:docMk/><pc:sldMk{} sldId=\"{}\"/>",
            creation.unwrap_or_default(),
            self.slide.id.0
        );
        let mark = shape.and_then(|shape| {
            let (kind, node) = self.find(shape)?;
            let id = own(node, "id").map(|id| format!(" creationId=\"{}\"", escape_attribute(&id)));
            let id = id.unwrap_or_default();
            Some(format!("<ac:{kind} id=\"{}\"{id}/>", shape.0))
        });
        match mark {
            Some(mark) => format!(
                "<ac:deMkLst xmlns:ac=\"{SHAPE_MARK}\" xmlns:pc=\"{SLIDE_MARK}\">{slide}{mark}</ac:deMkLst>"
            ),
            None => format!("<pc:sldMkLst xmlns:pc=\"{SLIDE_MARK}\">{slide}</pc:sldMkLst>"),
        }
    }

    /// Вид ссылки и узел `cNvPr` фигуры слайда.
    fn find(&self, shape: ShapeId) -> Option<(&'static str, NodeId)> {
        shape_nodes(self.page).into_iter().find_map(|node| {
            // Содержимое для разных версий начинается с нужной фигуры.
            let mut inside = std::iter::once(node).chain(self.page.descendants(node));
            let own = inside.find(|node| self.page.local_name(*node) == "cNvPr")?;
            (number(self.page, own, "id") == Some(shape.0)).then_some(())?;
            let holder = self.page.parent(self.page.parent(own)?)?;
            let kind = match self.page.local_name(holder) {
                "sp" => "spMk",
                "grpSp" => "grpSpMk",
                "pic" => "picMk",
                "cxnSp" => "cxnSpMk",
                "graphicFrame" => "graphicFrameMk",
                _ => return None,
            };
            Some((kind, own))
        })
    }
}
