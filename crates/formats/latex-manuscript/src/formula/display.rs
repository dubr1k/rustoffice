//! Отдельные формулы: одна или несколько строк, с номерами и без них.

use std::sync::Arc;

use ro_manuscript::{
    Align, Block, Cell, Paragraph, ParagraphLook, Piece, Row as TableRow, Table, VerticalAlign,
};

use super::breadth::measure;
use super::normal::RowMarks;
use crate::engine::Engine;
use crate::measure::twips;
use crate::token::{Kind, Token, split, trim};

/// Строка формулы: части между знаками `&` и её номер.
struct Line {
    cells: Vec<String>,
    source: Vec<Token>,
    number: Option<String>,
    labels: Vec<String>,
}

impl Engine<'_> {
    /// Ставит формулу между абзацами. Имя окружения решает, как она делится на
    /// строки и где стоят номера.
    pub(crate) fn display(&mut self, name: &str, tokens: Vec<Token>) {
        if !self.in_body || trim(&tokens).is_empty() {
            return;
        }
        if self.flow.is_inline {
            return self.inline_formula(tokens);
        }
        let base = name.trim_end_matches('*');
        let is_numbered = !name.ends_with('*');
        let rows = match base {
            "equation" => vec![tokens],
            _ => split(&tokens, |token| token.is_command("\\")),
        };
        let mut lines = Vec::new();
        for (index, own) in rows.into_iter().enumerate() {
            // После `\\` бывают звёздочка и расстояние до следующей строки.
            let own = if index > 0 { after_break(&own) } else { &own };
            let own = trim(own);
            if own.is_empty() {
                continue;
            }
            lines.push(self.line(base, own));
        }
        // У одной формулы в несколько строк номер один, у последней строки.
        let is_single = matches!(base, "equation" | "multline");
        let count = lines.len();
        for (index, line) in lines.iter_mut().enumerate() {
            let marks = std::mem::take(&mut line.1);
            let is_wanted = is_numbered && !marks.is_silent && (!is_single || index + 1 == count);
            line.0.labels = marks.labels;
            line.0.number = match marks.tag {
                Some(tag) => {
                    let bare = tag.trim_start_matches('(').trim_end_matches(')');
                    self.scope.mark = Some((bare.to_owned(), "equation".into()));
                    Some(tag)
                }
                None if is_wanted => Some(self.equation_number()),
                None => None,
            };
            if line.0.number.is_some() {
                for name in std::mem::take(&mut line.0.labels) {
                    self.label(&name);
                }
            }
        }
        let mut lines: Vec<Line> = lines.into_iter().map(|(line, _)| line).collect();
        let space = twips(self.length("abovedisplayskip").unwrap_or(10.0));
        self.settle_item();
        self.interrupt();
        self.flow.before = self.flow.before.max(space);
        if lines.iter().all(|line| line.number.is_none()) {
            self.unnumbered(base, &lines);
        } else {
            if base == "multline" {
                join(&mut lines);
            }
            self.numbered_rows(base, lines);
        }
        self.flow.before = twips(self.length("belowdisplayskip").unwrap_or(10.0));
        self.flow.is_tight = true;
    }

    fn line(&mut self, base: &str, tokens: &[Token]) -> (Line, RowMarks) {
        let is_aligned = matches!(base, "align" | "alignat" | "flalign" | "eqnarray");
        let parts = match is_aligned {
            true => split(tokens, |token| token.kind == Kind::Cell),
            false => vec![tokens.to_vec()],
        };
        self.row = RowMarks::default();
        let mut cells: Vec<String> = parts.into_iter().map(|part| self.normal(part)).collect();
        if base == "eqnarray" && cells.len() > 2 {
            // Знак посередине переходит к правой части.
            let right = cells.split_off(1).join(" ");
            cells.push(right);
        }
        let line = Line {
            cells,
            source: tokens.to_vec(),
            number: None,
            labels: Vec::new(),
        };
        (line, std::mem::take(&mut self.row))
    }

    /// Следующий номер уравнения в скобках.
    fn equation_number(&mut self) -> String {
        self.step("equation");
        let number = match &self.parent {
            Some((parent, _)) => {
                let letter = crate::count::Digits::LowerLetter.write(self.value("equation"));
                format!("{parent}{letter}")
            }
            None => self.shown("equation"),
        };
        self.scope.mark = Some((number.clone(), "equation".into()));
        format!("({number})")
    }

    /// Формулы без номеров — одно уравнение в своём абзаце.
    fn unnumbered(&mut self, base: &str, lines: &[Line]) {
        let is_plain = matches!(base, "equation" | "gather" | "multline");
        let text = match lines {
            [line] => line.cells.join(" "),
            lines => {
                let kind = if is_plain { "gathered" } else { "aligned" };
                let rows: Vec<String> = lines.iter().map(|line| line.cells.join("&")).collect();
                format!("\\begin{{{kind}}}{}\\end{{{kind}}}", rows.join("\\\\ "))
            }
        };
        let source: Vec<Token> = lines.iter().flat_map(|line| line.source.clone()).collect();
        let side = self.formula_side();
        let mut paragraph = self.formula_paragraph(side);
        paragraph.pieces = std::mem::take(&mut self.flow.marks);
        let pieces = self.equation_pieces(text, &source, side);
        paragraph.pieces.extend(pieces);
        self.block(Block::Paragraph(paragraph));
    }

    fn formula_paragraph(&mut self, side: Align) -> Paragraph {
        let mut paragraph = self.paragraph();
        paragraph.look.align = Some(side);
        paragraph.look.first = Some(0);
        paragraph
    }

    fn equation_pieces(&mut self, text: String, source: &[Token], side: Align) -> Vec<Piece> {
        match self.equation(text) {
            Ok(equation) => vec![Piece::Equation(Arc::new(equation), Some(side))],
            Err(error) => {
                self.notice(crate::NoticeKind::Formula(Box::new(error)));
                let look = ro_manuscript::TextLook {
                    font: Some(self.faces.mono.clone()),
                    ..Default::default()
                };
                let text = crate::token::source(trim(source)).replace("\n\n", " ");
                vec![Piece::Text(text, look)]
            }
        }
    }

    /// Формулы с номерами стоят в таблице без линий: так номер держится у
    /// правого края, а формула посередине в любой программе.
    fn numbered_rows(&mut self, base: &str, lines: Vec<Line>) {
        let columns = lines.iter().map(|line| line.cells.len()).max().unwrap_or(1);
        let is_aligned = columns > 1 && !matches!(base, "equation" | "gather" | "multline");
        let mut rows = Vec::new();
        let mut wide = vec![0.0_f32; columns];
        for line in &lines {
            let mut own = Vec::new();
            let cells = match is_aligned {
                true => line.cells.clone(),
                false => vec![line.cells.join(" ")],
            };
            for (index, text) in cells.into_iter().enumerate() {
                let side = match (is_aligned, index % 2) {
                    (false, _) => Align::Center,
                    (true, 0) => Align::End,
                    (true, _) => Align::Start,
                };
                if text.trim().is_empty() {
                    own.push((side, Vec::new()));
                    continue;
                }
                let pieces = self.equation_pieces(text, &line.source, side);
                if let Some(Piece::Equation(equation, _)) = pieces.first() {
                    wide[index] = wide[index].max(measure(equation));
                }
                own.push((side, pieces));
            }
            rows.push(own);
        }
        let room = self.width();
        let side = twips(self.em() * 3.5).min(room / 4);
        let inner = room - 2 * side;
        let widths = match is_aligned {
            true => columns_of(inner, &wide, self.em()),
            false => vec![inner],
        };
        let mut marks = std::mem::take(&mut self.flow.marks);
        let before = std::mem::take(&mut self.flow.before);
        let gap = twips(self.em() * 0.3);
        let mut table = Table {
            widths: [&[side], widths.as_slice(), &[side]].concat(),
            rows: Vec::new(),
            align: None,
            indent: self.scope.start,
            margins: Some([gap, 0, gap, 0]),
        };
        for (mut row, line) in rows.into_iter().zip(lines) {
            if is_aligned {
                row.resize_with(columns, || (Align::Start, Vec::new()));
            }
            let mut cells = vec![self.formula_cell(Align::Start, Vec::new())];
            for (side, pieces) in row {
                cells.push(self.formula_cell(side, pieces));
            }
            // Закладки меток стоят у номера.
            let mut number = std::mem::take(&mut marks);
            let text = line.number.unwrap_or_default();
            ro_manuscript::push(&mut number, &text, &Default::default());
            cells.push(self.formula_cell(Align::End, number));
            table.rows.push(TableRow {
                cells,
                ..TableRow::default()
            });
        }
        // Промежуток перед таблицей хранит абзац над ней.
        if let Some(paragraph) = self.flow.last_paragraph() {
            let after = paragraph.look.after.unwrap_or(0);
            paragraph.look.after = Some(after.max(before / 2));
        }
        self.flow.is_tight = false;
        self.block(Block::Table(table));
    }

    fn formula_cell(&mut self, side: Align, pieces: Vec<Piece>) -> Cell {
        let paragraph = Paragraph {
            look: ParagraphLook {
                align: Some(side),
                first: Some(0),
                ..ParagraphLook::default()
            },
            pieces,
            origin: self.origin(),
            ..Paragraph::default()
        };
        Cell {
            columns: 1,
            align: VerticalAlign::Center,
            blocks: vec![Block::Paragraph(paragraph)],
            ..Cell::default()
        }
    }
}

