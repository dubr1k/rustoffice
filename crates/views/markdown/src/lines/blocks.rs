//! Сопоставление скобок и диапазоны сворачивания, без разбора всего файла
//! на каждом кадре. Смещения всегда относятся к полному исходнику.
use super::Lines;
use ro_markdown::{CodeLanguage as Lang, Selection, code};
use ro_view_kit::code::{Indent, Style, opposite, partner};

impl Lines {
    pub fn is_code(&self) -> bool {
        matches!(self.language, Some(language) if language != Lang::Plain)
    }

    pub fn style(&self, mut style: Style) -> Style {
        if style.indent == Indent::Auto {
            style.indent = self.detected;
        }
        style
    }

    /// Пропускаем содержимое строковых литералов и комментариев, включая
    /// начавшиеся на предыдущих строках.
    fn scan_brackets(&self, line: usize, state: &mut code::State) -> Vec<(usize, u8)> {
        let mut result = Vec::new();
        let Some(lang) = self.language else {
            return result;
        };
        let range = self.range(line);
        let text = &self.text[range.clone()];
        code::scan(text, lang, state, |span, kind| {
            if kind == code::Kind::Code {
                let start = range.start + span.start;
                result.extend(
                    text[span]
                        .bytes()
                        .enumerate()
                        .filter(|&(_, c)| opposite(c).is_some())
                        .map(|(i, c)| (start + i, c)),
                );
            }
        });
        result
    }

    /// Ограничиваем поиск пары около каретки. Длинный минифицированный
    /// исходник не должен блокировать окно из-за одной незакрытой скобки.
    pub fn pair(&mut self, head: usize) -> Option<[usize; 2]> {
        if let Some((at, pair)) = self.pair
            && at == head
        {
            return pair;
        }
        let pair = self.pair_at(head);
        self.pair = Some((head, pair));
        pair
    }

    fn pair_at(&self, head: usize) -> Option<[usize; 2]> {
        let line = self.line_of(head);
        for at in [Some(head), head.checked_sub(1)].into_iter().flatten() {
            if self
                .text
                .as_bytes()
                .get(at)
                .copied()
                .and_then(opposite)
                .is_none()
                || self.range(line).len() > 65536
            {
                continue;
            }
            if !self
                .scan_brackets(line, &mut self.code_state(line))
                .iter()
                .any(|&(i, _)| i == at)
            {
                continue;
            }
            if let Some(end) = self.match_closing(at, self.text.as_bytes()[at]) {
                return Some([at, end]);
            }
        }
        None
    }

    pub fn match_closing(&self, at: usize, first: u8) -> Option<usize> {
        let line = self.line_of(at);
        let near = |i: &usize| {
            let r = self.range(*i);
            r.start.abs_diff(at).max(r.end.abs_diff(at)) <= 256 * 1024 && r.len() <= 65536
        };
        if matches!(first, b'(' | b'[' | b'{') {
            let mut state = self.code_state(line);
            let forward = (line..self.len())
                .take(4096)
                .take_while(near)
                .flat_map(|i| self.scan_brackets(i, &mut state))
                .filter(|&(i, _)| i > at);
            partner(first, forward)
        } else {
            let start = (0..=line).rev().take(4096).take_while(near).last()?;
            // Состояние многострочных строк и комментариев идёт вперёд.
            // Берём его один раз, с конца читаем уже отобранные скобки.
            let mut state = self.code_state(start);
            let symbols: Vec<_> = (start..=line)
                .flat_map(|i| self.scan_brackets(i, &mut state))
                .take_while(|&(i, _)| i < at)
                .collect();
            partner(first, symbols.into_iter().rev())
        }
    }

    fn depth(&self, line: usize) -> Option<usize> {
        let content = &self.text[self.range(line)];
        let rest = content.trim_start_matches([' ', '\t']);
        if rest.is_empty() {
            return None;
        }
        Some(
            content[..content.len() - rest.len()]
                .bytes()
                .map(|c| if c == b'\t' { 4 } else { 1 })
                .sum(),
        )
    }

