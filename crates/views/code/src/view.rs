//! Окно с кодом.

use std::ops::Range;
use std::sync::Arc;

use egui::text::{CCursor, CCursorRange, LayoutJob};
use egui::text_edit::TextEditState;
use egui::{
    Align, Align2, Event, FontId, Galley, Id, Key, Margin, Rect, Response, ScrollArea, Sense,
    Shape, TextBuffer, TextEdit, TextStyle, Ui, pos2, vec2,
};
use ro_view_kit::{Colors, Kit};

use crate::paint::{self, Span};
use crate::{blocks, prose, typing};
use ro_view_kit::code::{Folds, Indent};

/// Просвет между номерами строк и текстом.
const GAP: f32 = 12.0;
/// Радиус точки останова.
const MARK: f32 = 4.0;

/// Что вид спрашивает о языке.
pub struct Grammar {
    /// Участки текста по порядку, без пересечений.
    pub spans: fn(&str) -> Vec<Span>,
    /// Байты исходника с обычным текстом внутри участка кода.
    pub prose: fn(&str, &Span) -> Option<Range<usize>>,
    /// Начинает ли строка блок: следующая получает отступ больше.
    pub opens: fn(&str) -> bool,
    /// Первая и последняя строка каждого блока, с нуля.
    pub blocks: fn(&str) -> Vec<(usize, usize)>,
}

/// Отмеченные строки. Счёт с единицы.
#[derive(Debug, Clone, Copy, Default)]
pub struct Marks<'a> {
    /// Строка с ошибкой.
    pub wrong: Option<usize>,
    /// Точки останова.
    pub stops: &'a [usize],
    /// Строка, на которой остановлено исполнение.
    pub current: Option<usize>,
}

/// Что случилось с кодом за кадр.
pub struct Shown {
    pub response: Response,
    /// Строка, у номера которой щёлкнули.
    pub margin: Option<usize>,
}

/// Раскрашенный текст. Пересобирается после правки и смены темы.
struct Prepared {
    text: String,
    colors: Colors,
    job: LayoutJob,
    prose: Option<Vec<prose::Part>>,
    index: blocks::Index,
}

/// Состояние окна с кодом: прокрутка и подготовленная раскраска.
#[derive(Default)]
pub struct CodeView {
    prepared: Option<Prepared>,
    /// Строка, которую нужно показать, с нуля.
    wanted: Option<usize>,
    /// Строка с курсором, с единицы.
    line: Option<usize>,
    folds: Folds,
    field: Option<Id>,
}

impl CodeView {
    pub fn unfold_all(&mut self) {
        self.folds.clear();
    }

    /// Прокручивает к строке. Счёт с единицы.
    pub fn reveal(&mut self, line: usize) {
        self.wanted = Some(line.saturating_sub(1));
    }

    /// Строка, на которой стоит курсор. Счёт с единицы.
    pub fn line(&self) -> Option<usize> {
        self.line
    }