/// Строка без звёздочки и расстояния, которые стоят сразу после `\\`.
fn after_break(tokens: &[Token]) -> &[Token] {
    let tokens = match tokens.first().map(|own| &own.kind) {
        Some(Kind::Char('*')) => &tokens[1..],
        _ => tokens,
    };
    if tokens.first().is_none_or(|own| own.kind != Kind::Char('[')) {
        return tokens;
    }
    let end = tokens.iter().position(|own| own.kind == Kind::Char(']'));
    end.map_or(tokens, |end| &tokens[end + 1..])
}

/// Складывает строки `multline` в одну формулу с номером последней.
fn join(lines: &mut Vec<Line>) {
    let Some(last) = lines.last_mut() else {
        return;
    };
    let number = last.number.take();
    let rows: Vec<String> = lines.iter().map(|line| line.cells.join(" ")).collect();
    let text = match rows.as_slice() {
        [row] => row.clone(),
        rows => format!("\\begin{{gathered}}{}\\end{{gathered}}", rows.join("\\\\ ")),
    };
    let source = lines.iter().flat_map(|line| line.source.clone()).collect();
    *lines = vec![Line {
        cells: vec![text],
        source,
        number,
        labels: Vec::new(),
    }];
}

/// Ширина колонок: пары стоят посередине, а знаки равенства — друг под другом.
fn columns_of(room: i32, wide: &[f32], em: f64) -> Vec<i32> {
    let letter = twips(em * 0.55) as f32;
    let own: Vec<f32> = wide.iter().map(|count| (count + 1.5) * letter).collect();
    let total: f32 = own.iter().sum();
    let room = room as f32;
    let widths: Vec<f32> = match total < room {
        true => {
            // Остаток делится между левым и правым краем.
            let rest = (room - total) / 2.0;
            let last = own.len() - 1;
            let part = |(index, own): (usize, &f32)| {
                own + f32::from(u8::from(index == 0)) * rest
                    + f32::from(u8::from(index == last)) * rest
            };
            own.iter().enumerate().map(part).collect()
        }
        false => own.iter().map(|own| own / total * room).collect(),
    };
    widths.iter().map(|own| own.max(100.0) as i32).collect()
}
