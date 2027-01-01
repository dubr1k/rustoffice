//! Структура документа: абзацы, таблицы, разделы.

use std::collections::{BTreeMap, HashMap};

use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::Phrase;
use ro_opc::ns;
use ro_writer::{
    CellMargins, CommentId, ListMark, Paragraph, ParagraphId, Place, RevisionKind, RevisionMark,
    Table, TableLine,
};

use super::inline::InlineReader;
use super::links::Links;
use super::properties::{length, list, paragraph_format};
use super::styles::{Styles, Theme};
use super::{attribute, child_value, table_styles, toggle};
use crate::DocxError;
use crate::comments::Discussion;
use crate::comments::ranges::Ranges;
use crate::source::{Source, SourceParagraph, SourceTable};

pub(crate) struct Body {
    pub paragraphs: Vec<Paragraph>,
    pub tables: Vec<Table>,
    /// Абзацы, у которых начинаются обсуждения.
    pub comments: HashMap<CommentId, ParagraphId>,
    pub source: Source,
    pub notices: Vec<Phrase>,
}

struct Reader<'a> {
    tree: &'a XmlTree,
    styles: &'a Styles,
    inline: InlineReader<'a>,
    paragraphs: Vec<Paragraph>,
    sources: Vec<SourceParagraph>,
    tables: Vec<Table>,
    grids: Vec<SourceTable>,
    notices: Vec<Phrase>,
}

pub(crate) fn read(
    tree: XmlTree,
    links: &Links,
    theme: &Theme,
    styles: &Styles,
    discussion: &Discussion,
) -> Result<Body, DocxError> {
    let root = tree.root();
    // Абзацы колонтитула лежат прямо в корне.
    let is_band = ["hdr", "ftr"]
        .iter()
        .any(|name| tree.is(root, ns::WORD, name));
    let body = match is_band {
        true => root,
        false => tree
            .child(root, ns::WORD, "body")
            .ok_or_else(|| DocxError::NotDocument(tree.qualified_name(root).to_owned()))?,
    };
    let mut reader = Reader {
        tree: &tree,
        styles,
        inline: InlineReader::new(
            &tree,
            (links, theme, styles),
            Ranges::new(&tree, discussion),
        ),
        paragraphs: Vec::new(),
        sources: Vec::new(),
        tables: Vec::new(),
        grids: Vec::new(),
        notices: Vec::new(),
    };
    reader.blocks(body, Place::Body);
    let Reader {
        inline,
        grids,
        paragraphs,
        sources,
        tables,
        notices,
        ..
    } = reader;
    let inline = inline.finish();
    Ok(Body {
        paragraphs,
        tables,
        comments: inline.comments,
        notices,
        source: Source {
            tables: grids,
            paragraphs: sources,
            objects: inline.objects,
            links: inline.links,
            revisions: inline.revisions,
            comments: Vec::new(),
            sections: Vec::new(),
            stories: BTreeMap::new(),
            tree,
        },
    })
}

