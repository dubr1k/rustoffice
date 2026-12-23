use egui::text::{LayoutJob, TextFormat};
use egui::text_selection::LabelSelectionState;
use egui::{Align, Label, Stroke, Ui, WidgetInfo};
use ro_equations_view::Drawing;
use ro_markdown::Inline;
use ro_view_kit::{GAP, caret};

use crate::copying::marked;

/// Формула внутри отрывка.
struct Formula {
    /// Номер символа, который держит место.
    symbol: usize,
    /// Запись, которая попадёт в буфер обмена.
    notation: String,
    drawing: Drawing,
    /// Оформление соседнего текста.
    format: TextFormat,
}

/// Запись формулы вместе со знаками доллара, как в исходнике.
fn notation(inline: &Inline) -> String {
    let mark = if inline.style.display { "$$" } else { "$" };
    format!("{mark}{}{mark}", inline.text.trim())
}

/// Текст с формулами, который выводится одной надписью.
pub(crate) struct Passage {
    job: LayoutJob,
    /// Место текста по высоте строки.
    valign: Align,
    count: usize,
    formulas: Vec<Formula>,
    /// Текст для чтения вслух: вместо формулы её запись.
    spoken: String,
}

impl Passage {
    pub fn new(valign: Align) -> Self {
        Self {
            job: LayoutJob::default(),
            valign,
            count: 0,
            formulas: Vec::new(),
            spoken: String::new(),
        }
    }

    pub fn text(&mut self, text: &str, mut format: TextFormat) {
        format.valign = self.valign;
        self.count += text.chars().count();
        self.spoken.push_str(text);
        self.job.append(text, 0.0, format);
    }

    pub fn formula(&mut self, ui: &Ui, drawing: Drawing, inline: &Inline, format: TextFormat) {
        let mut room = ro_equations_view::room(ui.ctx(), &drawing, &format);
        room.valign = self.valign;
        self.job.append(GAP, 0.0, room);
        self.spoken.push_str(inline.text.trim());
        self.formulas.push(Formula {
            symbol: self.count,
            notation: notation(inline),
            drawing,
            format,
        });
        self.count += 1;
    }

    /// Ширина без переносов.
    pub fn width(self, ui: &Ui) -> f32 {
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(self.job));
        galley.size().x
    }

    pub fn show(self, ui: &mut Ui) {
        if self.count == 0 {
            return;
        }
        if self.formulas.is_empty() {
            ui.add(Label::new(self.job).wrap().selectable(true));
            return;
        }
        let label = Label::new(self.job).wrap().selectable(true);
        let (at, galley, response) = label.layout_in_ui(ui);
        let spoken = &self.spoken;
        response.widget_info(|| WidgetInfo::labeled(egui::accesskit::Role::Label, true, spoken));
        if !ui.is_rect_visible(response.rect) {
            return;
        }
        let color = ui.visuals().text_color();
        let marks = self.formulas.iter();
        let marks = marks.map(|formula| (formula.symbol, formula.notation.as_str()));
        let shown = marked(ui.ctx(), &galley, marks);
        LabelSelectionState::label_text_selection(ui, &response, at, shown, color, Stroke::NONE);
        for formula in &self.formulas {
            if let Some((_, rect)) = caret::symbol(&galley, formula.symbol) {
                let rect = rect.translate(at.to_vec2());
                let origin = ro_equations_view::origin(ui.ctx(), rect, &formula.format);
                formula.drawing.paint(ui.painter(), origin);
            }
        }
    }
}
