//! Рисунки в строке и рядом с текстом.

use ro_codecs::xml::escape_attribute;
use ro_manuscript::{Picture, Place, Wrap};

/// Единиц DrawingML в двадцатой доле пункта.
const EMU: i64 = 635;

pub(super) fn drawing(picture: &Picture, relation: usize, id: u32) -> String {
    let side = |value: i32| i64::from(value.clamp(1, 31_680)) * EMU;
    let (width, height) = (side(picture.width), side(picture.height));
    let description = escape_attribute(&picture.description);
    let common = format!(
        "<wp:docPr id=\"{id}\" name=\"Picture {id}\" descr=\"{description}\"/>\
         <a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
         <pic:pic><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"Picture {id}\"/><pic:cNvPicPr/></pic:nvPicPr>\
         <pic:blipFill><a:blip r:embed=\"rId{relation}\"/>{}<a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
         <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{width}\" cy=\"{height}\"/></a:xfrm>\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>",
        crop(picture.crop)
    );
    let extent = format!("<wp:extent cx=\"{width}\" cy=\"{height}\"/>");
    let inner = match picture.place {
        Place::Inline => format!(
            "<wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">{extent}{common}</wp:inline>"
        ),
        Place::Floating { left, top, wrap } => {
            let place = |value: i32| i64::from(value.clamp(-31_680, 31_680)) * EMU;
            let behind = u8::from(wrap == Wrap::Behind);
            let around = match wrap {
                Wrap::Around => "<wp:wrapSquare wrapText=\"bothSides\"/>",
                Wrap::Above => "<wp:wrapTopAndBottom/>",
                Wrap::Front | Wrap::Behind => "<wp:wrapNone/>",
            };
            format!(
                "<wp:anchor distT=\"0\" distB=\"0\" distL=\"114300\" distR=\"114300\" simplePos=\"0\" \
                 relativeHeight=\"{id}\" behindDoc=\"{behind}\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\">\
                 <wp:simplePos x=\"0\" y=\"0\"/>\
                 <wp:positionH relativeFrom=\"column\"><wp:posOffset>{}</wp:posOffset></wp:positionH>\
                 <wp:positionV relativeFrom=\"paragraph\"><wp:posOffset>{}</wp:posOffset></wp:positionV>\
                 {extent}{around}{common}</wp:anchor>",
                place(left),
                place(top)
            )
        }
    };
    format!("<w:drawing>{inner}</w:drawing>")
}

fn crop(crop: [i32; 4]) -> String {
    if crop == [0; 4] {
        return String::new();
    }
    let [left, top, right, bottom] = crop.map(|part| part.clamp(-1000, 990) * 100);
    format!("<a:srcRect l=\"{left}\" t=\"{top}\" r=\"{right}\" b=\"{bottom}\"/>")
}
