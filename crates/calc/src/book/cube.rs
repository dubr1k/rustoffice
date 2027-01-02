//! Снимок модели данных для функций CUBE. В файл он не пишется.

use std::sync::Arc;

use super::Book;
use crate::address::CellKey;
use crate::cube::Cube;
use crate::syntax::Expr;

impl Book {
    /// Подключает модель или отключает её. Ячейки с функциями CUBE посчитает
    /// следующий пересчёт, остальные формулы не трогаются. Возвращает прежнюю.
    pub fn set_cube(&mut self, cube: Option<Arc<dyn Cube>>) -> Option<Arc<dyn Cube>> {
        let before = std::mem::replace(&mut self.cube, cube);
        self.changed.extend(self.cube_cells());
        before
    }

    pub fn cube(&self) -> Option<&Arc<dyn Cube>> {
        self.cube.as_ref()
    }

    /// Ячейки с функциями CUBE, в том числе через имена книги.
    pub fn cube_cells(&self) -> Vec<CellKey> {
        let names: Vec<String> = self
            .names()
            .iter()
            .filter(|own| own.source.contains("CUBE"))
            .map(|own| own.name.to_lowercase())
            .collect();
        self.sheets()
            .iter()
            .flat_map(|sheet| {
                let cells = sheet.formulas();
                cells
                    .filter(|(_, formula)| uses_cube(&formula.expr, &names))
                    .map(|(cell, _)| CellKey::new(sheet.id, cell))
            })
            .collect()
    }
}

fn uses_cube(expr: &Expr, names: &[String]) -> bool {
    let mut is_found = false;
    expr.visit(&mut |own| {
        is_found |= match own {
            Expr::Call(name, _) => name.starts_with("CUBE"),
            Expr::Name { name, .. } if !names.is_empty() => names.contains(&name.to_lowercase()),
            _ => false,
        };
    });
    is_found
}
