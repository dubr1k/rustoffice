//! Разделы и колонтитулы.

use ro_manuscript::{Bands, Section, Start};

use super::Writer;

impl Writer<'_> {
    /// Свойства документа и весь его текст.
    pub(super) fn body(&mut self) {
        let manuscript = self.manuscript;
        let first = manuscript.sections.first().cloned().unwrap_or_default();
        let page = first.page;
        for (word, value) in [
            ("paperw", page.width),
            ("paperh", page.height),
            ("margl", page.left),
            ("margr", page.right),
            ("margt", page.top),
            ("margb", page.bottom),
            ("gutter", page.gutter),
        ] {
            self.word(word, value);
        }
        self.raw("\\widowctrl");
        if manuscript.has_even {
            self.raw("\\facingp");
        }
        if let Some(step) = manuscript.tab_step {
            self.word("deftab", step);
        }
        // Сноски у каждой страницы, концевые сноски в конце документа.
        self.raw("\\ftnbj\\aenddoc\n");
        let blocks = &manuscript.blocks;
        let (last, inner) = match manuscript.sections.split_last() {
            Some((last, inner)) => (last, inner),
            None => (&first, &[][..]),
        };
        let mut start = 0;
        for section in inner {
            let end = section.end.clamp(start, blocks.len());
            self.section(section);
            self.blocks(&blocks[start..end], 0, "\\par");
            self.raw("\\sect\n");
            start = end;
        }
        self.section(last);
        self.blocks(&blocks[start..], 0, "\\par");
    }

    fn section(&mut self, section: &Section) {
        self.raw("\\sectd");
        self.raw(match section.start {
            Start::NextPage => "\\sbkpage",
            Start::Continuous => "\\sbknone",
            Start::EvenPage => "\\sbkeven",
            Start::OddPage => "\\sbkodd",
        });
        let page = section.page;
        for (word, value) in [
            ("pgwsxn", page.width),
            ("pghsxn", page.height),
            ("marglsxn", page.left),
            ("margrsxn", page.right),
            ("margtsxn", page.top),
            ("margbsxn", page.bottom),
            ("guttersxn", page.gutter),
            ("headery", page.header),
            ("footery", page.footer),
        ] {
            self.word(word, value);
        }
        if page.is_landscape {
            self.raw("\\lndscpsxn");
        }
        if section.columns > 1 {
            self.word("cols", section.columns.min(45) as i32);
            self.word("colsx", section.gap);
        }
        if let Some(number) = section.number_from {
            self.raw("\\pgnrestart");
            self.word("pgnstarts", number.min(32_767) as i32);
        }
        if section.has_first {
            self.raw("\\titlepg");
        }
        self.bands("header", &section.headers);
        self.bands("footer", &section.footers);
        self.raw("\n");
    }

    fn bands(&mut self, kind: &str, bands: &Bands) {
        let has_even = self.manuscript.has_even;
        for (tail, blocks) in [
            (if has_even { "r" } else { "" }, &bands.every),
            ("f", &bands.first),
            ("l", &bands.even),
        ] {
            let Some(blocks) = blocks else {
                continue;
            };
            self.raw(&format!("{{\\{kind}{tail}"));
            self.blocks(blocks, 0, "\\par");
            self.raw("}");
        }
    }
}
