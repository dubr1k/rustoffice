//! Члены, которые есть только у `Selection`: набор текста и клавиши.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;

use super::Word;
use super::font::carried;
use super::place::{after, between, linear, linear_end};
use super::range::Way;
use super::thing::{Span, Thing};
use super::write::selection;
use crate::given::{arranged, given as present, needed, nothing, whole};

impl Word {
    /// Новое выделение. Оформление, выбранное для прежнего места, забывается.
    pub(super) fn choose(&mut self, span: Span) {
        if self.chosen.span() != span {
            self.typing.clear();
        }
        self.chosen.set(span);
    }

    /// Печатает текст на месте выделения оформлением, выбранным для набора.
    fn type_text(&mut self, text: &str) -> Result<(), Fault> {
        let span = self.chosen.span();
        // Новый абзац не помнит прямого оформления, набор его продолжает.
        if text.contains(['\r', '\n'])
            && self.typing.is_empty()
            && let Ok(own) = self.model().paragraph(span.start.paragraph)
        {
            self.typing = carried(&own.content.format_before(span.start.offset));
        }
        let new = self.write(span, text)?;
        for change in self.typing.clone() {
            let edit = self.model().set_format(&selection(new), change);
            self.commit(edit)?;
        }
        self.chosen.set(Span::caret(new.end));
        Ok(())
    }

    pub(super) fn of_selection(&mut self, member: &str, given: &[Given]) -> Result<Value, Fault> {
        let own = self.chosen.clone();
        let span = own.span();
        match member {
            "typetext" => {
                let [text] = arranged(given, ["text"])?;
                let text = self.text(needed(present(&text))?)?;
                self.type_text(&text)?;
                Ok(Value::Empty)
            }
            "typeparagraph" => {
                nothing(given)?;
                self.type_text("\r")?;
                Ok(Value::Empty)
            }
            "typebackspace" => {
                nothing(given)?;
                if span.is_caret() {
                    let model = self.model();
                    let at = linear(model, span.start);
                    let Some(from) = at.checked_sub(1) else {
                        return Ok(Value::Empty);
                    };
                    own.set(between(model, from, at));
                }
                self.type_text("")?;
                Ok(Value::Empty)
            }
            "range" => {
                nothing(given)?;
                Ok(self.shown(span))
            }
            "homekey" | "endkey" => {
                let [unit, extend] = arranged(given, ["unit", "extend"])?;
                let extends = whole(&extend)?.unwrap_or(0) == 1;
                let way = self.way(&unit, 5)?;
                let around = self.around(span, &way)?;
                let model = self.model();
                let was = (linear(model, span.start), linear_end(model, span));
                let new = match (member, extends) {
                    ("homekey", true) => between(model, linear(model, around.start), was.1),
                    ("homekey", false) => Span::caret(around.start),
                    (_, true) => between(model, was.0, linear_end(model, around)),
                    (_, false) => Span::caret(match way {
                        Way::Story => around.end,
                        _ => after(model, around),
                    }),
                };
                self.choose(new);
                Ok(Value::Long(1))
            }
            "moveleft" | "moveright" | "moveup" | "movedown" => {
                let [unit, count, extend] = arranged(given, ["unit", "count", "extend"])?;
                let is_side = matches!(member, "moveleft" | "moveright");
                let count = self.count(&count)?;
                let is_ahead = matches!(member, "moveright" | "movedown");
                let step = if is_ahead { count } else { -count };
                // Вверх и вниз по строкам без вёрстки не сдвинуться.
                let Way::Pieces(unit) = self.way(&unit, if is_side { 1 } else { 5 })? else {
                    return Err(self.unsupported(Phrase::new(
                        "по ячейкам двигается Tables(…).Cell(…).Select",
                        "use Tables(…).Cell(…).Select to move between cells",
                    )));
                };
                let extends = whole(&extend)?.unwrap_or(0) == 1;
                let (from, is_free) = match (extends, is_ahead) {
                    (true, true) => (after(self.model(), span), false),
                    (true, false) => (span.start, false),
                    // Снятие выделения — первый шаг.
                    (false, true) => (after(self.model(), span), !span.is_caret()),
                    (false, false) => (span.start, !span.is_caret()),
                };
                let step = step - i64::from(is_free) * step.signum();
                let (at, done) = self.walk(from, unit, step);
                let model = self.model();
                let new = match (extends, is_ahead) {
                    (true, true) => between(model, linear(model, span.start), linear(model, at)),
                    (true, false) => between(model, linear(model, at), linear_end(model, span)),
                    _ => Span::caret(at),
                };
                self.choose(new);
                Ok(Value::whole_number(done.abs() + i64::from(is_free)))
            }
            "selectcell" | "selectrow" | "selectcolumn" => {
                nothing(given)?;
                let kind = match member {
                    "selectcell" => 12,
                    "selectrow" => 10,
                    _ => 9,
                };
                let new = self.around(span, &Way::Home(kind))?;
                self.choose(new);
                Ok(Value::Empty)
            }
            "type" => {
                nothing(given)?;
                Ok(Value::Long(if span.is_caret() { 1 } else { 2 }))
            }
            "istartactive" | "startisactive" => Ok(Value::Boolean(false)),
            "clearformatting" => {
                nothing(given)?;
                let own = super::thing::FontOwner::Text(own);
                self.of_font(&own, "reset", &[])
            }
            "escapekey" | "shrink" => {
                self.choose(Span::caret(span.start));
                Ok(Value::Empty)
            }
            "extend" | "copyformat" | "pasteformat" => Err(self.unsupported(Phrase::new(
                "эта команда выделения макросу недоступна",
                "this selection command is not available to macros",
            ))),
            _ => {
                let before = own.span();
                let done = self.of_range(&own, member, given)?;
                // Сдвиг выделения забывает оформление набора.
                if own.span() != before {
                    self.typing.clear();
                }
                Ok(done)
            }
        }
    }

    pub(super) fn selection_value(&self) -> Value {
        Thing::Selection.value()
    }
}
