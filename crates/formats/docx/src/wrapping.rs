//! Меняем только оболочку рисунка. Привязки, место которых модель не передаёт,
//! остаются без изменений.
use crate::DocxError;
use ro_codecs::{
    Patch,
    xml::{NodeId, XmlTree, escape_attribute},
};
use ro_writer::{Base, Float, ImageWrap, Shift};
use std::ops::Range;

const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const SQUARE: &str = r#"<wp:wrapSquare wrapText="bothSides"/>"#;
const NONE: &str = "<wp:wrapNone/>";
/// Привязка чуть выше или ниже начала абзаца показывается у самого начала.
const NEAR: i64 = 76_200;

/// Начало оболочки, обтекание и закрывающий тег.
pub(crate) fn tags(mode: ImageWrap) -> (String, &'static str, &'static str) {
    let (positions, layer, is_behind, around) = match mode {
        ImageWrap::Inline => return ("<wp:inline>".into(), "", "</wp:inline>"),
        ImageWrap::Free(float) => (
            across(float.across) + &down(float.down),
            float.layer,
            float.is_behind,
            NONE,
        ),
        // 6 пунктов от текста. Вертикальная координата отсчитывается от абзаца.
        beside => (side(beside) + &down(Default::default()), 0, false, SQUARE),
    };
    let (behind, overlap) = (u8::from(is_behind), u8::from(around == NONE));
    let start = format!(
        r#"<wp:anchor distT="0" distB="0" distL="76200" distR="76200" simplePos="0" relativeHeight="{layer}" behindDoc="{behind}" locked="0" layoutInCell="1" allowOverlap="{overlap}"><wp:simplePos x="0" y="0"/>{positions}"#
    );
    (start, around, "</wp:anchor>")
}

fn side(mode: ImageWrap) -> String {
    let shift = match mode {
        ImageWrap::Right => Shift::End,
        _ => Shift::Start,
    };
    across((Base::Text, shift))
}

