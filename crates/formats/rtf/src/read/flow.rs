//! Концы абзацев, ячеек, строк и отдельных текстов.

use ro_manuscript::{Block, Break, Flow, Paragraph, Piece};

use super::Reader;
use super::state::State;

impl Reader {
    pub(super) fn flow(&mut self) -> &mut Flow {
        // Основной текст не закрывается, поэтому список не бывает пустым.
        let last = self.flows.len() - 1;
        &mut self.flows[last]
    }

    /// Заканчивает абзац с оформлением указанного состояния.
    pub(super) fn end_paragraph(&mut self, state: &State) {
        let style = state
            .style
            .and_then(|style| self.sheet.styles.get(&(false, style)));
        let style = style.filter(|raw| !raw.style.is_default);
        let mut paragraph = Paragraph {
            style: style.map(|raw| raw.style.id.clone()),
            look: state.look.clone(),
            mark: state.text.clone(),
            pieces: Vec::new(),
            origin: None,
        };
        paragraph.look.list = paragraph.look.list.filter(|(list, _)| *list != usize::MAX);
        paragraph.mark.revision = None;
        let level = if state.is_table { state.level } else { 0 };
        let flow = self.flow();
        let (pieces, next) = std::mem::take(&mut flow.line).finish();
        paragraph.pieces = pieces;
        flow.line = next;
        flow.push(level, paragraph);
    }

    /// Заканчивает отдельный текст и возвращает его блоки.
    pub(super) fn leave(&mut self, inner: &State) -> Vec<Block> {
        if !self.flow().line.is_empty() || self.flow().blocks.is_empty() {
            self.end_paragraph(inner);
        }
        let mut flow = self.flows.pop().unwrap_or_default();
        if self.flows.is_empty() {
            self.flows.push(Flow::default());
        }
        flow.close_tables(0);
        flow.blocks
    }

    /// Концы абзацев, ячеек, строк, страниц и разделов.
    pub(super) fn movement(&mut self, word: &str) {
        if self.state.dest != super::Dest::Body {
            return;
        }
        let state = self.state.clone();
        match word {
            "par" => self.end_paragraph(&state),
            "line" | "softline" => self.flow().line.piece(Piece::Break(Break::Line)),
            "page" => self.flow().line.piece(Piece::Break(Break::Page)),
            "column" => self.flow().line.piece(Piece::Break(Break::Column)),
            "cell" | "nestcell" => {
                let level = if word == "cell" {
                    1
                } else {
                    state.level.max(2)
                };
                let state = State {
                    is_table: true,
                    level,
                    ..state
                };
                self.end_paragraph(&state);
                if let Some(table) = self.flow().tables.last_mut() {
                    table.end_cell();
                }
            }
            "row" | "nestrow" => {
                let level = if word == "row" { 1 } else { state.level.max(2) };
                let plan = self.rows[usize::from(word == "nestrow")].clone();
                let flow = self.flow();
                flow.close_tables(level);
                if let Some(table) = flow.tables.last_mut() {
                    table.end_row(plan);
                }
            }
            "sect" => self.end_section(&state),
            "chpgn" => {
                let line = &mut self.flow().line;
                line.begin();
                line.code("PAGE");
                line.separate();
                line.text("1", &state.text);
                line.end();
            }
            _ => {}
        }
    }
}
