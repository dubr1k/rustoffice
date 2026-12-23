//! Колонтитулы и номера страниц.

use std::collections::HashMap;

use ro_manuscript::{
    Align, Bands as Blocks, Block, Edge, Line, Paragraph, ParagraphLook, Piece, Tab, TabAlign,
};

use crate::engine::Engine;
use crate::measure::twips;
use crate::token::{Token, source, trim};

/// Что стоит в колонтитулах.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PageStyle {
    Empty,
    /// Номер внизу посередине.
    Plain,
    /// Номер и название раздела вверху.
    Headings,
    /// Пакет `fancyhdr`.
    Fancy,
}

/// Верх или низ, часть строки и чётность страницы.
type Slot = (bool, char, bool);

#[derive(Default)]
pub(crate) struct Bands {
    slots: HashMap<Slot, Vec<Token>>,
}

impl Engine<'_> {
    pub(super) fn band_command(&mut self, name: &str) -> bool {
        match name {
            "pagestyle" | "thispagestyle" => {
                let style = match self.name().as_str() {
                    "empty" => PageStyle::Empty,
                    "headings" | "myheadings" | "scrheadings" => PageStyle::Headings,
                    "fancy" => PageStyle::Fancy,
                    _ => PageStyle::Plain,
                };
                if name == "pagestyle" {
                    self.page.style = style;
                    if style == PageStyle::Fancy && self.page.bands.slots.is_empty() {
                        self.usual_bands();
                    }
                } else if style == PageStyle::Empty && self.sections.is_empty() {
                    // Без номера остаётся только начало документа.
                    self.page.has_bare_first |= self.flow.blocks.len() < 40;
                }
            }
            "fancyhf" | "fancyhead" | "fancyfoot" => {
                let places = self.optional().map(|own| source(&own));
                let text = self.required();
                self.set_bands(name, places.as_deref(), &text);
            }
            "lhead" | "chead" | "rhead" | "lfoot" | "cfoot" | "rfoot" => {
                self.optional();
                let text = self.required();
                let is_top = name.ends_with("head");
                let part = name.chars().next().unwrap_or('c').to_ascii_uppercase();
                for is_even in [false, true] {
                    self.page
                        .bands
                        .slots
                        .insert((is_top, part, is_even), text.clone());
                }
            }
            "fancypagestyle" => {
                self.required();
                self.optional();
                self.required();
            }
            "leftmark" | "rightmark" | "nouppercase" => {
                if name == "nouppercase" {
                    let text = self.required();
                    self.mouth.push(text);
                    return true;
                }
                let is_deep = name == "rightmark";
                let level = 1 + usize::from(is_deep);
                let shown = vec![Piece::Text(String::new(), self.scope.look.clone())];
                self.piece(Piece::Field(format!("STYLEREF \"heading {level}\""), shown));
            }
            "markboth" => {
                self.required();
                self.required();
            }
            "markright" => {
                self.required();
            }
            "headrulewidth" | "footrulewidth" => {}
            _ => return false,
        }
        true
    }

    /// Колонтитулы, с которых начинает `fancyhdr`.
    fn usual_bands(&mut self) {
        let place = self.place;
        let slots = [
            ((true, 'L'), "rightmark"),
            ((true, 'R'), "leftmark"),
            ((false, 'C'), "thepage"),
        ];
        for ((is_top, part), name) in slots {
            for is_even in [false, true] {
                let text = vec![Token::command(name, place)];
                self.page.bands.slots.insert((is_top, part, is_even), text);
            }
        }
    }

    /// `\fancyhead[LE,RO]{…}`: стороны и чётность страниц.
    fn set_bands(&mut self, name: &str, places: Option<&str>, text: &[Token]) {
        let places = places.unwrap_or("LCR");
        for place in places.split(',') {
            let has = |one: char| place.to_ascii_uppercase().contains(one);
            for part in ['L', 'C', 'R'] {
                if !has(part) && (has('L') || has('C') || has('R')) {
                    continue;
                }
                for is_even in [false, true] {
                    let is_named = has('E') || has('O');
                    if is_named && !has(if is_even { 'E' } else { 'O' }) {
                        continue;
                    }
                    for is_top in [true, false] {
                        let is_wanted = match name {
                            "fancyhead" => is_top,
                            "fancyfoot" => !is_top,
                            _ => {
                                let (top, bottom) = (has('H'), has('F'));
                                top == bottom || top == is_top
                            }
                        };
                        if is_wanted {
                            let slot = (is_top, part, is_even);
                            self.page.bands.slots.insert(slot, text.to_vec());
                        }
                    }
                }
            }
        }
    }

    /// Различаются ли чётные и нечётные страницы.
    pub(crate) fn has_even_bands(&self) -> bool {
        let slots = &self.page.bands.slots;
        self.page.style == PageStyle::Fancy
            && slots.iter().any(|((is_top, part, is_even), text)| {
                let other = slots.get(&(*is_top, *part, !is_even));
                let own = source(text);
                other.is_none_or(|other| source(other) != own)
            })
    }

    /// Готовые колонтитулы раздела: верхние и нижние.
    pub(super) fn band_blocks(&mut self) -> (Blocks, Blocks) {
        let mut output = [Blocks::default(), Blocks::default()];
        for (index, bands) in output.iter_mut().enumerate() {
            let is_top = index == 0;
            bands.every = Some(self.band(is_top, false));
            if self.page.has_bare_first {
                bands.first = Some(vec![Block::Paragraph(bare())]);
            }
            if self.has_even_bands() {
                bands.even = Some(self.band(is_top, true));
            }
        }
        output.into()
    }

    fn band(&mut self, is_top: bool, is_even: bool) -> Vec<Block> {
        let page = Token::command("thepage", self.place);
        let mark = Token::command("leftmark", self.place);
        let texts = match (self.page.style, is_top) {
            (PageStyle::Plain, false) => [vec![], vec![page], vec![]],
            (PageStyle::Headings, true) => [vec![mark], vec![], vec![page]],
            (PageStyle::Fancy, _) => ['L', 'C', 'R'].map(|part| {
                let own = self.page.bands.slots.get(&(is_top, part, is_even));
                own.cloned().unwrap_or_default()
            }),
            _ => return vec![Block::Paragraph(bare())],
        };
        if texts.iter().all(|text| trim(text).is_empty()) {
            return vec![Block::Paragraph(bare())];
        }
        let width = twips(self.length("textwidth").unwrap_or(345.0));
        let tab = |place, align| Tab {
            place,
            align,
            leader: Line::None,
        };
        let mut paragraph = bare();
        paragraph.look.tabs = vec![tab(width / 2, TabAlign::Center), tab(width, TabAlign::End)];
        self.open("");
        self.scope.look = Default::default();
        for (index, text) in texts.into_iter().enumerate() {
            if index > 0 {
                ro_manuscript::push(&mut paragraph.pieces, "\t", &Default::default());
            }
            // Строка одна: переносы в ней стали бы лишними строками.
            let pieces = self.inline(text);
            paragraph.pieces.extend(pieces);
        }
        self.close();
        if is_top && self.page.style == PageStyle::Fancy && self.rule_width() > 0.0 {
            paragraph.look.edges[2] = Some(Edge {
                width: 4,
                space: 1,
                ..Edge::default()
            });
        }
        vec![Block::Paragraph(paragraph)]
    }

    /// Толщина черты под верхним колонтитулом: её задают `\renewcommand`.
    fn rule_width(&mut self) -> f64 {
        let name = "headrulewidth";
        if !self.macros.contains_key(name) {
            return 0.4;
        }
        let own = vec![Token::command(name, self.place)];
        self.amount(&own)
    }
}

/// Абзац колонтитула без отступа.
fn bare() -> Paragraph {
    Paragraph {
        look: ParagraphLook {
            first: Some(0),
            align: Some(Align::Start),
            ..ParagraphLook::default()
        },
        ..Paragraph::default()
    }
}
