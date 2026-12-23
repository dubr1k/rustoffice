//! Разделы и колонтитулы.

use ro_manuscript::{Bands, Block, Section, Start};

use super::body::{Region, Writer};
use super::look;
use super::parts::WORD;

impl Writer<'_> {
    pub(super) fn section(&mut self, section: &Section) -> String {
        let mut output = String::from("<w:sectPr>");
        self.bands("header", &section.headers, &mut output);
        self.bands("footer", &section.footers, &mut output);
        let start = match section.start {
            Start::NextPage => "nextPage",
            Start::Continuous => "continuous",
            Start::EvenPage => "evenPage",
            Start::OddPage => "oddPage",
        };
        output += &format!("<w:type w:val=\"{start}\"/>");
        let page = &section.page;
        let orient = match page.is_landscape {
            true => " w:orient=\"landscape\"",
            false => "",
        };
        let side = |value: i32| look::length(value).max(144);
        output += &format!(
            "<w:pgSz w:w=\"{}\" w:h=\"{}\"{orient}/>",
            side(page.width),
            side(page.height)
        );
        output += "<w:pgMar";
        for (name, value) in [
            ("top", look::length(page.top)),
            ("right", look::length(page.right).max(0)),
            ("bottom", look::length(page.bottom)),
            ("left", look::length(page.left).max(0)),
            ("header", look::length(page.header).max(0)),
            ("footer", look::length(page.footer).max(0)),
            ("gutter", look::length(page.gutter).max(0)),
        ] {
            output += &format!(" w:{name}=\"{value}\"");
        }
        output += "/>";
        if let Some(number) = section.number_from {
            output += &format!("<w:pgNumType w:start=\"{}\"/>", number.min(32_767));
        }
        if section.columns > 1 {
            output += &format!(
                "<w:cols w:num=\"{}\" w:space=\"{}\"/>",
                section.columns.min(45),
                look::length(section.gap).max(0)
            );
        }
        if section.has_first {
            output += "<w:titlePg/>";
        }
        output + "</w:sectPr>"
    }

    fn bands(&mut self, kind: &str, bands: &Bands, output: &mut String) {
        for (name, blocks) in [
            ("default", &bands.every),
            ("first", &bands.first),
            ("even", &bands.even),
        ] {
            let Some(blocks) = blocks else {
                continue;
            };
            let target = self.band(kind, blocks);
            let relation = self.relation(kind, target, false);
            output.push_str(&format!(
                "<w:{kind}Reference w:type=\"{name}\" r:id=\"rId{relation}\"/>"
            ));
        }
    }

    fn band(&mut self, kind: &str, blocks: &[Block]) -> String {
        let tag = if kind == "header" { "hdr" } else { "ftr" };
        let name = self.parts.band(kind);
        let mut writer = Writer::new(self.manuscript, self.parts, Region::Band);
        writer.blocks(blocks);
        let (text, related) = writer.finish();
        let text = format!("<w:{tag} {WORD}>{text}</w:{tag}>");
        self.parts.xml(&format!("word/{name}"), kind, text);
        self.parts
            .relate(&format!("word/_rels/{name}.rels"), &related);
        name
    }
}
