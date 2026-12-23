//! Строение документа: какие абзацы и таблицы появились или исчезли.

use super::{Carried, Edit, Order};
use crate::{
    Axis, CellsContent, LineContent, Operation, Paragraph, ParagraphId, Place, TableContent,
};

/// Что операция сделала со строением.
#[derive(Debug, Default)]
pub(super) struct Shape {
    /// Места новых абзацев в готовом документе по возрастанию.
    pub added: Vec<usize>,
    /// Прежние места удалённых абзацев по возрастанию.
    pub removed: Vec<usize>,
    pub gone: Vec<ParagraphId>,
    tables: Tables,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Tables {
    #[default]
    Same,
    Added(usize),
    Removed(usize),
    /// Таблица с этим номером получила или потеряла строку или столбец.
    Line {
        table: usize,
        axis: Axis,
        index: u32,
        is_added: bool,
    },
    /// Ячейки таблицы перестроены.
    Rebuilt(usize),
}

impl Shape {
    pub fn of(step: &Edit) -> Self {
        use Operation as O;
        match (&step.forward, &step.back) {
            (O::Insert { index, .. }, _) => Self {
                added: vec![*index],
                ..Self::default()
            },
            (O::Remove { paragraph }, O::Insert { index, .. }) => Self {
                removed: vec![*index],
                gone: vec![*paragraph],
                ..Self::default()
            },
            (O::InsertTable(own), _) => Self {
                added: (own.at..own.at + own.paragraphs.len()).collect(),
                tables: Tables::Added(own.index),
                ..Self::default()
            },
            (O::RemoveTable(table), O::InsertTable(own)) => Self {
                removed: (own.at..own.at + own.paragraphs.len()).collect(),
                gone: ids(&own.paragraphs),
                tables: Tables::Removed(*table),
                ..Self::default()
            },
            (O::InsertLine(own), _) => Self {
                added: own.paragraphs.iter().map(|(at, _)| *at).collect(),
                tables: line(own, true),
                ..Self::default()
            },
            (O::RemoveLine { .. }, O::InsertLine(own)) => Self {
                removed: own.paragraphs.iter().map(|(at, _)| *at).collect(),
                gone: own.paragraphs.iter().map(|(_, own)| own.id).collect(),
                tables: line(own, false),
                ..Self::default()
            },
            (O::Cells(own), O::Cells(old)) => {
                let kept = ids(&own.paragraphs);
                let old = ids(&old.paragraphs);
                Self {
                    added: (own.at..own.at + own.paragraphs.len()).collect(),
                    removed: (own.at..own.at + own.count).collect(),
                    gone: old.into_iter().filter(|id| !kept.contains(id)).collect(),
                    tables: Tables::Rebuilt(own.index),
                }
            }
            _ => Self::default(),
        }
    }

    fn is_same(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.tables == Tables::Same
    }

    /// Место вставки абзаца после этой операции.
    fn index(&self, index: usize, order: Order) -> usize {
        let before = self.removed.iter().filter(|at| **at < index).count();
        let mut index = index - before;
        for at in &self.added {
            if *at < index || *at == index && order == Order::Second {
                index += 1;
            }
        }
        index
    }

    /// Новый номер таблицы. `None` — её больше нет.
    fn table(&self, table: usize) -> Option<usize> {
        match self.tables {
            Tables::Added(at) if at <= table => Some(table + 1),
            Tables::Removed(at) if at == table => None,
            Tables::Removed(at) if at < table => Some(table - 1),
            _ => Some(table),
        }
    }

