//! Новая формула: запись, образцы частей и вид до вставки.

use egui::{FontId, Key, Label, RichText, TextEdit, Ui};
use ro_i18n::Localize;
use ro_shell::Action;
use ro_view_kit::Kit;
use ro_writer::Equation;
use ro_writer_view::formula_sample;

use crate::inspector::heading;
use crate::request::Request;

/// Части, которые кнопка дописывает в конец записи: подпись, запись и названия.
const SAMPLES: [(&str, &str, &str, &str); 8] = [
    ("a/b", r"\frac{a}{b}", "Дробь", "Fraction"),
    ("xⁿ", "x^n", "Верхний индекс", "Superscript"),
    ("xᵢ", "x_i", "Нижний индекс", "Subscript"),
    ("√", r"\sqrt{x}", "Корень", "Root"),
    ("∑", r"\sum_{i=1}^n{a_i}", "Сумма", "Sum"),
    ("∫", r"\int_a^b{f}", "Интеграл", "Integral"),
    ("( )", r"\left(x\right)", "Скобки", "Brackets"),
    (
        "[ ]",
        r"\begin{pmatrix}a & b \\ c & d\end{pmatrix}",
        "Матрица",
        "Matrix",
    ),
];

#[derive(Default)]
pub(super) struct Fresh {
    text: String,
    wants_focus: bool,
}

impl Fresh {
    pub fn focus(&mut self) {
        self.wants_focus = true;
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// Показывает поле. Возвращает `true`, когда оно больше не нужно.
    pub fn show(&mut self, ui: &mut Ui, kit: &mut Kit, output: &mut Vec<Request>) -> bool {
        let language = kit.language;
        heading(ui, language.pick("Новая формула", "New equation"));
        ui.horizontal_wrapped(|ui| {
            for (sign, sample, russian, english) in SAMPLES {
                let name = language.pick(russian, english);
                let button = ui.button(sign).on_hover_text(name);
                button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                if button.clicked() {
                    self.text.push_str(sample);
                    self.wants_focus = true;
                }
            }
        });
        let label =
            ui.label(RichText::new(language.pick("Запись как в LaTeX", "LaTeX notation")).weak());
        let field = TextEdit::multiline(&mut self.text)
            .font(FontId::monospace(13.0))
            .desired_width(f32::INFINITY)
            .desired_rows(2)
            .return_key(None);
        let field = ui.add(field).labelled_by(label.id);
        if std::mem::take(&mut self.wants_focus) {
            field.request_focus();
            field.scroll_to_me(None);
        }
        let parsed = Equation::parse(&self.text);
        match &parsed {
            Ok(equation) => formula_sample(ui, kit, equation, &equation.to_string()),
            Err(error) if !self.is_empty() => {
                let text = RichText::new(error.localize(language)).color(kit.colors.warning);
                ui.add(Label::new(text).wrap());
            }
            Err(_) => {}
        }
        let is_entered = field.has_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        let mut is_done = false;
        ui.horizontal(|ui| {
            let insert = egui::Button::new(language.pick("Вставить", "Insert"));
            let is_pressed = ui.add_enabled(parsed.is_ok(), insert).clicked();
            if parsed.is_ok() && (is_pressed || is_entered) {
                let text = std::mem::take(&mut self.text);
                output.push(Request::Commit(Action::InsertEquation(text)));
                is_done = true;
            }
            is_done |= ui.button(language.pick("Отмена", "Cancel")).clicked();
        });
        is_done
    }
}
