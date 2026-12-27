//! Подчёркивание ошибок правописания. Проверенный текст запоминается, поэтому
//! кадр без правок словари не читает.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use egui::{Color32, Galley, Painter, Pos2, Rect, Stroke, pos2};
use ro_spelling::{Own, Speller};

/// Волна видна и на белой бумаге, и на тёмном фоне исходника.
const WAVE: Color32 = Color32::from_rgb(0xE0, 0x3E, 0x36);
/// Запас проверенных абзацев. Больше на экране не бывает.
const MAX_KNOWN: usize = 4096;
/// Подсказок в меню и на панели.
const HINTS: usize = 6;

#[derive(Default)]
pub struct Proof {
    /// Подчёркивать ли ошибки.
    pub is_on: bool,
    /// Слово, которое сейчас набирают. Оно ещё не закончено.
    pub unfinished: Option<String>,
    /// Меняется, когда меняется набор своих слов.
    pub version: u64,
    own: Own,
    /// Слова, пропущенные до закрытия программы.
    skipped: Own,
    is_loading: bool,
    known: RefCell<HashMap<String, Arc<[Range<usize>]>>>,
    hints: RefCell<HashMap<String, Arc<[String]>>>,
}

impl Proof {
    /// Готовит словари в стороне от интерфейса. `true` — ими можно
    /// пользоваться.
    pub fn prepare(&mut self, ctx: &egui::Context) -> bool {
        if Speller::ready().is_some() {
            return true;
        }
        if !self.is_loading {
            self.is_loading = true;
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                Speller::shared();
                ctx.request_repaint();
            });
        }
        false
    }

    /// Личный словарь.
    pub fn own(&self) -> &Own {
        &self.own
    }

    pub fn set_own(&mut self, own: Own) {
        self.own = own;
        self.forget();
    }

    /// Добавляет слово в личный словарь.
    pub fn learn(&mut self, word: &str) {
        self.skipped.remove(word);
        self.own.add(word);
        self.forget();
    }

    /// Возвращает слово в проверку, в том числе после временного пропуска.
    pub fn unlearn(&mut self, word: &str) {
        self.own.remove(word);
        self.skipped.remove(word);
        self.forget();
    }

    /// Не считать слово ошибкой, пока открыта программа.
    pub fn skip(&mut self, word: &str) {
        self.skipped.add(word);
        self.forget();
    }

    /// Личные и пропущенные слова вместе.
    pub fn accepted(&self) -> Own {
        let words = self.own.iter().chain(self.skipped.iter());
        Own::new(words.map(str::to_owned))
    }

    fn forget(&mut self) {
        self.version += 1;
        self.known.get_mut().clear();
    }

    fn mistakes(&self, text: &str) -> Arc<[Range<usize>]> {
        let Some(speller) = Speller::ready() else {
            return Arc::default();
        };
        let mut known = self.known.borrow_mut();
        if let Some(found) = known.get(text) {
            return Arc::clone(found);
        }
        if known.len() >= MAX_KNOWN {
            known.clear();
        }
        let mut found = speller.mistakes(text, &self.own);
        found.retain(|range| !self.skipped.has(&text[range.clone()]));
        let found: Arc<[Range<usize>]> = found.into();
        known.insert(text.to_owned(), Arc::clone(&found));
        found
    }

    /// Чем заменить слово.
    pub fn suggest(&self, word: &str) -> Arc<[String]> {
        let Some(speller) = Speller::ready() else {
            return Arc::default();
        };
        let mut hints = self.hints.borrow_mut();
        let found = hints
            .entry(word.to_owned())
            .or_insert_with(|| speller.suggest(word, HINTS).into());
        Arc::clone(found)
    }

    /// Подчёркивает ошибки текста. `symbol` переводит байт текста в номер
    /// символа вёрстки, `at` — место вёрстки на экране.
    pub fn mark(
        &self,
        painter: &Painter,
        galley: &Galley,
        at: Pos2,
        text: &str,
        symbol: impl Fn(usize) -> usize,
    ) {
        self.mark_except(painter, galley, at, text, symbol, |r| {
            self.unfinished.as_deref() == Some(&text[r])
        });
    }

    /// Отдельный редактор со своей кареткой (например, модуль VBA).
    pub fn mark_all(
        &self,
        painter: &Painter,
        galley: &Galley,
        at: Pos2,
        text: &str,
        symbol: impl Fn(usize) -> usize,
    ) {
        self.mark_except(painter, galley, at, text, symbol, |_| false);
    }

    /// Редактор знает позицию каретки внутри этого фрагмента. Остальные
    /// вхождения того же слова в документе остаются подчёркнутыми.
    pub fn mark_at(
        &self,
        painter: &Painter,
        galley: &Galley,
        at: Pos2,
        text: &str,
        symbol: impl Fn(usize) -> usize,
        caret: Option<usize>,
    ) {
        self.mark_except(painter, galley, at, text, symbol, |r| Some(r.end) == caret);
    }

    fn mark_except(
        &self,
        painter: &Painter,
        galley: &Galley,
        at: Pos2,
        text: &str,
        symbol: impl Fn(usize) -> usize,
        skip: impl Fn(Range<usize>) -> bool,
    ) {
        if !self.is_on {
            return;
        }
        for range in self.mistakes(text).iter() {
            if skip(range.clone()) {
                continue;
            }
            for line in lines(galley, symbol(range.start)..symbol(range.end)) {
                wave(painter, line.translate(at.to_vec2()));
            }
        }
    }
}

/// Место под каждой строкой, которую занимает слово.
fn lines(galley: &Galley, range: Range<usize>) -> Vec<Rect> {
    let mut output = Vec::new();
    let mut start = 0;
    for row in &galley.rows {
        let from = range.start.max(start) - start;
        let to = range.end.saturating_sub(start).min(row.glyphs.len());
        if let Some(glyphs) = row.glyphs.get(from..to)
            && let (Some(first), Some(last)) = (glyphs.first(), glyphs.last())
        {
            let left = row.pos.x + first.pos.x;
            let right = row.pos.x + last.pos.x + last.advance_width;
            let top = row.pos.y + first.pos.y + first.font_height * 0.06;
            let bottom = top + (first.font_height * 0.1).clamp(1.5, 4.0);
            output.push(Rect::from_min_max(pos2(left, top), pos2(right, bottom)));
        }
        start += row.char_count_including_newline().0;
        if start >= range.end {
            break;
        }
    }
    output
}

fn wave(painter: &Painter, area: Rect) {
    if !area.intersects(painter.clip_rect()) {
        return;
    }
    let step = area.height().max(1.5);
    let count = (area.width() / step).ceil().clamp(1.0, 500.0) as usize;
    let points = (0..=count).map(|index| {
        let y = match index % 2 {
            0 => area.bottom(),
            _ => area.top(),
        };
        pos2((area.left() + index as f32 * step).min(area.right()), y)
    });
    let width = (step * 0.4).clamp(1.0, 1.5);
    painter.line(points.collect(), Stroke::new(width, WAVE));
}