    fn place(&self, place: Place) -> Option<Place> {
        let Place::Cell {
            table,
            mut row,
            mut column,
        } = place
        else {
            return Some(place);
        };
        if let Tables::Line {
            table: changed,
            axis,
            index,
            is_added,
        } = self.tables
            && changed == table as usize
        {
            let at = match axis {
                Axis::Rows => &mut row,
                Axis::Columns => &mut column,
            };
            match is_added {
                true => *at += u32::from(*at >= index),
                false if *at == index => return None,
                false => *at -= u32::from(*at > index),
            }
        }
        Some(Place::Cell {
            table: self.table(table as usize)? as u32,
            row,
            column,
        })
    }
}

fn ids(paragraphs: &[Paragraph]) -> Vec<ParagraphId> {
    paragraphs.iter().map(|own| own.id).collect()
}

fn line(own: &LineContent, is_added: bool) -> Tables {
    Tables::Line {
        table: own.table,
        axis: own.axis,
        index: own.index,
        is_added,
    }
}

/// `None` — чужая операция строения не меняла или своей это безразлично.
pub(super) fn carry(
    own: &Edit,
    over: &Edit,
    shape: &Shape,
    order: Order,
) -> Option<Carried<Operation>> {
    use Operation as O;
    if let (
        O::Cells(content),
        O::Replace {
            paragraph,
            range,
            with,
        },
    ) = (&own.forward, &over.forward)
    {
        // Перестройка ячеек несёт их текст с собой: чужая правка входит в него.
        let mut content = content.clone();
        let mut all = content.paragraphs.iter_mut();
        let known = all.find(|own| own.id == *paragraph)?;
        let is_done = known.content.splice(range.clone(), with.clone()).is_ok();
        return Some(match is_done {
            true => Carried::one(O::Cells(content)),
            false => Carried::rejected(),
        });
    }
    if shape.is_same() {
        return None;
    }
    if let Tables::Rebuilt(_) = shape.tables
        && let O::Cells(theirs) = &over.forward
        && let O::Cells(old) = &over.back
        && let Some(id) = super::target(&own.forward)
    {
        // Абзац остался, но его текст могли объединить с соседним.
        let find = |all: &[Paragraph]| all.iter().find(|own| own.id == id).cloned();
        let is_changed = find(&theirs.paragraphs).map(|own| own.content)
            != find(&old.paragraphs).map(|own| own.content);
        return is_changed.then(Carried::rejected);
    }
    let table_only = |table: usize, make: &dyn Fn(usize) -> O| match shape.table(table) {
        Some(new) if new == table => Carried::Same,
        Some(new) => Carried::one(make(new)),
        None => Carried::removed(),
    };
    Some(match &own.forward {
        O::Insert { index, paragraph } => match shape.place(paragraph.place) {
            Some(place) => {
                let mut paragraph = paragraph.clone();
                paragraph.place = place;
                Carried::one(O::Insert {
                    index: shape.index(*index, order),
                    paragraph,
                })
            }
            None => Carried::removed(),
        },
        O::InsertTable(content) => insert_table(content, shape, order),
        O::RemoveTable(table) => match shape.table(*table) {
            Some(new) if new == *table => Carried::Same,
            Some(new) => Carried::one(O::RemoveTable(new)),
            None => Carried::none(),
        },
        O::InsertLine(content) => insert_line(content, shape, order),
        O::RemoveLine {
            table,
            axis,
            index,
            widths,
        } => match moved_line((*table, *axis, *index), shape, None) {
            Moved::To(table, index) => Carried::one(O::RemoveLine {
                table,
                axis: *axis,
                index,
                widths: widths.clone(),
            }),
            Moved::Gone if *axis == Axis::Rows => Carried::none(),
            Moved::Gone | Moved::Lost => Carried::rejected(),
        },
        O::Cells(content) => match (shape.tables, shape.table(content.index)) {
            (Tables::Line { table, .. } | Tables::Rebuilt(table), _) if table == content.index => {
                Carried::rejected()
            }
            (_, None) => Carried::removed(),
            (_, Some(index)) => {
                let start = shape.index(content.at, Order::Second);
                let end = shape.index(content.at + content.count, Order::First);
                // Внутри таблицы появились или пропали абзацы.
                match end.checked_sub(start) == Some(content.count) {
                    false => Carried::rejected(),
                    true => match placed(content.paragraphs.clone(), shape) {
                        Some(paragraphs) => {
                            let mut table = content.table.clone();
                            let Some(place) = shape.place(table.place) else {
                                return Some(Carried::removed());
                            };
                            table.place = place;
                            Carried::one(O::Cells(Box::new(CellsContent {
                                index,
                                at: start,
                                count: content.count,
                                table,
                                paragraphs,
                            })))
                        }
                        None => Carried::removed(),
                    },
                }
            }
        },
        O::HeadingRows(table, flags) => match (shape.tables, shape.table(*table)) {
            (_, None) => Carried::removed(),
            (
                Tables::Line {
                    table: changed,
                    axis: Axis::Rows,
                    index,
                    is_added,
                },
                _,
            ) if changed == *table => {
                let mut flags = flags.clone();
                let index = index as usize;
                match is_added {
                    true => flags.insert(index.min(flags.len()), false),
                    false if index < flags.len() => drop(flags.remove(index)),
                    false => {}
                }
                Carried::one(O::HeadingRows(*table, flags))
            }
            (Tables::Rebuilt(changed), _) if changed == *table => Carried::rejected(),
            (_, Some(new)) => Carried::one(O::HeadingRows(new, flags.clone())),
        },
        O::ColumnPair(table, first, widths) => match shape.tables {
            Tables::Line {
                table: changed,
                axis: Axis::Columns,
                ..
            }
            | Tables::Rebuilt(changed)
                if changed == *table =>
            {
                Carried::rejected()
            }
            _ => table_only(*table, &|new| O::ColumnPair(new, *first, *widths)),
        },
        O::BorderStyle(table, side, style) => {
            table_only(*table, &|new| O::BorderStyle(new, *side, *style))
        }
        O::TableBorders(table, borders) => {
            table_only(*table, &|new| O::TableBorders(new, *borders))
        }
        _ => return None,
    })
}

fn placed(mut paragraphs: Vec<Paragraph>, shape: &Shape) -> Option<Vec<Paragraph>> {
    for own in &mut paragraphs {
        own.place = shape.place(own.place)?;
    }
    Some(paragraphs)
}

fn insert_table(content: &TableContent, shape: &Shape, order: Order) -> Carried<Operation> {
    // Из двух таблиц на одном месте первой остаётся первая по порядку.
    let index = match shape.tables {
        Tables::Added(at) if at == content.index && order == Order::First => content.index,
        Tables::Removed(at) if at == content.index => content.index,
        _ => shape.table(content.index).unwrap_or(content.index),
    };
    let mut table = content.table.clone();
    let Some(place) = shape.place(table.place) else {
        return Carried::removed();
    };
    table.place = place;
    let mut paragraphs = content.paragraphs.clone();
    for own in &mut paragraphs {
        if let Place::Cell { table, .. } = &mut own.place {
            *table = index as u32;
        }
    }
    Carried::one(Operation::InsertTable(Box::new(TableContent {
        index,
        at: shape.index(content.at, order),
        table,
        paragraphs,
    })))
}

/// Куда попала строка или столбец таблицы.
enum Moved {
    To(usize, u32),
    /// Именно их и удалили.
    Gone,
    /// Таблица перестроена, место потеряно.
    Lost,
}

/// `insertion` — порядок для вставки: место между строками, а не сама строка.
fn moved_line(
    (table, axis, index): (usize, Axis, u32),
    shape: &Shape,
    insertion: Option<Order>,
) -> Moved {
    let Some(new) = shape.table(table) else {
        return Moved::Gone;
    };
    match shape.tables {
        Tables::Rebuilt(changed) if changed == table => Moved::Lost,
        Tables::Line {
            table: changed,
            axis: other,
            index: at,
            is_added,
        } if changed == table => {
            // Ширины столбцов и число ячеек посчитаны до чужой правки.
            if axis != other || axis == Axis::Columns {
                return Moved::Lost;
            }
            match (is_added, insertion) {
                (true, Some(Order::First)) => Moved::To(new, index + u32::from(at < index)),
                (true, _) => Moved::To(new, index + u32::from(at <= index)),
                (false, None) if at == index => Moved::Gone,
                (false, _) => Moved::To(new, index - u32::from(at < index)),
            }
        }
        _ => Moved::To(new, index),
    }
}

fn insert_line(content: &LineContent, shape: &Shape, order: Order) -> Carried<Operation> {
    let whole = (content.table, content.axis, content.index);
    let (table, index) = match moved_line(whole, shape, Some(order)) {
        Moved::To(table, index) => (table, index),
        Moved::Gone => return Carried::removed(),
        Moved::Lost => return Carried::rejected(),
    };
    let paragraphs = content.paragraphs.iter().enumerate();
    let paragraphs = paragraphs.map(|(done, (at, own))| {
        let mut own = own.clone();
        if let Place::Cell {
            table: old,
            row,
            column,
            ..
        } = &mut own.place
        {
            *old = table as u32;
            match content.axis {
                Axis::Rows => *row = index,
                Axis::Columns => *column = index,
            }
        }
        // Место считается в готовом документе, вместе с прежними вставками.
        (shape.index(at - done, order) + done, own)
    });
    Carried::one(Operation::InsertLine(Box::new(LineContent {
        table,
        axis: content.axis,
        index,
        line: content.line,
        paragraphs: paragraphs.collect(),
        widths: content.widths.clone(),
    })))
}
