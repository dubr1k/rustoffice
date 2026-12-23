//! Другой язык в том же редакторе исходника.
//!
//! Редактор строк, каретка, отмена и отрисовка у всех исходников одни. Язык
//! даёт раскраску, обычный текст для проверки правописания и перевод строки.

use std::ops::Range;

use egui::{Response, Ui};
use ro_markdown::{MarkdownSession, MarkdownTransaction, Selection, Source};
use ro_view_kit::Kit;

use crate::editor::Editor;

/// Цвет участка исходника.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    /// Команда.
    Command,
    /// Заголовок.
    Title,
    /// Имя, на которое ссылаются.
    Name,
    Formula,
    /// Служебный знак.
    Mark,
    Comment,
    Code,
}

/// Участки текста и их цвет.
pub type Inks = Vec<(Range<usize>, Ink)>;

/// Язык исходника.
pub struct Grammar {
    /// Отличает поле этого языка от остальных.
    pub id: &'static str,
    /// Участки всего текста по порядку. Остальное — обычный текст.
    pub inks: fn(&str) -> Inks,
    /// Текст, в котором ищутся ошибки правописания.
    pub prose: fn(&Source) -> Vec<Range<usize>>,
    /// Перевод строки. Третье значение — строка с кареткой.
    pub enter: fn(&Source, &Selection, Range<usize>) -> MarkdownTransaction,
    /// Что вставляет Tab.
    pub step: &'static str,
}

/// Редактор исходника на языке `Grammar`.
pub struct SourceView {
    grammar: &'static Grammar,
    editor: Editor,
}

pub struct SourceShown {
    pub response: Response,
    pub error: Option<String>,
    /// Место, по которому щёлкнули с главной клавишей.
    pub asked: Option<usize>,
}

impl SourceView {
    pub fn new(grammar: &'static Grammar) -> Self {
        Self {
            grammar,
            editor: Editor::of(grammar),
        }
    }

    pub fn cancel_composition(&mut self) {
        self.editor.preedit.clear();
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &mut MarkdownSession,
        zoom: f32,
        editable: bool,
    ) -> SourceShown {
        let shown = ui.push_id(self.grammar.id, |ui| {
            self.editor.show(ui, kit, session, zoom, editable, None)
        });
        let (response, error) = shown.inner;
        let pressed = std::mem::take(&mut self.editor.pressed);
        SourceShown {
            response,
            error,
            asked: pressed.place,
        }
    }
}

/// Непересекающиеся участки строки по порядку. Они закрывают её целиком.
pub(crate) fn within(
    inks: &[(Range<usize>, Ink)],
    line: Range<usize>,
) -> Vec<(Range<usize>, Option<Ink>)> {
    let mut output = Vec::new();
    let mut at = line.start;
    let first = inks.partition_point(|(range, _)| range.end <= line.start);
    let own = inks[first..].iter();
    for (range, ink) in own.take_while(|(range, _)| range.start < line.end) {
        let (from, to) = (range.start.max(at), range.end.min(line.end));
        if from >= to {
            continue;
        }
        if at < from {
            output.push((at - line.start..from - line.start, None));
        }
        output.push((from - line.start..to - line.start, Some(*ink)));
        at = to;
    }
    if at < line.end {
        output.push((at - line.start..line.end - line.start, None));
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_cover_the_whole_line() {
        let inks = [(0..3, Ink::Command), (5..12, Ink::Comment)];
        assert_eq!(
            within(&inks, 2..9),
            [
                (0..1, Some(Ink::Command)),
                (1..3, None),
                (3..7, Some(Ink::Comment)),
            ]
        );
        assert_eq!(within(&inks, 20..22), [(0..2, None)]);
        assert_eq!(within(&inks, 4..4), []);
    }
}