impl Reader<'_> {
    fn blocks(&mut self, parent: NodeId, place: Place) {
        for node in self.tree.elements(parent) {
            if self.tree.namespace(node) != ns::WORD {
                continue;
            }
            match self.tree.local_name(node) {
                "p" => self.paragraph(node, place),
                "tbl" => self.table(node, place),
                "sdt" => {
                    if let Some(content) = self.tree.child(node, ns::WORD, "sdtContent") {
                        self.blocks(content, place);
                    }
                }
                "customXml" | "ins" | "del" | "moveFrom" | "moveTo" => self.blocks(node, place),
                "altChunk" => self.notices.push(Phrase::new(
                    "Вложенный документ сохраняется, но не показывается",
                    "An embedded document chunk is preserved but not shown",
                )),
                _ => {}
            }
        }
    }

    fn paragraph(&mut self, node: NodeId, place: Place) {
        let tree = self.tree;
        let properties = tree.child(node, ns::WORD, "pPr");
        let name = properties.and_then(|node| child_value(tree, node, "pStyle"));
        // Абзац с пропавшим стилем Word показывает обычным.
        let own = name.and_then(|name| {
            let mut all = self.styles.styles.iter();
            all.find(|known| known.id == *name)
        });
        let style = own.map(|own| own.id.clone());
        let from_style = || own.and_then(|own| own.list.clone());
        let list = match properties.and_then(|node| list(tree, node)) {
            Some((list, _)) if list == "0" => None,
            Some((list, level)) => Some((list, level.unwrap_or(0))),
            None => from_style(),
        };
        let format = paragraph_format(tree, properties);
        let (content, runs) = self.inline.paragraph(node);
        let index = self.paragraphs.len() as u32;
        self.inline
            .comments
            .paragraph(ParagraphId(index), tree.span(node).end);
        let mut paragraph = Paragraph::new(ParagraphId(index), "");
        paragraph.place = place;
        paragraph.style = style.clone();
        paragraph.list = list.clone().map(|(list, level)| ListMark {
            list,
            level,
            label: String::new(),
            number: 0,
        });
        paragraph.content = content.clone();
        paragraph.origin = Some(index);
        paragraph.mark = properties.and_then(|node| mark(tree, node));
        self.sources.push(SourceParagraph {
            node,
            properties,
            content,
            place,
            style,
            format: format.clone(),
            list,
            section: None,
            mark: paragraph.mark.clone(),
            runs,
        });
        paragraph.format = format;
        self.paragraphs.push(paragraph);
    }

    fn table(&mut self, node: NodeId, place: Place) {
        let tree = self.tree;
        let widths: Vec<u32> = tree
            .child(node, ns::WORD, "tblGrid")
            .map(|grid| {
                tree.children_named(grid, ns::WORD, "gridCol")
                    .map(|column| length(tree, column, "w").unwrap_or(0).max(0) as u32)
                    .collect()
            })
            .unwrap_or_default();
        let table = self.tables.len() as u32;
        let properties = tree.child(node, ns::WORD, "tblPr");
        let edges = table_styles::table(tree, node, &self.styles.tables);
        let mut margins = edges
            .style
            .as_ref()
            .map(|style| style.margins)
            .unwrap_or_default();
        if let Some(listed) = properties.and_then(|node| tree.child(node, ns::WORD, "tblCellMar")) {
            margins = table_styles::margins(tree, listed, margins);
        } else if edges.style.is_none()
            && properties
                .and_then(|node| tree.child(node, ns::WORD, "tblStyle"))
                .is_none()
        {
            // При отсутствии стиля и полей Word для Mac 16.118.1 сам
            // записывает по 10 твипов слева и справа при пересохранении.
            margins = CellMargins([10, 0, 10, 0]);
        }
        let indent = properties
            .and_then(|node| tree.child(node, ns::WORD, "tblInd"))
            .and_then(|node| length(tree, node, "w"))
            .map_or(0, |value| value.clamp(-2880, 14_400));
        self.grids.push(SourceTable {
            node,
            widths: widths.clone(),
            spans: BTreeMap::new(),
        });
        self.tables.push(Table {
            borders: super::borders::read(tree, node),
            border_styles: super::borders::styles(tree, node),
            edges,
            place,
            widths,
            margins,
            indent,
            align: properties
                .and_then(|node| super::properties::alignment(tree, node))
                .unwrap_or_default(),
            origin: Some(table),
            ..Table::default()
        });
        let first = self.sources.len();
        let mut row = 0;
        let mut columns = 0;
        // Начало и ширина вертикальных объединений предыдущей строки.
        let mut merges: HashMap<u32, (u32, u32)> = HashMap::new();
        let mut rows = Vec::new();
        collect(tree, node, "tr", &mut rows);
        let mut lines = Vec::new();
        for node in rows {
            let properties = tree.child(node, ns::WORD, "trPr");
            lines.push(TableLine {
                is_heading: properties.and_then(|node| toggle(tree, node, "tblHeader"))
                    == Some(true),
                ..TableLine::original(row)
            });
            let known = &mut self.tables[table as usize];
            known.border_overrides |= tree.child(node, ns::WORD, "tblPrEx").is_some();
            if let Some(own) = table_styles::row(tree, node) {
                known.edges.rows.insert(row, own);
            }
            if let Some(height) = table_styles::height(tree, node) {
                known.edges.heights.insert(row, height);
            }
            let mut row_margins = margins;
            if let Some(own) = tree.path(node, ns::WORD, &["tblPrEx", "tblCellMar"]) {
                row_margins = table_styles::margins(tree, own, margins);
                known.edges.row_margins.insert(row, row_margins);
            }
            let number = |node: Option<NodeId>, name: &str| {
                node.and_then(|node| child_value(tree, node, name))
                    .and_then(|value| value.parse::<u32>().ok())
            };
            let mut column = number(properties, "gridBefore").unwrap_or(0).min(1000);
            let mut cells = Vec::new();
            collect(tree, node, "tc", &mut cells);
            let mut next = HashMap::new();
            for cell in cells {
                let properties = tree.child(cell, ns::WORD, "tcPr");
                let span = number(properties, "gridSpan").unwrap_or(1).clamp(1, 1000);
                let merge = properties.and_then(|node| tree.child(node, ns::WORD, "vMerge"));
                let restarts = merge
                    .is_some_and(|node| attribute(tree, node, "val").as_deref() == Some("restart"));
                let known = &mut self.tables[table as usize];
                if let Some(own) = table_styles::cell(tree, cell) {
                    known.border_overrides = true;
                    known.edges.cells.insert((row, column), own);
                }
                if let Some(own) = table_styles::cell_look(tree, cell) {
                    known.edges.looks.insert((row, column), own);
                }
                if let Some(own) = properties.and_then(|node| tree.child(node, ns::WORD, "tcMar")) {
                    let cell = table_styles::margins(tree, own, row_margins);
                    known
                        .edges
                        .cell_margins
                        .entry(row)
                        .or_default()
                        .insert(column, cell);
                }
                let spans = &mut known.spans;
                // Продолжение допустимо лишь под теми же столбцами сетки.
                // Без начала показываем содержимое самостоятельной ячейки,
                // сохраняя исходную разметку и запрет структурных правок.
                if merge.is_some()
                    && !restarts
                    && let Some(&(first, width)) = merges.get(&column)
                    && width == span
                {
                    spans.insert((first, column), (row - first + 1, span));
                    next.insert(column, (first, span));
                } else {
                    if restarts {
                        next.insert(column, (row, span));
                    }
                    if span > 1 {
                        spans.insert((row, column), (1, span));
                    }
                    self.blocks(cell, Place::Cell { table, row, column });
                }
                column += span;
            }
            merges = next;
            columns = columns.max(column);
            row += 1;
        }
        let number = table as usize;
        let is_inside = |table: &&Table| matches!(table.place, Place::Cell { table, .. } if table as usize == number);
        let nested = self.tables[number..].iter().filter(is_inside).count() as u32;
        let table = &mut self.tables[number];
        table.nested = nested;
        self.grids[number].spans = table.spans.clone();
        table.rows = row;
        table.columns = columns;
        table.row_lines = lines;
        table.column_lines = (0..columns).map(TableLine::original).collect();
        table.protected_removal = !super::grid::is_removable(tree, node);
        table.protected_structure = !super::grid::is_regular(tree, node, columns);
        let direct: Vec<NodeId> = tree.children_named(node, ns::WORD, "tr").collect();
        table.protected_widths =
            direct.len() != row as usize || !super::grid::is_even(tree, &direct, columns);
        if !table.protected_structure {
            let own = self.sources.iter().enumerate().skip(first);
            let own = own.map(|(index, known)| (index, known.node));
            let ranges = super::grid::ranges(tree, own).into_iter();
            table.ranges = ranges
                .filter(|(from, to)| self.sources[*from].place != self.sources[*to].place)
                .map(|(from, to)| (ParagraphId(from as u32), ParagraphId(to as u32)))
                .collect();
        }
    }
}

