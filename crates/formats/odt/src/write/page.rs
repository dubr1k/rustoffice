//! Страницы и колонтитулы.

use ro_manuscript::{Bands, Block, PageSetup, Section, Start};
use ro_odf::attribute;
use ro_odf::units::length;

use super::Writer;
use super::flow::{Turn, columns};

/// Имя образца страницы. Первый раздел занимает обычный образец.
pub(super) fn master_name(index: usize) -> String {
    match index {
        0 => "Standard".to_owned(),
        _ => format!("Section{}", index + 1),
    }
}

impl Writer<'_> {
    pub(super) fn masters(&mut self) {
        self.in_band = true;
        self.lists();
        let manuscript = self.manuscript;
        // Раздел без своих колонтитулов продолжает прежние.
        let mut headers = Bands::default();
        let mut footers = Bands::default();
        for (index, section) in manuscript.sections.iter().enumerate() {
            inherit(&mut headers, &section.headers);
            inherit(&mut footers, &section.footers);
            if index == 0 || section.start != Start::Continuous {
                self.master(index, section, &headers, &footers);
            }
        }
        if manuscript.sections.is_empty() {
            self.master(0, &Section::default(), &headers, &footers);
        }
        self.in_band = false;
    }

    fn master(&mut self, index: usize, section: &Section, headers: &Bands, footers: &Bands) {
        let name = master_name(index);
        let has = |bands: &Bands| {
            let all = [&bands.every, &bands.first, &bands.even];
            all.into_iter().flatten().any(|blocks| !blocks.is_empty())
        };
        let sides = [has(headers), has(footers)];
        self.layout(index, section, sides);
        self.raw(&format!(
            "<style:master-page{}{}>",
            attribute("style:name", &name),
            attribute("style:page-layout-name", &format!("Page{}", index + 1))
        ));
        for ((kind, bands), is_present) in [("header", headers), ("footer", footers)]
            .into_iter()
            .zip(sides)
        {
            if !is_present {
                continue;
            }
            self.band(&format!("style:{kind}"), bands.every.as_deref());
            if section.has_first {
                self.band(&format!("style:{kind}-first"), bands.first.as_deref());
            }
            if self.manuscript.has_even {
                self.band(&format!("style:{kind}-left"), bands.even.as_deref());
            }
        }
        self.raw("</style:master-page>");
        let text = std::mem::take(&mut self.output);
        self.masters += &text;
    }

    fn band(&mut self, tag: &str, blocks: Option<&[Block]>) {
        self.raw(&format!("<{tag}>"));
        self.blocks(blocks.unwrap_or_default(), Turn::default());
        self.raw(&format!("</{tag}>"));
    }

    fn layout(&mut self, index: usize, section: &Section, sides: [bool; 2]) {
        let page: &PageSetup = &section.page;
        let usage = match section.start {
            Start::EvenPage => " style:page-usage=\"left\"",
            Start::OddPage => " style:page-usage=\"right\"",
            Start::NextPage | Start::Continuous => "",
        };
        // У OpenDocument колонтитул стоит внутри полей страницы.
        let margin = |to_text: i32, to_band: i32, has_band: bool| match has_band {
            true => (to_band.max(0), (to_text.abs() - to_band).max(0)),
            false => (to_text.abs(), 0),
        };
        let (top, header) = margin(page.top, page.header, sides[0]);
        let (bottom, footer) = margin(page.bottom, page.footer, sides[1]);
        let orientation = if page.is_landscape {
            "landscape"
        } else {
            "portrait"
        };
        let mut text = format!(
            "<style:page-layout style:name=\"Page{}\"{usage}><style:page-layout-properties",
            index + 1
        );
        for (name, value) in [
            ("fo:page-width", page.width),
            ("fo:page-height", page.height),
            ("fo:margin-top", top),
            ("fo:margin-bottom", bottom),
            ("fo:margin-left", page.left.saturating_add(page.gutter)),
            ("fo:margin-right", page.right),
        ] {
            text += &attribute(name, &length(value));
        }
        text += &attribute("style:print-orientation", orientation);
        text += &format!(">{}</style:page-layout-properties>", columns(section));
        for (kind, size, has_band) in [("header", header, sides[0]), ("footer", footer, sides[1])] {
            text += &format!("<style:{kind}-style>");
            if has_band {
                text += &format!(
                    "<style:header-footer-properties fo:min-height=\"{}\"/>",
                    length(size)
                );
            }
            text += &format!("</style:{kind}-style>");
        }
        self.layouts += &(text + "</style:page-layout>");
    }
}

fn inherit(known: &mut Bands, own: &Bands) {
    for (known, own) in [
        (&mut known.every, &own.every),
        (&mut known.first, &own.first),
        (&mut known.even, &own.even),
    ] {
        if own.is_some() {
            known.clone_from(own);
        }
    }
}
