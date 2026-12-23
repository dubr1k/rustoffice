//! Разбиение листа на одинаковые куски и вложенность групп.

use std::collections::BTreeSet;

/// Границы кусков: внутри куска все строки или столбцы записываются одинаково.
#[derive(Default)]
pub(super) struct Cuts(BTreeSet<u32>);

impl Cuts {
    /// Отделяет промежуток, концы включительно.
    pub fn span(&mut self, first: u32, last: u32) {
        self.0.insert(first);
        self.0.insert(last.saturating_add(1));
    }

    pub fn one(&mut self, index: u32) {
        self.span(index, index);
    }

    /// Куски от начала листа до последней границы.
    pub fn parts(mut self) -> Vec<(u32, u32)> {
        self.0.insert(0);
        let edges: Vec<u32> = self.0.into_iter().collect();
        edges
            .windows(2)
            .map(|pair| (pair[0], pair[1] - 1))
            .collect()
    }
}

/// Открытые группы и заголовок страницы.
pub(super) struct Nest {
    /// `row` или `column`.
    kind: &'static str,
    level: u8,
    is_title: bool,
}

impl Nest {
    pub fn new(kind: &'static str) -> Self {
        Self {
            kind,
            level: 0,
            is_title: false,
        }
    }

    /// Закрывает и открывает группы перед следующим куском.
    pub fn turn(&mut self, output: &mut String, level: u8, is_title: bool, is_hidden: bool) {
        let kind = self.kind;
        // Повторяемые строки не делятся с группой, поэтому группы на границе
        // заголовка закрываются.
        if is_title != self.is_title {
            self.close(output, 0);
            *output += &match is_title {
                true => format!("<table:table-header-{kind}s>"),
                false => format!("</table:table-header-{kind}s>"),
            };
            self.is_title = is_title;
        }
        self.close(output, level);
        while self.level < level {
            let display = match is_hidden {
                true => " table:display=\"false\"",
                false => "",
            };
            *output += &format!("<table:table-{kind}-group{display}>");
            self.level += 1;
        }
    }

    fn close(&mut self, output: &mut String, level: u8) {
        while self.level > level {
            *output += &format!("</table:table-{}-group>", self.kind);
            self.level -= 1;
        }
    }

    pub fn finish(mut self, output: &mut String) {
        self.turn(output, 0, false, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_is_cut_into_parts() {
        let mut cuts = Cuts::default();
        cuts.one(2);
        cuts.span(2, 5);
        assert_eq!(cuts.parts(), [(0, 1), (2, 2), (3, 5)]);
        assert!(Cuts::default().parts().is_empty());
    }

    #[test]
    fn groups_are_closed() {
        let mut output = String::new();
        let mut nest = Nest::new("row");
        nest.turn(&mut output, 1, false, false);
        nest.turn(&mut output, 0, true, false);
        nest.finish(&mut output);
        assert_eq!(
            output,
            "<table:table-row-group></table:table-row-group><table:table-header-rows></table:table-header-rows>"
        );
    }
}