    /// Показывает код, который нельзя менять. Выделение и копирование
    /// работают. `id` различает файлы: у каждого своя прокрутка.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        id: Id,
        code: &str,
        grammar: &Grammar,
        marks: &Marks<'_>,
    ) -> Shown {
        self.draw(ui, kit, id, &mut &*code, grammar, marks)
    }

    /// Показывает код, который можно менять. Правка меняет только `code`.
    pub fn edit(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        id: Id,
        code: &mut String,
        grammar: &Grammar,
        marks: &Marks<'_>,
    ) -> Shown {
        let focus = ui.memory(|memory| memory.has_focus(id));
        if focus
            && self.field == Some(id)
            && let Some(known) = self.prepared.as_ref().filter(|known| known.text == *code)
        {
            known.index.keys(ui, id, &mut self.folds);
        }
        let is_shifted = focus && indent(ui, id, code, grammar, step(kit, code));
        let mut shown = self.draw(ui, kit, id, code, grammar, marks);
        if is_shifted {
            shown.response.mark_changed();
        }
        shown
    }

    fn draw(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        id: Id,
        code: &mut dyn TextBuffer,
        grammar: &Grammar,
        marks: &Marks<'_>,
    ) -> Shown {
        let colors = kit.colors;
        if self.field != Some(id) {
            self.field = Some(id);
            self.folds.clear();
            self.line = None;
        }
        let folds = &mut self.folds;
        if let Some(line) = self.wanted.or_else(|| marks.current?.checked_sub(1)) {
            folds.reveal(line, line);
        }
        let mut style = kit.code;
        style.indent = step(kit, code.as_str());
        let font = TextStyle::Monospace.resolve(ui.style());
        let count = code.as_str().split('\n').count();
        let digits = ui.painter().layout_no_wrap(
            "0".repeat(count.to_string().len().max(3)),
            font.clone(),
            colors.weak,
        );
        let gutter = digits.size().x + GAP;
        let prepared = &mut self.prepared;
        let wanted = &mut self.wanted;
        let area = ScrollArea::both().id_salt(id).auto_shrink([false, false]);
        let line = &mut self.line;
        let shown = area.show(ui, |ui| {
            let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, _: f32| -> Arc<Galley> {
                let text = buffer.as_str();
                if prepared.as_ref().is_some_and(|p| p.text != text) {
                    folds.clear();
                }
                let is_ready = |known: &&mut Prepared| {
                    known.text == text
                        && known.colors == colors
                        && (!kit.proof.is_on || known.prose.is_some())
                };
                let job = match prepared.as_mut().filter(is_ready) {
                    Some(known) => known.job.clone(),
                    None => {
                        let spans = (grammar.spans)(text);
                        let job = paint::job(text, &spans, &font, &colors);
                        let prose = kit.proof.is_on.then(|| {
                            let ranges =
                                spans.iter().filter_map(|span| (grammar.prose)(text, span));
                            prose::parts(text, ranges)
                        });
                        let known = Prepared {
                            index: blocks::Index::new(text, &spans, grammar),
                            text: text.to_owned(),
                            colors,
                            job: job.clone(),
                            prose,
                        };
                        *prepared = Some(known);
                        job
                    }
                };
                blocks::folded(ui.painter().layout_job(job), folds)
            };
            let under = ui.painter().add(Shape::Noop);
            let output = ui
                .horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(gutter + GAP + blocks::WIDTH);
                    TextEdit::multiline(code)
                        .id(id)
                        .code_editor()
                        .frame(egui::Frame::NONE)
                        .margin(Margin::symmetric(0, 4))
                        .desired_width(f32::INFINITY)
                        .layouter(&mut layouter)
                        .show(ui)
                })
                .inner;
            if let Some(line) = wanted.take()
                && let Some(row) = output.galley.rows.get(line)
            {
                let rect = row.rect().translate(output.galley_pos.to_vec2());
                // Слева остаётся место для номера.
                let rect = rect
                    .with_max_x(rect.min.x)
                    .expand2(vec2(gutter + GAP + blocks::WIDTH, 0.0));
                ui.scroll_to_rect(rect, Some(Align::Center));
            }
            let top = output.galley_pos.y;
            let clip = ui.clip_rect();
            // Поле лежит на окрашенной панели VBA. Подложка строки рассчитана
            // для фона редактора и на самой панели почти неразличима.
            let mut background = vec![Shape::rect_filled(clip, 0., colors.surface)];
            let mut active = None;
            if let Some(known) = prepared.as_ref() {
                let index = &known.index;
                if let Some(range) = output.cursor_range {
                    let a = range.primary.index.0;
                    let b = range.secondary.index.0;
                    let current = index.line(a);
                    *line = Some(current + 1);
                    if folds.reveal(index.line(a.min(b)), index.line(a.max(b))) {
                        ui.ctx().request_repaint();
                    }
                    if let Some(row) = output.galley.rows.get(current) {
                        active = Some(current);
                        let band = Rect::from_x_y_ranges(
                            clip.x_range(),
                            row.rect().translate(output.galley_pos.to_vec2()).y_range(),
                        );
                        background.push(Shape::rect_filled(band, 0., style.band(&colors)));
                    }
                    if a == b {
                        index.highlight(ui, kit, a, &output.galley, output.galley_pos);
                    }
                }
                let rows = &output.galley.rows;
                let start = rows.partition_point(|r| r.rect().bottom() + top <= clip.top());
                for row in &rows[start..] {
                    if row.pos.y + top > clip.bottom() {
                        break;
                    }
                    if row.size.y > 0. {
                        style.marks(ui.painter(), row, output.galley_pos, &colors, true);
                    }
                }
            }
            background.push(bands(ui, &output.galley, top, &colors, marks));
            ui.painter().set(under, Shape::Vec(background));
            if kit.proof.is_on
                && let Some(parts) = prepared.as_ref().and_then(|own| own.prose.as_deref())
            {
                prose::mark(
                    parts,
                    &kit.proof,
                    ui.painter(),
                    &output.galley,
                    output.galley_pos,
                );
            }
            numbers(ui, &output.galley, top, gutter, kit, marks, active);
            if let Some(known) = prepared.as_ref() {
                let origin = pos2(clip.left() + gutter + GAP / 2., top);
                known
                    .index
                    .controls(ui, kit, id, &output.galley, origin, folds);
            }
            let margin = clicked(ui, id, &output.galley, top, gutter);
            Shown {
                response: output.response.response,
                margin,
            }
        });
        shown.inner
    }
}

