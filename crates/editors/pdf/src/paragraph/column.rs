//! Связность строк на странице не зависит от порядка операторов Tj в PDF.

use super::{EditError, Page, Paragraph, unrelated};

impl Page {
    /// Ищем строки с тем же отступом по обе стороны от выбранной строки.
    /// При неоднозначном наложении не выбираем одну из двух строк наугад.
    pub fn column_lines(&self, line: usize) -> Option<Vec<usize>> {
        self.group_around(line, true)
    }

    fn group_around(&self, line: usize, include_above: bool) -> Option<Vec<usize>> {
        let anchor = self.paragraph_rect(line)?;
        let mut candidates = Vec::new();
        for index in 0..self.text.len() {
            let Some(rect) = self.paragraph_rect(index) else {
                continue;
            };
            if (rect.x - anchor.x).abs() <= 2.0 * anchor.height {
                candidates.push((index, rect));
            }
        }
        candidates.sort_unstable_by(|a, b| a.1.y.total_cmp(&b.1.y).then(a.0.cmp(&b.0)));
        let position = candidates.iter().position(|(id, _)| *id == line)?;
        let ambiguous = |position: usize| {
            let rect = candidates[position].1;
            let close = |i: usize| {
                candidates.get(i).is_some_and(|(_, other)| {
                    (rect.y - other.y).abs() < 0.6 * rect.height.max(other.height)
                })
            };
            (position > 0 && close(position - 1)) || close(position + 1)
        };
        if ambiguous(position) {
            return None;
        }
        let (mut first, mut end) = (position, position + 1);
        while include_above
            && first > 0
            && end - first < Paragraph::MAX_LINES
            && !ambiguous(first - 1)
            && self.follows(candidates[first - 1].0, candidates[first].0)
        {
            first -= 1;
        }
        while end < candidates.len()
            && end - first < Paragraph::MAX_LINES
            && !ambiguous(end)
            && self.follows(candidates[end - 1].0, candidates[end].0)
        {
            end += 1;
        }
        (end - first > 1).then(|| candidates[first..end].iter().map(|(i, _)| *i).collect())
    }

    /// От заданной строки вниз, без автоматического захвата начала абзаца.
    pub fn column_from(&self, first: usize, count: usize) -> Result<Vec<usize>, EditError> {
        if !(2..=Paragraph::MAX_LINES).contains(&count) {
            return Err(unrelated());
        }
        self.group_around(first, false)
            .ok_or_else(unrelated)?
            .get(..count)
            .map(<[usize]>::to_vec)
            .ok_or_else(unrelated)
    }
}
