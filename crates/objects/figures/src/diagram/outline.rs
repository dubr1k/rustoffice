//! Узлы схемы строками: уровень задаёт число табуляций в начале.

use ro_i18n::Phrase;

use super::{Diagram, DiagramLook, FOREIGN, MOST_NODES, Node};
use crate::BREAK;

/// Перенос строки внутри узла: новая строка означает новый узел.
const MARK: char = '↵';
/// Глубже схемы Office не вкладывают.
const DEEPEST: usize = 8;
const LONGEST: usize = 32_767;

const CONTROL: Phrase = Phrase::new(
    "уберите управляющие символы из текста схемы",
    "remove control characters from the diagram text",
);
const LONG: Phrase = Phrase::new(
    "в схеме больше 500 узлов или 32 767 символов",
    "the diagram has more than 500 nodes or 32,767 characters",
);
const LOCKED: Phrase = Phrase::new(
    "у этого узла сложное оформление или нет места на рисунке, его текст меняется в Office",
    "this node has complex formatting or no place in the drawing, edit its text in Office",
);

impl Diagram {
    pub fn outline(&self) -> String {
        let lines = self.nodes.iter().map(|node| {
            let text = node.text.replace(BREAK, &MARK.to_string());
            "\t".repeat(node.level) + &text
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    pub(super) fn set_outline(&mut self, text: &str) -> Result<(), Phrase> {
        if text == self.outline() {
            return Ok(());
        }
        let wanted = parse(text)?;
        let DiagramLook::Drawn(parts) = &mut self.look else {
            self.nodes = wanted;
            return Ok(());
        };
        let pairs = || self.nodes.iter().zip(&wanted);
        if self.nodes.len() != wanted.len() || pairs().any(|(old, new)| old.level != new.level) {
            return Err(FOREIGN);
        }
        if pairs().any(|(old, new)| old.is_locked && old.text != new.text) {
            return Err(LOCKED);
        }
        for (own, new) in self.nodes.iter_mut().zip(wanted) {
            if own.text == new.text {
                continue;
            }
            for (part, paragraph) in &own.spots {
                let body = parts
                    .get_mut(*part)
                    .and_then(|own| own.figure.body.as_mut());
                let place = body.and_then(|body| body.paragraphs.get_mut(*paragraph));
                if let Some(place) = place {
                    *place = place.with_text(&new.text);
                }
            }
            own.text = new.text;
        }
        Ok(())
    }
}

fn parse(text: &str) -> Result<Vec<Node>, Phrase> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let is_bad = |symbol: char| symbol.is_control() && !matches!(symbol, '\n' | '\t');
    if text.chars().any(is_bad) {
        return Err(CONTROL);
    }
    let text = text.trim_end_matches('\n');
    let mut nodes: Vec<Node> = Vec::new();
    for line in text.split('\n') {
        let own = line.trim_start_matches('\t');
        // Уровень не может перескочить через родителя.
        let deepest = nodes.last().map_or(0, |node| node.level + 1);
        let level = (line.len() - own.len()).min(deepest).min(DEEPEST);
        nodes.push(Node {
            text: own.replace(MARK, &BREAK.to_string()).replace('\t', " "),
            level,
            ..Node::default()
        });
    }
    match nodes.len() <= MOST_NODES && text.chars().count() <= LONGEST {
        true => Ok(nodes),
        false => Err(LONG),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DiagramKind, FigureChange};

    fn text(value: &str) -> FigureChange {
        FigureChange {
            text: Some(value.to_owned()),
            ..FigureChange::default()
        }
    }

    #[test]
    fn outline_keeps_levels_and_line_breaks() {
        let known = Diagram::new(DiagramKind::Process);
        let next = known
            .changed(&text("План\n\t\tСрок↵март\nГотово\n"))
            .unwrap();
        // Второй узел не может стоять на два уровня глубже первого.
        assert_eq!(next.outline(), "План\n\tСрок↵март\nГотово");
        assert_eq!(next.nodes[1].text, format!("Срок{BREAK}март"));
    }

    #[test]
    fn a_foreign_diagram_keeps_its_structure() {
        let mut known = Diagram::new(DiagramKind::List);
        known.look = DiagramLook::Drawn(Vec::new());
        assert!(known.changed(&text("а\nб")).is_err());
        assert!(known.changed(&text("а\nб\nв")).is_ok());
    }
}