/// Отступы: Enter продолжает отступ строки, Tab сдвигает выделенные строки.
/// `true` — текст изменился ещё до поля.
fn indent(ui: &Ui, id: Id, code: &mut String, grammar: &Grammar, step: Indent) -> bool {
    let Some(mut state) = TextEditState::load(ui.ctx(), id) else {
        return false;
    };
    let Some(range) = state.cursor.char_range() else {
        return false;
    };
    let reverse = range.primary.index.0 < range.secondary.index.0;
    let range = range.primary.index.0.min(range.secondary.index.0)
        ..range.primary.index.0.max(range.secondary.index.0);
    let line = typing::before(code, range.start);
    let new_line = typing::new_line(line, (grammar.opens)(line), step);
    let mut shift = None;
    ui.input_mut(|input| {
        input.events.retain_mut(|event| {
            let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            match key {
                // Поле само заменит выделение этим текстом в свою очередь.
                Key::Enter if modifiers.is_none() && new_line != "\n" => {
                    *event = Event::Text(new_line.clone())
                }
                Key::Tab if modifiers.is_none() && range.is_empty() => {
                    *event = Event::Text(step.step().to_owned());
                }
                Key::Tab if modifiers.is_none() || modifiers.shift_only() => {
                    shift = Some(modifiers.shift);
                    return false;
                }
                _ => {}
            }
            true
        });
    });
    let Some(back) = shift else {
        return false;
    };
    let (text, range) = typing::shift(code, range, back, step);
    let is_changed = text != *code;
    *code = text;
    let (a, b) = if reverse {
        (range.end, range.start)
    } else {
        (range.start, range.end)
    };
    let range = CCursorRange::two(CCursor::new(a), CCursor::new(b));
    state.cursor.set_char_range(Some(range));
    state.store(ui.ctx(), id);
    is_changed
}

fn step(kit: &Kit, code: &str) -> Indent {
    match kit.code.indent {
        Indent::Auto => Indent::detect(code, Indent::Four),
        step => step,
    }
}

/// Полосы под отмеченными строками.
fn bands(ui: &Ui, galley: &Galley, top: f32, colors: &Colors, marks: &Marks<'_>) -> Shape {
    let clip = ui.clip_rect();
    let stops = marks.stops.iter().map(|line| (*line, colors.error, 0.12));
    let current = marks.current.map(|line| (line, colors.warning, 0.28));
    let all = stops.chain(current).filter_map(|(line, color, strength)| {
        let row = galley.rows.get(line.checked_sub(1)?)?.rect();
        let rows = (top + row.top())..=(top + row.bottom());
        let band = Rect::from_x_y_ranges(clip.x_range(), rows);
        Some(Shape::rect_filled(
            band,
            0.0,
            color.gamma_multiply(strength),
        ))
    });
    Shape::Vec(all.collect())
}

/// Строка, у номера которой щёлкнули.
fn clicked(ui: &Ui, id: Id, galley: &Galley, top: f32, gutter: f32) -> Option<usize> {
    let clip = ui.clip_rect();
    let strip = Rect::from_min_size(clip.min, vec2(gutter + GAP / 2.0, clip.height()));
    let response = ui.interact(strip, id.with("margin"), Sense::click());
    let place = response
        .interact_pointer_pos()
        .filter(|_| response.clicked())?;
    let below = |row: &egui::epaint::text::PlacedRow| top + row.rect().bottom() <= place.y;
    let index = galley.rows.partition_point(below);
    (index < galley.rows.len()).then_some(index + 1)
}

/// Номера видимых строк. Стоят на месте при прокрутке вбок.
fn numbers(
    ui: &Ui,
    galley: &Galley,
    top: f32,
    gutter: f32,
    kit: &Kit,
    marks: &Marks<'_>,
    active: Option<usize>,
) {
    let colors = &kit.colors;
    let clip = ui.clip_rect();
    let strip = Rect::from_min_size(clip.min, vec2(gutter + GAP / 2.0, clip.height()));
    let painter = ui.painter_at(clip);
    let margin = strip.with_max_x(strip.right() + blocks::WIDTH);
    painter.rect_filled(margin, 0.0, colors.panel);
    let font: FontId = TextStyle::Monospace.resolve(ui.style());
    // Строки одной высоты, поэтому первую видимую находит двоичный поиск.
    let first = galley
        .rows
        .partition_point(|row| top + row.rect().bottom() < clip.top());
    for (index, row) in galley.rows.iter().enumerate().skip(first) {
        if row.size.y == 0. {
            continue;
        }
        let y = top + row.rect().center().y;
        if y > clip.bottom() + row.rect().height() {
            break;
        }
        let is_active = active == Some(index);
        if is_active {
            painter.rect_filled(
                Rect::from_x_y_ranges(
                    margin.x_range(),
                    (top + row.rect().top())..=(top + row.rect().bottom()),
                ),
                0.,
                kit.code.band(colors),
            );
        }
        painter.text(
            pos2(strip.right() - GAP / 2.0, y),
            Align2::RIGHT_CENTER,
            index + 1,
            font.clone(),
            match marks.wrong == Some(index + 1) {
                true => colors.error,
                false if is_active => kit.code.accent(colors),
                false => colors.weak,
            },
        );
        if marks.stops.contains(&(index + 1)) {
            let place = pos2(strip.left() + MARK, y);
            painter.circle_filled(place, MARK, colors.error);
        }
    }
}
