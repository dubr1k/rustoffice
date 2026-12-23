//! Таблицы: `tabular`, `tabularx`, `longtable` и линии `booktabs`.

mod cells;
mod columns;
mod widths;

use ro_manuscript::{Align, Block, Cell, Edge, Merge, Paragraph, Row, Table};

pub(crate) use columns::Column;
pub(crate) use widths::natural;

use crate::NoticeKind;
use crate::engine::Engine;
use crate::measure::twips;
use crate::token::{Kind, Token, split, trim};

/// Строк в одной таблице.
const MAX_ROWS: usize = 10_000;

/// Линия над строкой: столбцы от первого до последнего и толщина.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rule {
    from: usize,
    to: usize,
    /// В восьмых долях пункта.
    width: u16,
}

/// Строка до сборки таблицы.
#[derive(Default)]
struct Line {
    rules: Vec<Rule>,
    cells: Vec<cells::Ready>,
    fill: Option<[u8; 3]>,
    /// Промежуток под строкой из `\\[2mm]`.
    space: i32,
}

/// Чем заканчивается повторяемая часть `longtable`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Border {
    FirstHead,
    Head,
    Foot,
    LastFoot,
}

impl Engine<'_> {
    pub(crate) fn table_command(&mut self, name: &str) -> bool {
        match name {
            "newcolumntype" => self.new_column(),
            "makecell" | "thead" | "shortstack" | "makecell*" => {
                self.star();
                self.optional();
                let place = self.place;
                let mut tokens = vec![Token::new(Kind::Open, place)];
                tokens.extend(self.required());
                tokens.push(Token::new(Kind::Close, place));
                self.mouth.push(tokens);
            }
            "arraybackslash" => {}
            "extracolsep" => {
                self.required();
            }
            "arrayrulecolor" | "rowcolors" | "hiderowcolors" | "showrowcolors" => {
                if name == "rowcolors" {
                    self.star();
                    self.optional();
                    self.required();
                    self.required();
                    self.required();
                } else if name == "arrayrulecolor" {
                    self.color();
                }
            }
            "setcellgapes" | "makegapedcells" | "nogapedcells" => {
                if name == "setcellgapes" {
                    self.optional();
                    self.required();
                }
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn begin_table(&mut self, name: &str) -> bool {
        let base = name.trim_end_matches('*');
        let is_known = matches!(
            base,
            "tabular" | "tabularx" | "tabulary" | "longtable" | "supertabular" | "xltabular"
        );
        if !is_known && name != "array" {
            return false;
        }
        let has_width = matches!(base, "tabularx" | "tabulary" | "xltabular") || name == "tabular*";
        let mut whole = None;
        if has_width {
            let width = self.required();
            whole = Some(twips(self.amount(&width)).clamp(200, self.width().max(200)));
        }
        self.optional();
        let spec = self.required();
        let columns = self.read_columns(&spec);
        let body = self.environment_body();
        if self.in_body {
            let is_long = matches!(base, "longtable" | "xltabular");
            self.table(columns, &body, whole, is_long);
        }
        self.close();
        true
    }

    fn table(
        &mut self,
        mut columns: Vec<Column>,
        body: &[Token],
        whole: Option<i32>,
        is_long: bool,
    ) {
        if self.flow.is_inline {
            self.notice(NoticeKind::Approximate("tabular".to_owned()));
            let is_border = |own: &Token| own.kind == Kind::Cell || own.is_command("\\");
            for part in split(body, is_border) {
                let text = self.flat(&part);
                self.write(&text);
                self.flow.space(&self.scope.look);
            }
            return;
        }
        if columns.is_empty() {
            columns.push(Column::default());
        }
        self.settle_item();
        self.interrupt();
        let align = match (is_long, self.scope.align) {
            (true, None | Some(Align::Justify)) => Some(Align::Center),
            (_, align) => align.filter(|own| *own != Align::Justify),
        };
        // Ячейки начинают с обычного вида: отступы и край задаёт таблица.
        let indent = std::mem::take(&mut self.scope.start);
        self.scope.end = 0;
        self.scope.align = None;
        self.scope.first = Some(0);
        let mut lines = Vec::new();
        let mut heads = 0;
        for part in split(body, |own| {
            own.is_command("\\") || own.is_command("tabularnewline")
        }) {
            if lines.len() >= MAX_ROWS {
                self.stop_endless();
                break;
            }
            self.table_line(&part, &mut columns, &mut lines, &mut heads);
        }
        // После последнего `\\` остаётся строка только с линиями.
        let last = match lines.last() {
            Some(line) if line.cells.is_empty() => lines.pop().map(|line| line.rules),
            _ => None,
        };
        let size = columns.len();
        let mut table = self.build(lines, &columns, whole, heads);
        for rule in last.unwrap_or_default() {
            if let Some(row) = table.rows.last_mut() {
                draw(row, rule, 2);
            }
        }
        self.scope.start = indent;
        if table.rows.is_empty() {
            return;
        }
        (table.align, table.indent) = (align, indent);
        debug_assert_eq!(table.widths.len(), size);
        self.block(Block::Table(table));
        self.interrupt();
    }

    /// Читает строку. Перед ячейками в ней бывают линии и команды таблицы.
    fn table_line(
        &mut self,
        tokens: &[Token],
        columns: &mut Vec<Column>,
        lines: &mut Vec<Line>,
        heads: &mut usize,
    ) {
        let mut line = Line::default();
        let mut tokens = tokens.to_vec();
        if !lines.is_empty() {
            let (space, rest) = after_break(&tokens);
            let space = self.amount(&space);
            tokens = rest;
            if let Some(above) = lines.last_mut() {
                above.space = twips(space).max(0);
            }
        }
        tokens.push(Token::new(Kind::Stop, self.place));
        self.mouth.push(tokens);
        while let Some(token) = self.next() {
            match &token.kind {
                Kind::Space | Kind::Par => continue,
                Kind::Command(name) => {
                    let name = name.clone();
                    if let Some(border) = border(&name) {
                        self.divide(border, line.rules.split_off(0), lines, heads);
                        continue;
                    }
                    if self.row_command(&name, &mut line, columns.len()) || self.expand(&token) {
                        continue;
                    }
                }
                _ => {}
            }
            self.mouth.back(token);
            break;
        }
        let rest = self.until(|_| false);
        self.next();
        if !trim(&rest).is_empty() || rest.iter().any(|own| own.kind == Kind::Cell) {
            let mut at = 0;
            for part in split(&rest, |own| own.kind == Kind::Cell) {
                // Лишние ячейки LaTeX считает ошибкой, но текст в них есть.
                if at >= columns.len() && columns.len() < columns::MAX_COLUMNS {
                    columns.push(Column::default());
                }
                let cell = self.cell(&part, columns, at);
                at += cell.columns;
                line.cells.push(cell);
            }
        }
        let has_content = !line.cells.is_empty() || !line.rules.is_empty();
        if has_content {
            lines.push(line);
        }
    }

    /// Команда между строками.
    fn row_command(&mut self, name: &str, line: &mut Line, count: usize) -> bool {
        let last = count.saturating_sub(1);
        let mut rule = |width| {
            line.rules.push(Rule {
                from: 0,
                to: last,
                width,
            });
        };
        match name {
            "hline" | "firsthline" | "lasthline" => rule(4),
            "Xhline" | "specialrule" => {
                self.required();
                rule(8);
                if name == "specialrule" {
                    self.required();
                    self.required();
                }
            }
            "toprule" | "bottomrule" | "midrule" => {
                rule(if name == "midrule" { 4 } else { 8 });
                self.optional();
            }
            "cline" | "cmidrule" | "cdashline" => {
                self.optional();
                if self.sign('(') {
                    self.until(|own| own.kind == Kind::Char(')'));
                }
                let range = self.name();
                let mut ends = range.split('-').map(|own| own.trim().parse::<usize>());
                let from = ends.next().and_then(Result::ok).unwrap_or(1).max(1) - 1;
                let to = ends.next().and_then(Result::ok).unwrap_or(from + 1).max(1) - 1;
                line.rules.push(Rule {
                    from,
                    to: to.min(last),
                    width: 4,
                });
            }
            "hhline" | "noalign" => {
                self.required();
                if name == "hhline" {
                    rule(4);
                }
            }
            "hdashline" => {
                self.optional();
                rule(4);
            }
            "addlinespace" | "morecmidrules" => {
                self.optional();
            }
            "rowcolor" => {
                line.fill = self.color();
                self.optional();
                self.optional();
            }
            "rowfont" => {
                self.optional();
                self.required();
            }
            "caption" | "captionof" | "label" => {
                self.built_in(name);
            }
            "tablehead" | "tabletail" | "tablefirsthead" | "tablelasttail" => {
                self.required();
            }
            "pagebreak" | "nopagebreak" | "newpage" => {
                self.optional();
            }
            _ => return false,
        }
        true
    }

    /// Граница повторяемой части. Из двух шапок остаётся первая: в Word она
    /// одна на все страницы. Нижние строки, кроме последней, пропадают.
    fn divide(
        &mut self,
        border: Border,
        rules: Vec<Rule>,
        lines: &mut Vec<Line>,
        heads: &mut usize,
    ) {
        if !rules.is_empty() {
            lines.push(Line {
                rules,
                ..Line::default()
            });
        }
        match border {
            Border::FirstHead => *heads = lines.len(),
            Border::Head if *heads > 0 => lines.truncate(*heads),
            Border::Head => *heads = lines.len(),
            Border::Foot | Border::LastFoot => lines.truncate(*heads),
        }
    }

    fn build(
        &mut self,
        lines: Vec<Line>,
        columns: &[Column],
        whole: Option<i32>,
        heads: usize,
    ) -> Table {
        let padding = twips(self.length("tabcolsep").unwrap_or(6.0));
        let em = self.em();
        let mut natural = vec![0; columns.len()];
        for cell in lines.iter().flat_map(|line| &line.cells) {
            if cell.columns == 1
                && let Some(own) = natural.get_mut(cell.at)
            {
                *own = (*own).max(widths::natural(&cell.blocks, em) + 2 * padding);
            }
        }
        // Общий заголовок бывает шире своих столбцов.
        for cell in lines.iter().flat_map(|line| &line.cells) {
            let end = (cell.at + cell.columns).min(natural.len());
            if cell.columns > 1 && cell.at < end {
                let own = widths::natural(&cell.blocks, em) + 2 * padding;
                let rest = own - natural[cell.at..end].iter().sum::<i32>();
                if rest > 0 {
                    natural[end - 1] += rest;
                }
            }
        }
        let room = self.width();
        let widths = widths::share(columns, &natural, 2 * padding, room, whole);
        let stretch = self.word_number("arraystretch").unwrap_or(1.0);
        let gap = twips(1.5 * stretch + (stretch - 1.0).max(0.0) * em * 0.6);
        let mut table = Table {
            widths,
            margins: Some([gap, padding, gap, padding]),
            ..Table::default()
        };
        let mut rules: Vec<Rule> = Vec::new();
        // Сколько строк занимает каждая ячейка.
        let mut spans = Vec::new();
        for (index, line) in lines.into_iter().enumerate() {
            rules.extend(line.rules);
            if line.cells.is_empty() {
                continue;
            }
            let mut row = Row {
                is_heading: index < heads,
                ..Row::default()
            };
            let mut at = 0;
            spans.push(line.cells.iter().map(|cell| cell.rows).collect());
            for cell in line.cells {
                at = cell.at + cell.columns;
                row.cells.push(cell.into_cell(columns, line.fill));
            }
            while at < columns.len() {
                row.cells
                    .push(cells::Ready::empty(at).into_cell(columns, line.fill));
                at += 1;
            }
            if line.space > 0 {
                let size = twips(em * 1.2) + 2 * gap + line.space;
                row.height = Some((size, false));
            }
            for rule in rules.drain(..) {
                draw(&mut row, rule, 0);
                if let Some(above) = table.rows.last_mut() {
                    draw(above, rule, 2);
                }
            }
            table.rows.push(row);
        }
        join_rows(&mut table, &spans);
        // Линии после последней строки.
        for rule in rules {
            if let Some(row) = table.rows.last_mut() {
                draw(row, rule, 2);
            }
        }
        table
    }

    /// Число из команды документа, например `\arraystretch`.
    fn word_number(&mut self, name: &str) -> Option<f64> {
        if !self.macros.contains_key(name) {
            return None;
        }
        let word = self.word(name).replace(',', ".");
        word.parse().ok().map(|own: f64| own.clamp(0.5, 5.0))
    }
}

/// Проводит линию по стороне ячеек: 0 — сверху, 2 — снизу.
fn draw(row: &mut Row, rule: Rule, side: usize) {
    let mut at = 0;
    for cell in &mut row.cells {
        let end = at + cell.columns.max(1);
        if at <= rule.to && end > rule.from {
            cell.edges[side] = Some(line(rule.width));
        }
        at = end;
    }
}

fn line(width: u16) -> Edge {
    Edge {
        width,
        ..Edge::default()
    }
}

/// Продолжает ячейки `\multirow` в строках ниже.
fn join_rows(table: &mut Table, spans: &[Vec<usize>]) {
    let mut open: Vec<(usize, usize, usize)> = Vec::new();
    for (row, spans) in table.rows.iter_mut().zip(spans) {
        let mut at = 0;
        let mut next = Vec::new();
        for (index, cell) in row.cells.iter_mut().enumerate() {
            let above = open.iter().find(|(place, ..)| *place == at);
            if let Some((_, columns, rows)) = above.copied()
                && cell.columns == columns
                && cell.merge == Merge::None
                && is_blank(cell)
            {
                cell.merge = Merge::Below;
                cell.blocks.clear();
                if rows > 1 {
                    next.push((at, columns, rows - 1));
                }
            } else if let Some(rows) = spans.get(index).filter(|rows| **rows > 1) {
                cell.merge = Merge::Start;
                next.push((at, cell.columns, rows - 1));
            }
            at += cell.columns.max(1);
        }
        open = next;
    }
}

fn is_blank(cell: &Cell) -> bool {
    cell.blocks.iter().all(|block| match block {
        Block::Paragraph(paragraph) => paragraph.pieces.is_empty(),
        Block::Table(_) => false,
    })
}

fn border(name: &str) -> Option<Border> {
    Some(match name {
        "endfirsthead" => Border::FirstHead,
        "endhead" => Border::Head,
        "endfoot" => Border::Foot,
        "endlastfoot" => Border::LastFoot,
        _ => return None,
    })
}

/// Отделяет `*` и `[2mm]` после `\\`.
fn after_break(tokens: &[Token]) -> (Vec<Token>, Vec<Token>) {
    let tokens = match tokens.first().map(|own| &own.kind) {
        Some(Kind::Char('*')) => &tokens[1..],
        _ => tokens,
    };
    if tokens
        .first()
        .is_some_and(|own| own.kind == Kind::Char('['))
        && let Some(end) = tokens.iter().position(|own| own.kind == Kind::Char(']'))
    {
        return (tokens[1..end].to_vec(), tokens[end + 1..].to_vec());
    }
    (Vec::new(), tokens.to_vec())
}

/// Пустая ячейка тоже хранит абзац.
fn empty() -> Vec<Block> {
    vec![Block::Paragraph(Paragraph::default())]
}
