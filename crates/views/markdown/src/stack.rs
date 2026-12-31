//! Высоты строк или блоков длинного документа. Невидимые оцениваются, а
//! точная высота записывается, когда элемент впервые показан.

use std::ops::Range;

#[derive(Default)]
pub(crate) struct Stack {
    heights: Vec<f32>,
    is_exact: Vec<bool>,
    /// Верхний край каждого элемента и общий низ последним.
    tops: Vec<f32>,
    hidden: Vec<Range<usize>>,
    scroll: f32,
}

/// Положение в строке исходника или блоке предпросмотра до перевёрстки.
#[derive(Clone, Copy)]
pub(crate) struct Pin {
    index: usize,
    fraction: f32,
    screen: f32,
    room: f32,
}

impl Stack {
    pub fn zoom_pin(&self, ui: &egui::Ui, padding: f32) -> Option<Pin> {
        let screen = ro_view_kit::zoom_focus(ui, ui.max_rect())?.y - padding;
        // Отступы не входят в высоту строки и не растут вместе со шрифтом.
        let y = (self.scroll + screen).clamp(0., self.total());
        let screen = y - self.scroll;
        let index = self.at(y);
        let height = self.top(index + 1) - self.top(index);
        if height <= 0. {
            return None;
        }
        let fraction = ((y - self.top(index)) / height).clamp(0., 1.);
        let room = ui.available_height() - 2. * padding;
        Some(Pin {
            index,
            fraction,
            screen,
            room,
        })
    }

    fn offset(&self, pin: Pin) -> f32 {
        let top = self.top(pin.index);
        let height = self.top(pin.index + 1) - top;
        (top + pin.fraction * height - pin.screen).clamp(0., (self.total() - pin.room).max(0.))
    }

    pub fn align(&self, area: egui::ScrollArea, pin: Option<Pin>) -> egui::ScrollArea {
        if let Some(pin) = pin.filter(|pin| pin.index < self.len()) {
            area.vertical_scroll_offset(self.offset(pin))
        } else {
            area
        }
    }

    /// После измерения видимых строк уточняем примерные высоты, в том числе
    /// перед следующим шагом того же жеста.
    pub fn track(&mut self, ui: &egui::Ui, viewport: egui::Rect, pin: Option<Pin>) {
        self.scroll = viewport.top();
        if let Some(pin) = pin.filter(|pin| pin.index < self.len()) {
            self.scroll = self.offset(pin);
            ui.scroll_with_delta(egui::vec2(0., viewport.top() - self.scroll));
        }
    }

    pub fn len(&self) -> usize {
        self.heights.len()
    }

    /// Заменяет элементы диапазона новыми с примерной высотой.
    pub fn splice(&mut self, range: Range<usize>, estimates: impl Iterator<Item = f32>) {
        let start = range.start;
        let old = self.heights.len() - range.len();
        self.heights.splice(range.clone(), estimates);
        let added = self.heights.len() - old;
        self.is_exact
            .splice(range, std::iter::repeat_n(false, added));
        self.rebuild(start);
    }

    /// В предпросмотре отступы растут вместе с масштабом. Округляем до
    /// сравнения, иначе несколько шагов меньше допуска оставляют у каждого
    /// блока долю пункта от прошлого масштаба, а ниже они складываются.
    pub fn measure_block(&mut self, index: usize, height: f32) -> bool {
        self.measure(index, (height * 2.).round() * 0.5)
    }

    /// `true`, если высота изменилась и место следующих элементов другое.
    pub fn measure(&mut self, index: usize, height: f32) -> bool {
        let is_same = (self.heights[index] - height).abs() < 0.5;
        self.is_exact[index] = true;
        if is_same {
            return false;
        }
        self.heights[index] = height;
        self.rebuild(index);
        true
    }

    pub fn top(&self, index: usize) -> f32 {
        self.tops.get(index).copied().unwrap_or(0.0)
    }

    pub fn total(&self) -> f32 {
        self.tops.last().copied().unwrap_or(0.0)
    }

    /// Элемент на этой высоте, первый или последний за краями.
    pub fn at(&self, y: f32) -> usize {
        let after = self.tops.partition_point(|top| *top <= y);
        after.saturating_sub(1).min(self.len().saturating_sub(1))
    }

    pub fn visible(&self, from: f32, to: f32) -> Range<usize> {
        match self.len() {
            0 => 0..0,
            _ => self.at(from)..self.at(to) + 1,
        }
    }

    /// Высоты сохраняются, чтобы раскрытие блока не требовало перевёрстки.
    pub fn hide(&mut self, ranges: &[Range<usize>]) {
        if self.hidden != ranges {
            self.hidden.clear();
            self.hidden.extend_from_slice(ranges);
            self.rebuild(0);
        }
    }

    fn rebuild(&mut self, from: usize) {
        self.tops.resize(self.heights.len() + 1, 0.0);
        let mut top = self.tops[from];
        let mut hidden = self.hidden.partition_point(|range| range.end <= from);
        for index in from..self.heights.len() {
            self.tops[index] = top;
            if let Some(range) = self.hidden.get(hidden)
                && index >= range.start
            {
                if index + 1 == range.end {
                    hidden += 1;
                }
                continue;
            }
            top += self.heights[index];
        }
        self.tops[self.heights.len()] = top;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_blocks_do_not_accumulate_fractional_padding_after_zoom() {
        let mut stack = Stack::default();
        stack.splice(0..0, [40.; 8].into_iter());
        for height in [40., 42., 40.2, 40.] {
            for index in 0..stack.len() {
                stack.measure_block(index, height);
            }
        }
        assert_eq!(stack.total(), 320.);
    }

    #[test]
    fn places_follow_measured_heights() {
        let mut stack = Stack::default();
        stack.splice(0..0, [10.0; 4].into_iter());
        assert_eq!((stack.total(), stack.at(25.0)), (40.0, 2));
        assert!(stack.measure(1, 30.0));
        assert!(!stack.measure(1, 30.2));
        assert_eq!((stack.top(2), stack.at(25.0)), (40.0, 1));
        stack.splice(1..3, [5.0].into_iter());
        assert_eq!((stack.len(), stack.total()), (3, 25.0));
        assert_eq!(stack.visible(-5.0, 1000.0), 0..3);
        assert_eq!(Stack::default().visible(0.0, 10.0), 0..0);
    }
}
