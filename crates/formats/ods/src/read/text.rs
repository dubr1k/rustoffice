//! Текст ячейки: абзацы, оформление частей и ссылки.

use ro_codecs::xml::NodeId;
use ro_ledger::{Font, Run};
use ro_odf::{Part, Scope};

use super::Reader;

/// Глубже настоящий текст не вкладывают.
const MAX_DEPTH: usize = 32;

/// Собираемый текст.
#[derive(Default)]
pub(super) struct Strand {
    pub runs: Vec<Run>,
    /// Первая ссылка. У ячейки Excel она одна.
    pub link: Option<String>,
    is_after_space: bool,
}

impl Strand {
    fn put(&mut self, text: &str, font: Option<&Font>) {
        match self.runs.last_mut().filter(|run| run.font.as_ref() == font) {
            Some(run) => run.text.push_str(text),
            None => self.runs.push(Run {
                text: text.to_owned(),
                font: font.cloned(),
            }),
        }
    }

    /// Текст из файла: подряд идущие пробелы в нём значат один.
    fn put_plain(&mut self, text: &str, font: Option<&Font>) {
        let mut output = String::new();
        for symbol in text.chars() {
            let is_space = symbol.is_ascii_whitespace();
            if !(is_space && self.is_after_space) {
                output.push(if is_space { ' ' } else { symbol });
            }
            self.is_after_space = is_space;
        }
        if !output.is_empty() {
            self.put(&output, font);
        }
    }

    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }
}

/// Простой текст абзацев внутри элемента.
pub(super) fn plain(part: &Part, node: NodeId) -> String {
    let mut strand = Strand::default();
    for (index, paragraph) in part.children(node, "text:p").enumerate() {
        if index > 0 {
            strand.put("\n", None);
        }
        strand.is_after_space = true;
        inline(part, paragraph, None, &mut strand, 0, &mut |_, _| None);
    }
    strand.text()
}

/// Шрифт куска по имени стиля поверх уже действующего.
type Fonts<'f> = dyn FnMut(&str, Option<&Font>) -> Option<Font> + 'f;

fn inline(
    part: &Part,
    node: NodeId,
    font: Option<&Font>,
    strand: &mut Strand,
    depth: usize,
    fonts: &mut Fonts<'_>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    for child in part.nodes(node) {
        if let Some(text) = part.characters(child) {
            strand.put_plain(&text, font);
            continue;
        }
        match part.name(child) {
            ("text", "s") => {
                let count = part.number(child, "text:c").unwrap_or(1).clamp(1, 1000);
                strand.put(&" ".repeat(count as usize), font);
                strand.is_after_space = true;
            }
            ("text", "tab") => strand.put("\t", font),
            ("text", "line-break") => {
                strand.put("\n", font);
                strand.is_after_space = true;
            }
            ("text", "span") => {
                let name = part.attribute(child, "text:style-name");
                let own = name.and_then(|name| fonts(&name, font));
                inline(part, child, own.as_ref().or(font), strand, depth + 1, fonts);
            }
            ("text", "a") => {
                if strand.link.is_none() {
                    strand.link = part.attribute(child, "xlink:href");
                }
                inline(part, child, font, strand, depth + 1, fonts);
            }
            ("office", "annotation") | ("text", "note") => {}
            ("text", _) => inline(part, child, font, strand, depth + 1, fonts),
            _ => {}
        }
    }
}

impl Reader<'_> {
    /// Текст ячейки, у которой свой шрифт `base`.
    pub(super) fn strand(&self, node: NodeId, base: &Font) -> Strand {
        let mut strand = Strand::default();
        let mut fonts = |name: &str, font: Option<&Font>| {
            let look = self.file.styles.look(Scope::Content, "text", Some(name));
            let props = look.group("text")?;
            let mut own = font.unwrap_or(base).clone();
            super::look::font(&self.file.styles, props, &mut own);
            Some(own)
        };
        for (index, paragraph) in self.part.children(node, "text:p").enumerate() {
            if index > 0 {
                strand.put("\n", None);
            }
            strand.is_after_space = true;
            inline(self.part, paragraph, None, &mut strand, 0, &mut fonts);
        }
        strand
    }
}