/// Исправление конца абзаца. Его номер не совпадает с номерами охватов
/// текста: сам конец ничего не охватывает.
fn mark(tree: &XmlTree, properties: NodeId) -> Option<RevisionMark> {
    let look = tree.child(properties, ns::WORD, "rPr")?;
    let find = |names: [&str; 2], kind| {
        let node = names
            .iter()
            .find_map(|name| tree.child(look, ns::WORD, name))?;
        let text = |name| attribute(tree, node, name).unwrap_or_default();
        Some(RevisionMark {
            id: format!("¶{}", text("id")),
            kind,
            author: text("author"),
            created: text("date"),
            beneath: None,
        })
    };
    let inserted = find(["ins", "moveTo"], RevisionKind::Inserted);
    match find(["del", "moveFrom"], RevisionKind::Deleted) {
        Some(deleted) => Some(RevisionMark {
            beneath: inserted.map(Box::new),
            ..deleted
        }),
        None => inserted,
    }
}

/// Находит строки или ячейки, в том числе внутри полей содержимого.
pub(crate) fn collect(tree: &XmlTree, parent: NodeId, name: &str, output: &mut Vec<NodeId>) {
    for node in tree.elements(parent) {
        if tree.is(node, ns::WORD, name) {
            output.push(node);
        } else if ["sdt", "sdtContent", "customXml", "ins", "del"]
            .iter()
            .any(|wrapper| tree.is(node, ns::WORD, wrapper))
        {
            collect(tree, node, name, output);
        }
    }
}
