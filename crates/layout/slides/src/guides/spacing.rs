//! Интервалы в одном ряду или столбце. Достаточно двух ближайших
//! соседей с каждой стороны, без перебора всех пар на большом слайде.
use crate::Rect;

#[derive(Clone, Copy)]
struct Span {
    start: f64,
    end: f64,
    top: f64,
    bottom: f64,
}

impl Span {
    fn of(r: &Rect, vertical: bool) -> Self {
        let (x, y, w, h) = if vertical {
            (r.y, r.x, r.height, r.width)
        } else {
            (r.x, r.y, r.width, r.height)
        };
        Self {
            start: x,
            end: x + w,
            top: y,
            bottom: y + h,
        }
    }
    fn shift(self, d: f64) -> Self {
        Self {
            start: self.start + d,
            end: self.end + d,
            ..self
        }
    }
}

#[derive(Default)]
struct Neighbours(Option<Span>, Option<Span>);

impl Neighbours {
    fn add(&mut self, item: Span, left: bool) {
        let closer = |other: Span| {
            if left {
                item.end > other.end
            } else {
                item.start < other.start
            }
        };
        if self.0.is_none_or(closer) {
            self.1 = self.0.replace(item);
        } else if self.1.is_none_or(closer) {
            self.1 = Some(item);
        }
    }
}

pub(super) struct Match {
    pub delta: f64,
    pub across: f64,
    pub gaps: [(f64, f64); 2],
}

pub(super) fn find(
    moving: &Rect,
    others: &[Rect],
    vertical: bool,
    tolerance: f64,
) -> Option<Match> {
    let own = Span::of(moving, vertical);
    let mut left = Neighbours::default();
    let mut right = Neighbours::default();
    for rect in others {
        let s = Span::of(rect, vertical);
        if s.bottom <= own.top || s.top >= own.bottom {
            continue;
        }
        if s.end <= own.start {
            left.add(s, true);
        } else if s.start >= own.end {
            right.add(s, false);
        }
    }
    let mut best: Option<Match> = None;
    let mut offer = |delta: f64, a: Span, b: Span, c: Span| {
        if delta.abs() > tolerance || best.as_ref().is_some_and(|m| m.delta.abs() <= delta.abs()) {
            return;
        }
        let top = a.top.max(b.top).max(c.top);
        let bottom = a.bottom.min(b.bottom).min(c.bottom);
        if top >= bottom || a.end >= b.start || b.end >= c.start {
            return;
        }
        best = Some(Match {
            delta,
            across: (top + bottom) / 2.,
            gaps: [(a.end, b.start), (b.end, c.start)],
        });
    };
    if let (Some(a), Some(c)) = (left.0, right.0) {
        let d = ((c.start - own.end) - (own.start - a.end)) / 2.;
        offer(d, a, own.shift(d), c);
    }
    if let Neighbours(Some(b), Some(a)) = left {
        let d = b.end + (b.start - a.end) - own.start;
        offer(d, a, b, own.shift(d));
    }
    if let Neighbours(Some(b), Some(c)) = right {
        let d = b.start - (c.start - b.end) - own.end;
        offer(d, own.shift(d), b, c);
    }
    best
}
