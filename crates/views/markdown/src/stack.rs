//! Высоты строк или блоков длинного документа. Невидимые оцениваются, а
//! точная высота записывается, когда элемент впервые показан.

use std::ops::Range;

#[derive(Default)]
pub(crate) struct Stack {
    heights: Vec<f32>,
    /// Дерево Фенвика, индексы с единицы. В суммах держим f64, иначе
    /// округление дробной высоты накапливается к концу длинного документа.
    sums: Vec<f64>,
    hidden: Vec<Range<usize>>,
    scroll: f32,
    pub focus: Option<egui::Vec2>,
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
    pub fn at_end(&self, room: f32) -> bool {
        self.scroll + room >= self.total() - 1.
    }

    pub fn zoom_pin(&self, ui: &egui::Ui, padding: f32) -> Option<Pin> {
        let screen = self
            .focus
            .or_else(|| ro_view_kit::zoom_focus(ui, ui.max_rect()))?
            .y
            - padding;
        self.pin(screen, ui.available_height() - 2. * padding)
    }

    /// При смене масштаба с клавиатуры нет точки жеста. На краях
    /// сохраняем край документа, в середине — центральную строку.
    pub fn resize_pin(&self, room: f32) -> Option<Pin> {
        let screen = if self.scroll <= 0. {
            0.
        } else if self.at_end(room) {
            self.total() - self.scroll
        } else {
            room / 2.
        };
        self.pin(screen, room)
    }

    /// Переход к концу должен пережить уточнение высоты длинных строк
    /// непосредственно перед последней строкой.
    pub fn end_pin(&self, room: f32) -> Option<Pin> {
        let mut pin = self.pin(self.total() - self.scroll, room)?;
        pin.screen = room;
        Some(pin)
    }

    fn pin(&self, screen: f32, room: f32) -> Option<Pin> {
        // Отступы не входят в высоту строки и не растут вместе со шрифтом.
        let y = (self.scroll + screen).clamp(0., self.total());
        let screen = y - self.scroll;
        let index = self.at(y);
        let height = self.top(index + 1) - self.top(index);
        if height <= 0. {
            return None;
        }
        let fraction = ((y - self.top(index)) / height).clamp(0., 1.);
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
            let shift = viewport.top() - self.scroll;
            ui.scroll_with_delta(egui::vec2(0., shift));
            // После измерения изменились высоты над указателем. Не выводим
            // промежуточный кадр, где под ним ещё виден соседний блок.
            if self.focus.is_some() && shift.abs() > 1. {
                ui.ctx().request_discard("Markdown zoom anchor");
            }
        }
    }

    pub fn reserve(&mut self, capacity: usize) {
        self.heights
            .reserve_exact(capacity.saturating_sub(self.heights.len()));
        self.sums
            .reserve_exact((capacity + 1).saturating_sub(self.sums.len()));
    }

    pub fn len(&self) -> usize {
        self.heights.len()
    }

    /// Заменяет элементы диапазона новыми с примерной высотой.
    pub fn splice(&mut self, range: Range<usize>, estimates: impl Iterator<Item = f32>) {
        let start = range.start;
        let len = self.len();
        let previous = (range.len() == 1).then(|| self.heights[start]);
        self.heights.splice(range, estimates);
        if let Some(old) = previous
            && self.len() == len
        {
            self.adjust(start, old);
        } else {
            self.rebuild();
        }
    }

    /// В предпросмотре отступы растут вместе с масштабом. Округляем до
    /// сравнения, иначе несколько шагов меньше допуска оставляют у каждого
    /// блока долю пункта от прошлого масштаба, а ниже они складываются.
    pub fn measure_block(&mut self, index: usize, height: f32) -> bool {
        self.measure(index, (height * 2.).round() * 0.5)
    }

    /// `true`, если высота изменилась и место следующих элементов другое.
    pub fn measure(&mut self, index: usize, height: f32) -> bool {
        let old = self.heights[index];
        if (old - height).abs() < 0.5 {
            return false;
        }
        self.heights[index] = height;
        self.adjust(index, old);
        true
    }

    fn adjust(&mut self, index: usize, old: f32) {
        let delta = f64::from(self.heights[index]) - f64::from(old);
        let first = self.hidden.partition_point(|range| range.end <= index);
        if delta == 0. || self.hidden.get(first).is_some_and(|r| r.contains(&index)) {
            return;
        }
        let mut i = index + 1;
        while i <= self.len() {
            self.sums[i] += delta;
            i += i & i.wrapping_neg();
        }
    }

    pub fn top(&self, mut index: usize) -> f32 {
        if index > self.len() {
            return 0.;
        }
        let mut sum = 0.;
        while index != 0 {
            sum += self.sums[index];
            index &= index - 1;
        }
        sum as f32
    }

    pub fn total(&self) -> f32 {
        self.top(self.len())
    }

    /// Элемент на этой высоте, первый или последний за краями.
    pub fn at(&self, y: f32) -> usize {
        // Последняя верхняя граница не ниже y. При равенстве пропускаем
        // свёрнутые строки. Сравнение в тех же координатах, что и top().
        let mut step = self.len().next_power_of_two();
        let (mut index, mut sum) = (0, 0.);
        while step > 0 {
            let next = index + step;
            if next <= self.len() && (sum + self.sums[next]) as f32 <= y {
                sum += self.sums[next];
                index = next;
            }
            step >>= 1;
        }
        index.min(self.len().saturating_sub(1))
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
            self.rebuild();
        }
    }

    fn rebuild(&mut self) {
        self.sums.clear();
        self.sums.push(0.);
        self.sums
            .extend(self.heights.iter().copied().map(f64::from));
        for range in &self.hidden {
            // Список свёрнутых строк и длина текста обновляются по очереди.
            let end = range.end.min(self.len());
            if range.start < end {
                self.sums[range.start + 1..=end].fill(0.);
            }
        }
        for i in 1..=self.len() {
            let parent = i + (i & i.wrapping_neg());
            if parent <= self.len() {
                self.sums[parent] += self.sums[i];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_lines_keep_their_height_at_the_end_of_a_large_file() {
        let mut stack = Stack::default();
        let n = 1_000_000;
        stack.splice(0..0, std::iter::repeat_n(18.5, n));
        assert_eq!(stack.total(), 18_500_000.);
        stack.hide(&[3..100, 1000..1003]);
        stack.measure(50, 42.);
        stack.measure(1, 20.5);
        assert_eq!(stack.total(), 18_498_152.);
        assert_eq!(stack.at(stack.top(3)), 100);
        stack.hide(&[]);
        assert_eq!(stack.total(), 18_500_025.5_f64 as f32);
    }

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
