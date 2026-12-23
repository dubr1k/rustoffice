//! Запись примечаний слайда. Меняются только затронутые обсуждения, остальной
//! XML части остаётся прежним.

mod authors;
mod modern;
mod old;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_slides::{Comment, Slide};

use super::parts::Parts;
use crate::PptxError;
use crate::read::comments::{self as read, MODERN, THREAD};
use authors::Authors;
use ro_drawing::children::Children;

/// Расширение слайда со ссылкой на примечания.
const LINK: &str = "{6950BFC3-D8DA-4A85-94F7-54DA5524770B}";

/// Записывает обсуждения слайда. `origin` — то, что уже лежит в его части.
pub(super) fn write(
    parts: &mut Parts<'_>,
    main: &str,
    part: &str,
    slide: &Slide,
    origin: &[Comment],
    is_old: bool,
) -> Result<(), PptxError> {
    if slide.comments == origin {
        return Ok(());
    }
    let relationships = parts.package.relationships(part)?;
    let known = read::part(&parts.package, &relationships);
    // Часть слайда важнее общего вида: смешанный файл остаётся как был.
    let (name, is_old) = match known {
        Some(known) => known,
        None => (create(parts, part, slide, is_old)?, is_old),
    };
    let mut authors = Authors::open(parts, main, is_old)?;
    let tree = parts.package.xml(&name)?;
    let mut patch = Patch::new();
    match is_old {
        true => old::update(&tree, slide, origin, &mut authors, &mut patch),
        false => {
            let page = parts.package.xml(part)?;
            modern::update(&tree, &page, slide, origin, &mut authors, &mut patch);
        }
    }
    parts.package.patch(&name, patch)?;
    authors.finish(parts)
}

/// Пустая часть примечаний, связанная со слайдом.
fn create(
    parts: &mut Parts<'_>,
    part: &str,
    slide: &Slide,
    is_old: bool,
) -> Result<String, PptxError> {
    const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    if is_old {
        let body = format!("{HEAD}<p:cmLst xmlns:p=\"{}\"/>", ns::SLIDE);
        let name = parts.add("ppt/comments/comment", "presentationml.comments", body)?;
        parts.relate(part, "comments", &name)?;
        return Ok(name);
    }
    let name = parts.free(
        &format!("ppt/comments/modernComment_{:X}_", slide.id.0),
        "xml",
    );
    let body = format!("{HEAD}<p188:cmLst xmlns:p188=\"{THREAD}\"/>");
    let kind = "application/vnd.ms-powerpoint.comments+xml";
    parts.package.add_part(&name, kind, body.into_bytes())?;
    let id = parts.relate(part, MODERN, &name)?;
    let tree = parts.package.xml(part)?;
    let root = tree.root();
    let p = tree.prefix(root).to_owned();
    let link = format!(
        "<{p}ext uri=\"{LINK}\"><p188:commentRel xmlns:p188=\"{THREAD}\" xmlns:r=\"{}\" r:id=\"{id}\"/></{p}ext>",
        ns::REL
    );
    let mut patch = Patch::new();
    match tree.child(root, ns::SLIDE, "extLst") {
        Some(list) => append(&tree, list, &link, &mut patch),
        None => {
            let list = format!("<{p}extLst>{link}</{p}extLst>");
            append(&tree, root, &list, &mut patch);
        }
    }
    parts.package.patch(part, patch)?;
    Ok(name)
}

/// Дописывает XML последним внутри элемента.
fn append(tree: &XmlTree, parent: NodeId, xml: &str, patch: &mut Patch) {
    let mut children = Children::new(tree, parent, &[]);
    children.set(&[], xml.to_owned());
    children.write(patch);
}

/// Обсуждение модели, которое пришло из этого места файла.
fn by_source(comments: &[Comment], source: Option<usize>) -> Option<&Comment> {
    let mut known = comments.iter();
    known.find(|comment| source.is_some() && comment.thread.remark.source == source)
}
