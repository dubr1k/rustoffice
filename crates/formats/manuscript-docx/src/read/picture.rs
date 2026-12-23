//! Рисунки и надписи из DrawingML и VML.

use ro_codecs::xml::NodeId;
use ro_manuscript::{Block, LineBuilder, Picture, Piece, Place, Wrap};
use ro_opc::{OpcError, ns};

use super::{Loss, Part, Reader};

const VML: &str = "urn:schemas-microsoft-com:vml";
const EMU: f64 = 635.0;

impl Reader<'_> {
    /// Рисунок `w:drawing`. Текст надписей складывается отдельно.
    pub(super) fn drawing(
        &mut self,
        part: &Part,
        node: NodeId,
        line: &mut LineBuilder,
        aside: &mut Vec<Block>,
    ) -> Result<(), OpcError> {
        let tree = &part.tree;
        let local = |name: &'static str| {
            let mut all = tree.descendants(node);
            all.find(move |node| tree.local_name(*node) == name)
        };
        let blips = tree.descendants_named(node, ns::DRAWING, "blip");
        let extent = local("extent");
        let length = |name: &str| {
            let value = tree.attribute(extent?, name)?.parse::<f64>().ok()?;
            Some((value / EMU).round() as i32)
        };
        let mut found = 0;
        for blip in blips {
            let Some(id) = tree.attribute_ns(blip, ns::REL, "embed") else {
                continue;
            };
            let Some(mut picture) = self.image(part, &id) else {
                continue;
            };
            found += 1;
            // Размер рамки относится ко всему рисунку, а не к части группы.
            if found == 1 {
                picture.width = length("cx").unwrap_or(picture.width);
                picture.height = length("cy").unwrap_or(picture.height);
                picture.place = place(part, node);
                let properties = local("docPr");
                let text = properties.and_then(|node| tree.attribute(node, "descr"));
                picture.description = text.unwrap_or_default().into_owned();
            }
            let fill = tree.parent(blip);
            let crop = fill.and_then(|fill| tree.child(fill, ns::DRAWING, "srcRect"));
            if let Some(crop) = crop {
                picture.crop = ["l", "t", "r", "b"].map(|name| {
                    let value = tree.attribute(crop, name);
                    let value = value.and_then(|value| value.parse::<i32>().ok());
                    value.unwrap_or_default().clamp(-100_000, 100_000) / 100
                });
            }
            line.piece(Piece::Picture(picture));
        }
        if local("chart").is_some() {
            self.losses.insert(Loss::Chart);
        } else if found == 0 || local("wsp").is_some() {
            self.losses.insert(Loss::Shape);
        }
        self.boxes(part, node, aside)
    }

    /// Рисунок старого Word: `w:pict` и `w:object`.
    pub(super) fn legacy(
        &mut self,
        part: &Part,
        node: NodeId,
        line: &mut LineBuilder,
        aside: &mut Vec<Block>,
    ) -> Result<(), OpcError> {
        let tree = &part.tree;
        let mut found = false;
        for image in tree.descendants_named(node, VML, "imagedata") {
            let id = tree.attribute_ns(image, ns::REL, "id");
            let Some(mut picture) = id.and_then(|id| self.image(part, &id)) else {
                continue;
            };
            let style = tree
                .parent(image)
                .and_then(|shape| tree.attribute(shape, "style"));
            let style = style.unwrap_or_default();
            picture.width = side(&style, "width").unwrap_or(picture.width);
            picture.height = side(&style, "height").unwrap_or(picture.height);
            line.piece(Piece::Picture(picture));
            found = true;
        }
        if tree.is(node, ns::WORD, "object") {
            self.losses.insert(Loss::Object);
        } else if !found {
            self.losses.insert(Loss::Shape);
        }
        self.boxes(part, node, aside)
    }

    fn boxes(&mut self, part: &Part, node: NodeId, aside: &mut Vec<Block>) -> Result<(), OpcError> {
        let tree = &part.tree;
        let mut until = 0;
        for text in tree.descendants_named(node, ns::WORD, "txbxContent") {
            // Надпись внутри надписи уже прочитана вместе с внешней.
            let span = tree.span(text);
            if span.start < until {
                continue;
            }
            until = span.end;
            aside.extend(self.blocks(part, text)?);
        }
        Ok(())
    }

    fn image(&self, part: &Part, id: &str) -> Option<Picture> {
        let relation = part.related.get(id).filter(|one| !one.is_external())?;
        let data = self.package.part(&relation.target).ok()?;
        Some(Picture {
            extension: Picture::sniff(data)?,
            data: data.into(),
            width: 1440,
            height: 1440,
            crop: [0; 4],
            description: String::new(),
            place: Place::Inline,
        })
    }
}

fn place(part: &Part, node: NodeId) -> Place {
    let tree = &part.tree;
    let mut all = tree.elements(node);
    let Some(anchor) = all.find(|node| tree.local_name(*node) == "anchor") else {
        return Place::Inline;
    };
    let offset = |name: &str| {
        let node = tree
            .elements(anchor)
            .find(|node| tree.local_name(*node) == name)?;
        let offset = tree
            .elements(node)
            .find(|node| tree.local_name(*node) == "posOffset")?;
        let value = tree.text(offset).trim().parse::<f64>().ok()?;
        Some((value / EMU).round() as i32)
    };
    let is_behind = matches!(
        tree.attribute(anchor, "behindDoc").as_deref(),
        Some("1" | "true")
    );
    let mut wraps = tree.elements(anchor).map(|node| tree.local_name(node));
    let wrap = match wraps.find(|name| name.starts_with("wrap")) {
        Some("wrapNone") if is_behind => Wrap::Behind,
        Some("wrapNone") | None => Wrap::Front,
        Some("wrapTopAndBottom") => Wrap::Above,
        Some(_) => Wrap::Around,
    };
    Place::Floating {
        left: offset("positionH").unwrap_or_default(),
        top: offset("positionV").unwrap_or_default(),
        wrap,
    }
}

/// Размер из записи `width:120pt;height:1in`.
fn side(style: &str, name: &str) -> Option<i32> {
    let mut items = style.split(';').filter_map(|item| item.split_once(':'));
    let (_, value) = items.find(|(key, _)| key.trim() == name)?;
    let value = value.trim();
    let units = [
        ("pt", 20.0),
        ("in", 1440.0),
        ("px", 15.0),
        ("cm", 566.93),
        ("mm", 56.693),
    ];
    let (number, scale) = units
        .iter()
        .find_map(|(unit, scale)| Some((value.strip_suffix(unit)?, *scale)))?;
    Some((number.trim().parse::<f64>().ok()? * scale).round() as i32)
}
