//! Свойства символов и абзацев управляющими словами.

use ro_manuscript::{
    Align, Edge, Leading, Line, NO_LIST, ParagraphLook, RevisionKind, Script, Stroke, TabAlign,
    TextLook, Underline, date, language,
};

use super::Writer;

impl Writer<'_> {
    pub(super) fn text_look(&mut self, look: &TextLook) {
        if let Some(font) = &look.font {
            let font = self.font(font);
            self.word("f", font);
        }
        if let Some(size) = look.half_points {
            self.word("fs", i32::from(size));
        }
        for (word, value) in [
            ("b", look.bold),
            ("i", look.italic),
            ("strike", look.strike),
            ("striked", look.double_strike),
            ("caps", look.caps),
            ("scaps", look.small_caps),
            ("v", look.hidden),
        ] {
            if value == Some(true) {
                // У двойного зачёркивания число обязательно.
                self.raw("\\");
                self.raw(word);
                self.raw(if word == "striked" { "1" } else { "" });
            }
        }
        self.raw(match look.underline {
            None | Some(Underline::None) => "",
            Some(Underline::Single) => "\\ul",
            Some(Underline::Words) => "\\ulw",
            Some(Underline::Double) => "\\uldb",
            Some(Underline::Thick) => "\\ulth",
            Some(Underline::Dotted) => "\\uld",
            Some(Underline::Dashed) => "\\uldash",
            Some(Underline::Wave) => "\\ulwave",
        });
        self.raw(match look.script {
            Some(Script::Above) => "\\super",
            Some(Script::Below) => "\\sub",
            _ => "",
        });
        if let Some(color) = look.color {
            let color = self.color(color);
            self.word("cf", color);
        }
        if let Some(color) = look.background {
            let color = self.color(color);
            self.word("chshdng0\\chcbpat", color);
        }
        if let Some(value) = look.spacing.filter(|value| *value != 0) {
            self.word("expndtw", value);
        }
        match look.raise {
            Some(value) if value > 0 => self.word("up", value),
            Some(value) if value < 0 => self.word("dn", value.saturating_abs()),
            _ => {}
        }
        if let Some(language) = look.language.as_deref().and_then(language::number) {
            self.word("lang", i32::from(language));
        }
        if let Some(revision) = &look.revision {
            let author = self.author(&revision.author);
            // Дата — тридцать два бита, число со знаком хранит их все.
            let date = date::to_packed(&revision.date) as i32;
            let (word, tail) = match revision.kind {
                RevisionKind::Inserted => ("\\revised", ""),
                RevisionKind::Deleted => ("\\deleted", "del"),
            };
            self.raw(word);
            self.word(&format!("revauth{tail}"), author);
            self.word(&format!("revdttm{tail}"), date);
        }
    }

    pub(super) fn paragraph_look(&mut self, look: &ParagraphLook) {
        self.raw(match look.align {
            None | Some(Align::Start) => "\\ql",
            Some(Align::Center) => "\\qc",
            Some(Align::End) => "\\qr",
            Some(Align::Justify) => "\\qj",
        });
        for (word, value) in [
            ("sb", look.before),
            ("sa", look.after),
            ("li", look.start),
            ("lin", look.start),
            ("ri", look.end),
            ("rin", look.end),
            ("fi", look.first),
        ] {
            if let Some(value) = value.filter(|value| *value != 0) {
                self.word(word, value);
            }
        }
        match look.leading {
            None | Some(Leading::Lines(240)) => {}
            Some(Leading::Lines(value)) => {
                self.word("sl", value);
                self.raw("\\slmult1");
            }
            Some(Leading::AtLeast(value)) => {
                self.word("sl", value);
                self.raw("\\slmult0");
            }
            Some(Leading::Exactly(value)) => {
                self.word("sl", -value);
                self.raw("\\slmult0");
            }
        }
        for (word, value) in [
            ("\\pagebb", look.page_break),
            ("\\keepn", look.keep_next),
            ("\\keep", look.keep_lines),
            ("\\contextualspace", look.contextual),
        ] {
            if value == Some(true) {
                self.raw(word);
            }
        }
        // В Word висячие строки запрещены, пока не сказано иное.
        self.raw(match look.widow_control {
            Some(false) => "\\nowidctlpar",
            _ => "\\widctlpar",
        });
        for tab in &look.tabs {
            self.raw(match tab.align {
                TabAlign::Start => "",
                TabAlign::Center => "\\tqc",
                TabAlign::End => "\\tqr",
                TabAlign::Decimal => "\\tqdec",
            });
            self.raw(match tab.leader {
                Line::None => "",
                Line::Dots => "\\tldot",
                Line::Dashes => "\\tlhyph",
                Line::Solid => "\\tlul",
            });
            self.word("tx", tab.place);
        }
        for (side, word) in ["brdrt", "brdrr", "brdrb", "brdrl"].iter().enumerate() {
            if let Some(edge) = look.edges[side].filter(|edge| edge.width > 0) {
                self.edge(word, &edge);
            }
        }
        if let Some(fill) = look.fill {
            let fill = self.color(fill);
            self.word("cbpat", fill);
        }
        if let Some(level) = look.outline.filter(|level| *level < 9) {
            self.word("outlinelevel", i32::from(level));
        }
        let lists = self.manuscript.lists.len();
        if let Some((list, level)) = look
            .list
            .filter(|(list, _)| *list != NO_LIST && *list < lists)
        {
            self.word("ls", list as i32 + 1);
            self.word("ilvl", i32::from(level));
        }
    }

    pub(super) fn edge(&mut self, side: &str, edge: &Edge) {
        self.raw("\\");
        self.raw(side);
        if edge.width == 0 {
            self.raw("\\brdrnone");
            return;
        }
        self.raw(match edge.stroke {
            Stroke::Single => "\\brdrs",
            Stroke::Thick => "\\brdrth",
            Stroke::Double => "\\brdrdb",
            Stroke::Dotted => "\\brdrdot",
            Stroke::Dashed => "\\brdrdash",
        });
        self.word("brdrw", (i32::from(edge.width) * 5 / 2).max(1));
        if edge.space > 0 {
            self.word("brsp", i32::from(edge.space.min(31)) * 20);
        }
        if let Some(color) = edge.color {
            let color = self.color(color);
            self.word("brdrcf", color);
        }
    }
}
