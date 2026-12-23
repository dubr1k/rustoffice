//! Оформление абзацев и линии рамок.

use ro_manuscript::{Align, Edge, Leading, Line, ParagraphLook, Stroke, Tab, TabAlign};

use super::Reader;
use super::state::Dest;
use super::table::Side;

/// Табуляция, у которой ещё нет места.
pub(super) const NO_TAB: Tab = Tab {
    place: 0,
    align: TabAlign::Start,
    leader: Line::None,
};

impl Reader {
    pub(super) fn paragraph_word(&mut self, word: &str, value: Option<i32>) -> bool {
        let number = value.unwrap_or_default();
        let is_on = value != Some(0);
        let fill = self.sheet.color(value);
        let look = &mut self.state.look;
        match word {
            "pard" => {
                *look = ParagraphLook::default();
                self.state.style = None;
                self.state.is_table = false;
                self.state.level = 1;
                self.tab = NO_TAB;
                self.side = None;
            }
            "s" if self.state.dest != Dest::Capture => self.state.style = value,
            "ql" => look.align = Some(Align::Start),
            "qc" => look.align = Some(Align::Center),
            "qr" => look.align = Some(Align::End),
            "qj" | "qd" => look.align = Some(Align::Justify),
            "li" | "lin" => look.start = Some(number),
            "ri" | "rin" => look.end = Some(number),
            "fi" => look.first = Some(number),
            "sb" => look.before = Some(number),
            "sa" => look.after = Some(number),
            "sl" => {
                // Без `\slmult1` число — высота строки, отрицательная точная.
                look.leading = match number {
                    0 => None,
                    value if value < 0 => Some(Leading::Exactly(-value)),
                    value => Some(Leading::AtLeast(value)),
                };
            }
            "slmult" => {
                if let (true, Some(Leading::AtLeast(value))) = (number == 1, look.leading) {
                    look.leading = Some(Leading::Lines(value));
                }
            }
            "keep" => look.keep_lines = Some(is_on),
            "keepn" => look.keep_next = Some(is_on),
            "pagebb" => look.page_break = Some(is_on),
            "widctlpar" => look.widow_control = Some(true),
            "nowidctlpar" => look.widow_control = Some(false),
            "widowctrl" => self.manuscript.paragraph.widow_control = Some(true),
            "contextualspace" => look.contextual = Some(is_on),
            "outlinelevel" => look.outline = Some(number.clamp(0, 9) as u8),
            "cbpat" => look.fill = fill,
            "tqr" => self.tab.align = TabAlign::End,
            "tqc" => self.tab.align = TabAlign::Center,
            "tqdec" => self.tab.align = TabAlign::Decimal,
            "tldot" | "tlmdot" => self.tab.leader = Line::Dots,
            "tlhyph" => self.tab.leader = Line::Dashes,
            "tlul" | "tlth" => self.tab.leader = Line::Solid,
            "tx" => {
                let mut tab = std::mem::replace(&mut self.tab, NO_TAB);
                tab.place = number;
                look.tabs.push(tab);
            }
            "brdrt" => self.side = Some(Side::Paragraph(0)),
            "brdrr" => self.side = Some(Side::Paragraph(1)),
            "brdrb" => self.side = Some(Side::Paragraph(2)),
            "brdrl" => self.side = Some(Side::Paragraph(3)),
            "box" => self.side = Some(Side::Box),
            "brdrbtw" | "brdrbar" | "chbrdr" => self.side = Some(Side::Nowhere),
            _ => return self.border(word, number),
        }
        true
    }

    /// Вид линии, которую назвало предыдущее слово.
    fn border(&mut self, word: &str, number: i32) -> bool {
        let color = self.sheet.color(Some(number));
        let stroke = match word {
            "brdrs" | "brdrhair" | "brdroutset" | "brdrinset" => Some(Stroke::Single),
            "brdrth" => Some(Stroke::Thick),
            "brdrdb" | "brdrtriple" => Some(Stroke::Double),
            "brdrdot" => Some(Stroke::Dotted),
            "brdrdash" | "brdrdashsm" | "brdrdashd" | "brdrdashdd" => Some(Stroke::Dashed),
            _ => None,
        };
        let change = move |edge: &mut Edge| match word {
            "brdrnone" | "brdrnil" => *edge = Edge::default(),
            // Толщина записана в двадцатых долях пункта.
            "brdrw" => edge.width = (number.clamp(1, 240) * 2 / 5).max(1) as u16,
            "brdrcf" => edge.color = color,
            "brsp" => edge.space = (number.clamp(0, 620) / 20) as u16,
            _ => {
                edge.stroke = stroke.unwrap_or_default();
                edge.width = edge.width.max(4);
            }
        };
        let is_known = stroke.is_some()
            || matches!(word, "brdrnone" | "brdrnil" | "brdrw" | "brdrcf" | "brsp");
        if !is_known {
            return false;
        }
        let apply = |place: &mut Option<Edge>| change(place.get_or_insert_default());
        let row = &mut self.rows[usize::from(self.state.is_nested)];
        match self.side {
            Some(Side::Paragraph(side)) => apply(&mut self.state.look.edges[side]),
            Some(Side::Box) => self.state.look.edges.iter_mut().for_each(apply),
            Some(Side::Cell(side)) => apply(&mut row.cell.edges[side]),
            Some(Side::Row(side)) => apply(&mut row.edges[side]),
            Some(Side::Nowhere) | None => {}
        }
        true
    }
}