fn across((base, shift): (Base, Shift)) -> String {
    let from = match base {
        Base::Page => "page",
        Base::Margin => "margin",
        Base::Text => "column",
    };
    let place = placed(shift, ["left", "right"]);
    format!(r#"<wp:positionH relativeFrom="{from}">{place}</wp:positionH>"#)
}

fn down((base, shift): (Base, Shift)) -> String {
    let from = match base {
        Base::Page => "page",
        Base::Margin => "margin",
        Base::Text => "paragraph",
    };
    let place = placed(shift, ["top", "bottom"]);
    format!(r#"<wp:positionV relativeFrom="{from}">{place}</wp:positionV>"#)
}

fn placed(shift: Shift, [start, end]: [&str; 2]) -> String {
    let align = match shift {
        Shift::At(offset) => return format!("<wp:posOffset>{offset}</wp:posOffset>"),
        Shift::Start => start,
        Shift::Center => "center",
        Shift::End => end,
    };
    format!("<wp:align>{align}</wp:align>")
}

/// Части оболочки, которые меняет правка.
struct Frame {
    mode: ImageWrap,
    holder: NodeId,
    /// От начала оболочки до размера рисунка.
    head: Range<usize>,
    /// Конец размера вместе с запасом под эффекты.
    end: usize,
    /// Место по горизонтали и по вертикали.
    places: Option<(NodeId, NodeId)>,
    wrap: Option<NodeId>,
}

pub(crate) fn placement(tree: &XmlTree, drawing: NodeId) -> Option<ImageWrap> {
    frame(tree, drawing).map(|frame| frame.mode)
}

fn frame(tree: &XmlTree, drawing: NodeId) -> Option<Frame> {
    let holder = tree.elements(drawing).next()?;
    // Новые части оболочки пишутся с обычным префиксом.
    if tree.namespace(holder) != WP || !tree.qualified_name(holder).starts_with("wp:") {
        return None;
    }
    let mut parts = tree.elements(holder).peekable();
    let mut next = |name: &str| parts.next_if(|node| tree.is(*node, WP, name));
    let mut frame = Frame {
        mode: ImageWrap::Inline,
        holder,
        head: tree.open_tag(holder),
        end: 0,
        places: None,
        wrap: None,
    };
    let is_anchor = match tree.local_name(holder) {
        "inline" => false,
        "anchor" => true,
        _ => return None,
    };
    if is_anchor {
        next("simplePos")?;
        let places = (next("positionH")?, next("positionV")?);
        frame.places = Some(places);
        frame.head = tree.span(holder).start..tree.span(places.1).end;
    }
    let extent = next("extent")?;
    let effect = next("effectExtent");
    frame.end = tree.span(effect.unwrap_or(extent)).end;
    if let Some(places) = frame.places {
        let wrap = ["wrapNone", "wrapSquare", "wrapTight", "wrapThrough"];
        let wrap = wrap.into_iter().find_map(&mut next)?;
        frame.wrap = Some(wrap);
        frame.mode = anchored(tree, holder, places, wrap)?;
    }
    Some(frame)
}

/// Положение рисунка с привязкой. `None` — модель его не передаёт.
fn anchored(
    tree: &XmlTree,
    holder: NodeId,
    (horizontal, vertical): (NodeId, NodeId),
    wrap: NodeId,
) -> Option<ImageWrap> {
    let is_on = |name: &str| {
        let value = tree.attribute(holder, name);
        value.is_some_and(|value| crate::read::is_on(Some(&value)))
    };
    if is_on("simplePos") {
        return None;
    }
    if tree.local_name(wrap) == "wrapNone" {
        let layer = tree.attribute(holder, "relativeHeight");
        return Some(ImageWrap::Free(Float {
            across: spot(tree, horizontal)?,
            down: spot(tree, vertical)?,
            is_behind: is_on("behindDoc"),
            layer: layer.and_then(|layer| layer.parse().ok()).unwrap_or(0),
        }));
    }
    if is_on("behindDoc") || !starts_at_paragraph(tree, vertical) {
        return None;
    }
    edge(tree, horizontal)
}

/// Место свободного объекта по одной из сторон.
fn spot(tree: &XmlTree, position: NodeId) -> Option<(Base, Shift)> {
    let base = match &*tree.attribute(position, "relativeFrom")? {
        "page" => Base::Page,
        "margin" => Base::Margin,
        "column" | "character" | "paragraph" | "line" => Base::Text,
        _ => return None,
    };
    let Some(align) = tree.child(position, WP, "align") else {
        return Some((base, Shift::At(offset(tree, position)?)));
    };
    let shift = match tree.text(align).trim() {
        "left" | "top" | "inside" => Shift::Start,
        "center" => Shift::Center,
        "right" | "bottom" | "outside" => Shift::End,
        _ => return None,
    };
    Some((base, shift))
}

/// Край колонки, у которого стоит рисунок.
fn edge(tree: &XmlTree, position: NodeId) -> Option<ImageWrap> {
    let from = tree.attribute(position, "relativeFrom")?;
    if !matches!(&*from, "column" | "margin") {
        return None;
    }
    if let Some(align) = tree.child(position, WP, "align") {
        return match tree.text(align).trim() {
            "left" => Some(ImageWrap::Left),
            "right" => Some(ImageWrap::Right),
            _ => None,
        };
    }
    (offset(tree, position)?.abs() <= NEAR).then_some(ImageWrap::Left)
}

fn starts_at_paragraph(tree: &XmlTree, position: NodeId) -> bool {
    let from = tree.attribute(position, "relativeFrom");
    let is_own = matches!(from.as_deref(), Some("paragraph" | "line"));
    is_own && offset(tree, position).is_some_and(|offset| offset.abs() <= NEAR)
}

fn offset(tree: &XmlTree, position: NodeId) -> Option<i64> {
    let offset = tree.child(position, WP, "posOffset")?;
    tree.text(offset).trim().parse().ok()
}

/// Объявления пространств имён из заменяемого тега.
fn declarations(tree: &XmlTree, holder: NodeId) -> String {
    let tag = &tree.source()[tree.open_tag(holder)];
    let known = tree.declared(holder).into_iter();
    let known = known.filter_map(|(prefix, uri)| {
        let name = match prefix {
            "" => "xmlns".to_owned(),
            prefix => format!("xmlns:{prefix}"),
        };
        // Объявления внешних элементов остаются на своих местах.
        let is_own = tag.contains(&format!(" {name}="));
        is_own.then(|| format!(" {name}=\"{}\"", escape_attribute(uri)))
    });
    known.collect()
}

pub(crate) fn patch(
    tree: &XmlTree,
    drawing: NodeId,
    mode: ImageWrap,
    patch: &mut Patch,
) -> Result<(), DocxError> {
    let refuse = || {
        DocxError::Unsupported(ro_i18n::Phrase::new(
            "Защищённое расположение рисунка",
            "Protected picture placement",
        ))
    };
    let frame = frame(tree, drawing).ok_or_else(refuse)?;
    if frame.mode == mode {
        return Ok(());
    }
    let holder = frame.holder;
    if let Some((horizontal, vertical)) = frame.places {
        match (frame.mode, mode) {
            // Другой край меняет только горизонтальное место.
            (ImageWrap::Left | ImageWrap::Right, ImageWrap::Left | ImageWrap::Right) => {
                patch.replace(tree.span(horizontal), side(mode));
                return Ok(());
            }
            (ImageWrap::Free(old), ImageWrap::Free(new)) => {
                if old.across != new.across {
                    patch.replace(tree.span(horizontal), across(new.across));
                }
                if old.down != new.down {
                    patch.replace(tree.span(vertical), down(new.down));
                }
                if old.is_behind != new.is_behind {
                    let value = if new.is_behind { "1" } else { "0" };
                    patch.set_attribute(tree, holder, "behindDoc", Some(value));
                }
                if old.layer != new.layer {
                    let layer = new.layer.to_string();
                    patch.set_attribute(tree, holder, "relativeHeight", Some(&layer));
                }
                return Ok(());
            }
            _ => {}
        }
    }
    let (begin, around, end) = tags(mode);
    let known = declarations(tree, holder);
    // Имя открывающего тега заканчивается первым пробелом или скобкой.
    let name = begin.find([' ', '>']).unwrap_or(begin.len());
    let begin = format!("{}{known}{}", &begin[..name], &begin[name..]);
    patch.replace(frame.head, begin);
    match frame.wrap {
        Some(wrap) => patch.replace(tree.span(wrap), around),
        None => patch.insert(frame.end, around),
    }
    patch.replace(
        tree.inner(holder).ok_or_else(refuse)?.end..tree.span(holder).end,
        end,
    );
    Ok(())
}
