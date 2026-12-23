//! Начало файла: шрифты, цвета, стили, списки и сведения.

use ro_manuscript::{List, Paragraph, Style, StyleKind, TextLook, date};
use ro_properties::Property;

use super::Writer;

impl Writer<'_> {
    pub(super) fn head(&mut self) {
        self.raw("{\\rtf1\\ansi\\ansicpg1252\\deff0\\uc1{\\fonttbl");
        for (index, name) in std::mem::take(&mut self.fonts).iter().enumerate() {
            let symbols = [
                "Symbol",
                "Wingdings",
                "Webdings",
                "Wingdings 2",
                "Wingdings 3",
            ];
            let charset = if symbols.contains(&name.as_str()) {
                2
            } else {
                0
            };
            self.raw(&format!("{{\\f{index}\\fnil\\fcharset{charset} "));
            self.text(&name.replace(';', ","));
            self.raw(";}");
        }
        self.raw("}{\\colortbl;");
        for [red, green, blue] in std::mem::take(&mut self.colors) {
            self.raw(&format!("\\red{red}\\green{green}\\blue{blue};"));
        }
        self.raw("}");
    }

    /// Номер стиля в файле. Основной стиль — нулевой.
    pub(super) fn style_number(&self, id: &str) -> Option<i32> {
        let place = self
            .manuscript
            .styles
            .iter()
            .position(|style| style.id == id)?;
        let style = &self.manuscript.styles[place];
        match style.is_default && style.kind == StyleKind::Paragraph {
            true => Some(0),
            false => Some(place as i32 + 1),
        }
    }

    pub(super) fn styles(&mut self) {
        self.raw("{\\stylesheet");
        let manuscript = self.manuscript;
        for style in &manuscript.styles {
            self.style(style);
        }
        self.raw("}");
    }

    fn style(&mut self, style: &Style) {
        let number = self.style_number(&style.id).unwrap_or_default();
        self.raw("{");
        match style.kind {
            StyleKind::Paragraph => {
                self.word("s", number);
                let paragraph = Paragraph {
                    style: Some(style.id.clone()),
                    ..Paragraph::default()
                };
                let look = self.manuscript.paragraph_look(&paragraph);
                self.paragraph_look(&look);
                let look = self.manuscript.text_look(&paragraph, &TextLook::default());
                self.text_look(&look);
            }
            StyleKind::Character => {
                self.raw("\\*");
                self.word("cs", number);
                self.raw("\\additive");
                let mut look = TextLook::default();
                for style in self.manuscript.lineage(Some(&style.id)) {
                    look = look.over(&style.text);
                }
                self.text_look(&look);
            }
        }
        for (word, id) in [("sbasedon", &style.parent), ("snext", &style.next)] {
            let number = id.as_deref().and_then(|id| self.style_number(id));
            if let Some(number) = number {
                self.word(word, number);
            }
        }
        self.raw(" ");
        self.text(&style.name.replace([';', ','], " "));
        self.raw(";}");
    }

    pub(super) fn lists(&mut self) {
        let manuscript = self.manuscript;
        if manuscript.lists.is_empty() {
            return;
        }
        self.raw("{\\*\\listtable");
        for (index, list) in manuscript.lists.iter().enumerate() {
            self.raw("{\\list\\listhybrid");
            for level in list.levels.iter().take(usize::from(List::LEVELS)) {
                let kind = level.marker.number();
                let start = level.start.min(32_767);
                self.raw(&format!(
                    "{{\\listlevel\\levelnfc{kind}\\levelnfcn{kind}\\leveljc0\\leveljcn0\\levelfollow0\\levelstartat{start}"
                ));
                self.level_text(&level.text);
                self.text_look(&level.look);
                self.word("fi", level.first_indent);
                self.word("li", level.start_indent);
                self.word("lin", level.start_indent);
                self.raw("}");
            }
            self.raw(&format!("{{\\listname ;}}\\listid{}}}", index + 1));
        }
        self.raw("}{\\*\\listoverridetable");
        for number in 1..=manuscript.lists.len() {
            self.raw(&format!(
                "{{\\listoverride\\listid{number}\\listoverridecount0\\ls{number}}}"
            ));
        }
        self.raw("}");
    }

    /// Текст отметки: длина, знаки и места номеров.
    fn level_text(&mut self, text: &str) {
        let mut symbols: Vec<char> = Vec::new();
        let mut rest = text.chars().peekable();
        while let Some(symbol) = rest.next() {
            let level = rest.peek().and_then(|next| next.to_digit(10));
            match (symbol, level) {
                ('%', Some(level @ 1..=9)) => {
                    rest.next();
                    symbols.extend(char::from_u32(level - 1));
                }
                _ => symbols.push(symbol),
            }
        }
        symbols.truncate(255);
        let units = symbols
            .iter()
            .map(|symbol| symbol.len_utf16())
            .sum::<usize>();
        self.raw(&format!("{{\\leveltext\\'{:02x}", units.min(255)));
        let mut places = String::new();
        for (index, symbol) in symbols.iter().enumerate() {
            match u32::from(*symbol) {
                level @ 0..=8 => {
                    self.raw(&format!("\\'{level:02x}"));
                    places += &format!("\\'{:02x}", index + 1);
                }
                _ => self.text(symbol.encode_utf8(&mut [0; 4])),
            }
        }
        self.raw(&format!(";}}{{\\levelnumbers{places};}}"));
    }

    pub(super) fn revisions(&mut self) {
        self.raw("{\\*\\revtbl");
        for author in std::mem::take(&mut self.authors) {
            self.raw("{");
            self.text(&author.replace(';', ","));
            self.raw(";}");
        }
        self.raw("}");
    }

    pub(super) fn info(&mut self) {
        let properties = &self.manuscript.properties;
        self.raw("{\\info");
        for (property, value) in properties.texts() {
            let word = match property {
                Property::Title => "title",
                Property::Subject => "subject",
                Property::Author => "author",
                Property::Keywords => "keywords",
                Property::Description => "doccomm",
                Property::Category => "category",
                Property::Manager => "manager",
                Property::Company => "company",
                Property::LastAuthor => "operator",
            };
            let star = ["category", "manager", "company"].contains(&word);
            self.raw(if star { "{\\*\\" } else { "{\\" });
            self.raw(word);
            self.raw(" ");
            self.text(value);
            self.raw("}");
        }
        if date::to_packed(&properties.created) != 0 {
            let part = |from: usize, to: usize| properties.created.get(from..to).unwrap_or("0");
            self.raw(&format!(
                "{{\\creatim\\yr{}\\mo{}\\dy{}\\hr{}\\min{}}}",
                part(0, 4),
                part(5, 7),
                part(8, 10),
                part(11, 13),
                part(14, 16)
            ));
        }
        self.raw("}");
        if !properties.custom.is_empty() {
            self.raw("{\\*\\userprops");
            for (name, value) in &properties.custom {
                self.raw("{\\propname ");
                self.text(name);
                self.raw("}\\proptype30{\\staticval ");
                self.text(value);
                self.raw("}");
            }
            self.raw("}");
        }
    }
}