    fn opening(&self, line: usize) -> Option<usize> {
        if self.range(line).len() > 65536 {
            return None;
        }
        let mut pending = Vec::new();
        for (i, c) in self.scan_brackets(line, &mut self.code_state(line)) {
            if matches!(c, b'(' | b'[' | b'{') {
                pending.push(i);
            } else {
                pending.pop();
            }
        }
        pending.first().copied()
    }

    /// Для треугольника достаточно следующей непустой строки. Полный конец
    /// блока ищем по нажатию. Учитываем и блоки без отступов со скобками.
    pub fn can_fold(&self, line: usize) -> bool {
        if self.folds.end(line).is_some() {
            return true;
        }
        let Some(depth) = self.depth(line) else {
            return false;
        };
        let next = (line + 1..self.len()).take(128).find_map(|i| self.depth(i));
        next.is_some_and(|d| d > depth || self.opening(line).is_some())
    }

    pub fn block_end(&self, line: usize) -> Option<usize> {
        if let Some(last) = self.folds.end(line) {
            return Some(last);
        }
        if let Some(at) = self.opening(line)
            && let Some(close) = self.match_closing(at, self.text.as_bytes()[at])
        {
            let last = self.line_of(close);
            // Заголовок следующего блока на той же строке (например } else {).
            let tail = &self.text[close + 1..self.range(last).end];
            let keep = !tail.trim_matches([' ', '\t', ';', ',']).is_empty();
            return (last > line + usize::from(keep)).then(|| last - usize::from(keep));
        }
        let depth = self.depth(line)?;
        let mut end = None;
        for i in line + 1..self.len() {
            if let Some(next) = self.depth(i) {
                if next <= depth {
                    break;
                }
                end = Some(i);
            }
        }
        end
    }

    pub fn reveal(&mut self, selection: Selection) {
        if self.folds.hidden().is_empty() {
            return;
        }
        let range = selection.range();
        let first = self.line_of(range.start);
        let last = self.line_of(range.end);
        if self.folds.reveal(first, last) {
            self.stack.hide(self.folds.hidden());
        }
    }

    /// Снизу за краем последней свёртки курсор остаётся в заголовке.
    pub fn visible_line(&self, line: usize) -> usize {
        self.folds.owner(line).unwrap_or(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lines(text: &str, lang: Lang) -> Lines {
        let mut lines = Lines {
            language: Some(lang),
            ..Default::default()
        };
        lines.update(text, 80, 20., false);
        lines
    }
    #[test]
    fn pairs_skip_strings_comments_and_invalid_nesting() {
        let s = "fn 例() {\r\n /* \r\n } */ let x = \"}\";\n}";
        let mut l = lines(s, Lang::Rust);
        let open = s.find('{').unwrap();
        assert_eq!(l.pair(open), Some([open, s.len() - 1]));
        assert_eq!(l.pair(s.len()), Some([s.len() - 1, open]));
        assert_eq!(l.pair(s.find('}').unwrap()), None);
        assert_eq!(l.pair(s.rfind("\"}").unwrap() + 1), None);
        assert_eq!(lines("([)]", Lang::Json).pair(0), None);
        assert_eq!(l.block_end(0), Some(3));
    }

    #[test]
    fn indentation_and_braced_blocks_keep_physical_line_numbers() {
        let mut l = lines(
            "def имя():\n  if x:\n    return 2\n\n  pass\nend",
            Lang::Python,
        );
        assert_eq!(l.block_end(0), Some(4));
        assert_eq!(l.block_end(1), Some(2));
        l.folds.toggle(0, 4);
        l.stack.hide(l.folds.hidden());
        assert_eq!(l.stack.total(), 40.);
        assert_eq!(l.stack.at(20.), 5);
        l.reveal(Selection::caret(l.range(2).start));
        assert_eq!(l.stack.total(), 120.);
        let l = lines("if (x) {\na();\n} else {\nb();\n}", Lang::JavaScript);
        assert_eq!(l.block_end(0), Some(1));
        assert_eq!(l.block_end(2), Some(4));
    }
}
