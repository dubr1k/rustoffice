//! Разделы и колонтитулы.

use ro_codecs::xml::NodeId;
use ro_manuscript::{Block, PageSetup, Section, Start};
use ro_opc::{OpcError, ns};

use super::{Part, Reader};

impl Reader<'_> {
    pub(super) fn section(
        &mut self,
        part: &Part,
        node: NodeId,
        end: usize,
    ) -> Result<Section, OpcError> {
        let mut section = Section {
            end,
            start: match part.value(node, "type").as_deref() {
                Some("continuous") => Start::Continuous,
                Some("evenPage") => Start::EvenPage,
                Some("oddPage") => Start::OddPage,
                _ => Start::NextPage,
            },
            page: page(part, node),
            has_first: part.flag(node, "titlePg").unwrap_or_default(),
            ..Section::default()
        };
        if let Some(columns) = part.child(node, "cols") {
            section.columns = part.number(columns, "num").unwrap_or(1);
            section.gap = part.length(columns, "space").unwrap_or(720);
        }
        if let Some(numbers) = part.child(node, "pgNumType") {
            section.number_from = part.number(numbers, "start");
        }
        for (name, is_header) in [("headerReference", true), ("footerReference", false)] {
            for node in part.tree.children_named(node, ns::WORD, name) {
                let blocks = self.band(part, node)?;
                let bands = match is_header {
                    true => &mut section.headers,
                    false => &mut section.footers,
                };
                let place = match part.attribute(node, "type").as_deref() {
                    Some("first") => &mut bands.first,
                    Some("even") => &mut bands.even,
                    _ => &mut bands.every,
                };
                *place = blocks;
            }
        }
        Ok(section)
    }

    fn band(&mut self, part: &Part, node: NodeId) -> Result<Option<Vec<Block>>, OpcError> {
        let id = part.tree.attribute_ns(node, ns::REL, "id");
        let relation = id.and_then(|id| part.related.get(id.as_ref()));
        let known = relation
            .filter(|relation| !relation.is_external() && self.package.contains(&relation.target));
        let Some(relation) = known else {
            return Ok(None);
        };
        let band = Part::open(self.package, &relation.target)?;
        let blocks = self.blocks(&band, band.tree.root())?;
        Ok(Some(blocks))
    }
}

fn page(part: &Part, node: NodeId) -> PageSetup {
    let mut page = PageSetup::default();
    if let Some(size) = part.child(node, "pgSz") {
        page.width = part.length(size, "w").unwrap_or(page.width);
        page.height = part.length(size, "h").unwrap_or(page.height);
        page.is_landscape = part.attribute(size, "orient").as_deref() == Some("landscape");
    }
    if let Some(margins) = part.child(node, "pgMar") {
        for (name, place) in [
            ("top", &mut page.top),
            ("bottom", &mut page.bottom),
            ("left", &mut page.left),
            ("right", &mut page.right),
            ("header", &mut page.header),
            ("footer", &mut page.footer),
            ("gutter", &mut page.gutter),
        ] {
            *place = part.length(margins, name).unwrap_or(*place);
        }
    }
    page
}
