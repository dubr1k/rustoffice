//! Сборка строк абзаца, в которых поля отмечены началом, разделителем и
//! концом, как в DOCX и DOC. Поле может начаться в одном абзаце, а закончиться
//! в другом: тогда остаётся его результат.

use crate::{Piece, TextLook, block, field};

#[derive(Debug, Default)]
struct Frame {
    code: String,
    in_code: bool,
    /// Поле началось в этом абзаце.
    is_local: bool,
    pieces: Vec<Piece>,
}

#[derive(Debug, Default)]
pub struct Line {
    base: Vec<Piece>,
    frames: Vec<Frame>,
    /// Поля глубже допустимого: их содержимое идёт как текст.
    deep: usize,
    /// Концы полей, которые начались снаружи.
    owed: usize,
}

impl Line {
    fn place(&mut self) -> Option<&mut Vec<Piece>> {
        if self.frames.iter().any(|frame| frame.in_code) {
            return None;
        }
        match self.frames.last_mut() {
            Some(frame) => Some(&mut frame.pieces),
            None => Some(&mut self.base),
        }
    }

    /// Нет ли ещё ничего для показа.
    pub fn is_empty(&self) -> bool {
        self.base.is_empty() && self.frames.iter().all(|frame| frame.pieces.is_empty())
    }

    pub fn text(&mut self, text: &str, look: &TextLook) {
        if let Some(pieces) = self.place() {
            block::push(pieces, text, look);
        }
    }

    pub fn piece(&mut self, piece: Piece) {
        if let Some(pieces) = self.place() {
            pieces.push(piece);
        }
    }

    pub fn begin(&mut self) {
        if self.frames.len() < crate::MAX_DEPTH {
            self.frames.push(Frame {
                in_code: true,
                is_local: true,
                ..Frame::default()
            });
        } else {
            self.deep += 1;
        }
    }

    /// Идёт ли сейчас код поля, а не текст.
    pub fn in_code(&self) -> bool {
        self.frames.last().is_some_and(|frame| frame.in_code)
    }

    pub fn code(&mut self, text: &str) {
        if let Some(frame) = self.frames.last_mut().filter(|frame| frame.in_code) {
            frame.code.push_str(text);
        }
    }

    pub fn separate(&mut self) {
        if self.deep == 0
            && let Some(frame) = self.frames.last_mut()
        {
            frame.in_code = false;
        }
    }

    /// Убирает команду поля, которая обращается к внешним данным или запускает
    /// программу. При закрытии такого поля в строке останется только результат.
    pub fn discard_unsafe_code(&mut self) -> bool {
        if self.deep == 0
            && let Some(frame) = self.frames.last_mut()
            && !frame.code.trim().is_empty()
            && !field::is_safe(&frame.code)
        {
            frame.code.clear();
            return true;
        }
        false
    }

    pub fn end(&mut self) {
        if self.deep > 0 {
            self.deep -= 1;
            return;
        }
        let Some(frame) = self.frames.pop() else {
            self.owed += 1;
            return;
        };
        let code = frame.code.trim();
        let whole = match field::link(code) {
            _ if !frame.is_local || code.is_empty() => None,
            Some(target) => Some(Piece::Link(target, Vec::new())),
            None => Some(Piece::Field(code.to_owned(), Vec::new())),
        };
        let Some(pieces) = self.place() else {
            return;
        };
        match whole {
            Some(Piece::Link(target, _)) => pieces.push(Piece::Link(target, frame.pieces)),
            Some(Piece::Field(code, _)) => pieces.push(Piece::Field(code, frame.pieces)),
            _ => pieces.extend(frame.pieces),
        }
    }

    /// Вставляет строку, собранную отдельно, например внутри ссылки.
    pub fn nest(&mut self, inner: Line, wrap: impl FnOnce(Vec<Piece>) -> Vec<Piece>) {
        let owed = inner.owed;
        let (pieces, _) = inner.finish();
        if let Some(place) = self.place() {
            place.extend(wrap(pieces));
        }
        for _ in 0..owed {
            self.end();
        }
    }

    /// Готовые куски и начало следующего абзаца с полями, которые ещё открыты.
    pub fn finish(self) -> (Vec<Piece>, Line) {
        let mut pieces = self.base;
        let mut next = Line {
            deep: self.deep,
            ..Line::default()
        };
        let mut in_code = false;
        for frame in self.frames {
            in_code |= frame.in_code;
            if !in_code {
                pieces.extend(frame.pieces);
            }
            next.frames.push(Frame {
                is_local: false,
                pieces: Vec::new(),
                ..frame
            });
        }
        (pieces, next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discarded_code_preserves_nested_results() {
        let mut line = Line::default();
        line.begin();
        line.code("INCLUDETEXT");
        line.separate();
        line.begin();
        line.code("PAGE");
        line.separate();
        line.text("3", &TextLook::default());
        assert!(!line.discard_unsafe_code());
        line.end();
        assert!(line.discard_unsafe_code());
        line.end();
        let (pieces, _) = line.finish();
        assert_eq!(
            pieces,
            [Piece::Field(
                "PAGE".into(),
                vec![Piece::Text("3".into(), TextLook::default())]
            )]
        );
    }

    #[test]
    fn a_field_over_two_paragraphs_keeps_its_result() {
        let look = TextLook::default();
        let mut line = Line::default();
        line.begin();
        line.code("TOC \\o");
        line.separate();
        line.text("Глава", &look);
        let (pieces, mut line) = line.finish();
        assert_eq!(pieces, [Piece::Text("Глава".into(), look.clone())]);
        line.text("Конец", &look);
        line.end();
        line.begin();
        line.code(" PAGE ");
        line.separate();
        line.text("3", &look);
        line.end();
        let page = Piece::Field("PAGE".into(), vec![Piece::Text("3".into(), look.clone())]);
        assert_eq!(line.finish().0, [Piece::Text("Конец".into(), look), page]);
    }
}
