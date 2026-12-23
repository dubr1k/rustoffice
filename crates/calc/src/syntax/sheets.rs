//! Ссылки формул при удалении и копировании листов.

use super::{Expr, RangeRef, SheetSpec, StructuredRef};

/// Удалённый лист и порядок листов до удаления: от него зависит, какой лист
/// станет краем диапазона `Лист1:Лист3!A1`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SheetRemoval {
    pub names: Vec<String>,
    pub index: usize,
    /// Таблицы, которые стояли на листе.
    pub tables: Vec<String>,
}

impl SheetRemoval {
    pub fn name(&self) -> &str {
        self.names.get(self.index).map_or("", String::as_str)
    }

    /// Листы ссылки после удаления. `None`, если не осталось ни одного.
    fn survive(&self, spec: SheetSpec) -> Option<SheetSpec> {
        if spec.book.is_some() {
            return Some(spec);
        }
        let place = |name: &str| self.names.iter().position(|known| same(known, name));
        let Some(first) = place(&spec.first) else {
            return Some(spec);
        };
        let last = match &spec.last {
            None => first,
            Some(name) => match place(name) {
                Some(last) => last,
                None => return Some(spec),
            },
        };
        if first != self.index && last != self.index {
            return Some(spec);
        }
        if first == last {
            return None;
        }
        // Краем становится сосед со стороны другого края.
        let (mut first, mut last) = (first, last);
        let forward = first < last;
        if first == self.index {
            first = if forward { first + 1 } else { first - 1 };
        } else {
            last = if forward { last - 1 } else { last + 1 };
        }
        Some(SheetSpec {
            book: None,
            first: self.names[first].clone(),
            last: (first != last).then(|| self.names[last].clone()),
        })
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Ссылки на удалённый лист и его таблицы становятся #REF!.
pub fn remove_sheet(expr: Expr, gone: &SheetRemoval) -> Expr {
    let broken = Expr::BrokenReference(None);
    expr.transform(&mut |node| match node {
        Expr::Reference(RangeRef {
            sheets: Some(spec),
            start,
            end,
        }) => match gone.survive(spec) {
            Some(spec) => Expr::Reference(RangeRef {
                sheets: Some(spec),
                start,
                end,
            }),
            None => broken.clone(),
        },
        Expr::BrokenReference(Some(spec)) => Expr::BrokenReference(gone.survive(spec)),
        Expr::Name {
            sheets: Some(spec),
            name,
        } => match gone.survive(spec) {
            Some(spec) => Expr::Name {
                sheets: Some(spec),
                name,
            },
            None => broken.clone(),
        },
        Expr::Structured(StructuredRef {
            table: Some(table), ..
        }) if gone.tables.iter().any(|known| same(known, &table)) => broken.clone(),
        // У разрушенной ссылки нет разлива.
        Expr::Spill(inner) if matches!(*inner, Expr::BrokenReference(_)) => *inner,
        other => other,
    })
}

/// Новые имена таблиц: прежнее и то, что получила копия.
pub fn rename_tables(expr: Expr, tables: &[(String, String)]) -> Expr {
    expr.transform(&mut |node| match node {
        Expr::Structured(StructuredRef {
            table: Some(table),
            items,
            columns,
        }) => {
            let renamed = tables.iter().find(|(from, _)| same(from, &table));
            Expr::Structured(StructuredRef {
                table: Some(renamed.map_or(table, |(_, to)| to.clone())),
                items,
                columns,
            })
        }
        other => other,
    })
}
