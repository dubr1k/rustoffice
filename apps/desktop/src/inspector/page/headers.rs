//! Постоянные надписи и нумерация на диапазоне страниц PDF.

use std::fmt::Alignment;

use egui::{ComboBox, DragValue, Ui};
use ro_i18n::{Language, Localize, tr};
use ro_pdf::{Numbering, PageLabel, PdfSession};
use ro_session::DocumentId;
use ro_shell::{Action, actions::PageAction};

use crate::request::Request;

#[derive(Default)]
pub(super) struct Headers {
    document: Option<DocumentId>,
    first: usize,
    last: usize,
    label: PageLabel,
}

impl Headers {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        l: Language,
        session: &PdfSession,
        output: &mut Vec<Request>,
    ) {
        let count = session.model().pages.len();
        if count == 0 {
            return;
        }
        let selected = session.selection().pages();
        if self.document != Some(session.id()) {
            *self = Self {
                document: Some(session.id()),
                first: 1,
                last: count,
                ..Self::default()
            };
            if selected.len() > 1 {
                self.first = selected.start.saturating_add(1);
                self.last = selected.end;
            }
        }
        self.first = self.first.clamp(1, count);
        self.last = self.last.clamp(1, count);

        ui.push_id(("pdf headers", session.id()), |ui| {
            let title = l.pick("Колонтитулы и номера страниц", "Headers and page numbers");
            ui.collapsing(title, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(l.pick("Все страницы", "All pages")).clicked() {
                        self.first = 1;
                        self.last = count;
                    }
                    let name = if selected.len() > 1 {
                        l.pick("Выделенные", "Selected pages")
                    } else {
                        l.pick("Текущая", "Current page")
                    };
                    if ui.button(name).clicked() {
                        self.first = selected.start.saturating_add(1).min(count);
                        self.last = selected.end.min(count);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let from = ui.label(l.pick("С", "From"));
                    ui.add(DragValue::new(&mut self.first).range(1..=count))
                        .labelled_by(from.id);
                    let to = ui.label(l.pick("по", "to"));
                    ui.add(DragValue::new(&mut self.last).range(1..=count))
                        .labelled_by(to.id);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.label.top, true, l.pick("Сверху", "Header"));
                    ui.selectable_value(&mut self.label.top, false, l.pick("Снизу", "Footer"));
                });
                position(ui, l, &mut self.label);
                numbering(ui, l, &mut self.label);
                let numbered = self.label.numbering != Numbering::None;
                let prefix = if numbered {
                    l.pick("Перед номером", "Before the number")
                } else {
                    l.pick("Текст", "Text")
                };
                field(ui, prefix, &mut self.label.prefix);
                // Текст, введённый до отключения номера, остаётся видимым.
                if numbered || !self.label.suffix.is_empty() {
                    let suffix = if numbered {
                        l.pick("После номера", "After the number")
                    } else {
                        l.pick("Окончание", "Ending")
                    };
                    field(ui, suffix, &mut self.label.suffix);
                }
                let Some(distance) = self.last.checked_sub(self.first) else {
                    ui.label(l.pick(
                        "Последняя страница должна идти после первой или совпадать с ней.",
                        "The last page cannot be before the first.",
                    ));
                    return;
                };
                match (self.label.text(0), self.label.text(distance)) {
                    (Ok(first), Ok(last)) => {
                        let example = if first == last {
                            last
                        } else {
                            format!("{first} … {last}")
                        };
                        ui.label(tr!(l, "Образец   {example}", "Preview  {example}"));
                    }
                    (Err(error), _) | (_, Err(error)) => {
                        ui.label(error.localize(l));
                        return;
                    }
                }
                if numbered {
                    ui.checkbox(&mut self.label.renumber, l.pick(
                        "Перенумеровать после перестановки",
                        "Renumber after reordering",
                    ));
                } else {
                    self.label.renumber = false;
                }
                let button = if self.label.renumber {
                    ui.weak(l.pick(
                        "Выберите прежний шаблон и положение. Нужен полный набор номеров RustOffice без повторов и ручных правок.",
                        "Use the original format and position. All RustOffice numbers must be present, unique and unedited.",
                    ));
                    l.pick("Перенумеровать страницы", "Renumber pages")
                } else {
                    ui.weak(l.pick(
                        "Добавятся отдельные надписи. При перестановке страниц номера сохранятся.",
                        "Each page gets editable text. Reordering pages keeps their numbers.",
                    ));
                    l.pick("Добавить колонтитулы", "Add headers or footers")
                };
                if ui.button(button).clicked() {
                    let pages = self.first - 1..self.last;
                    let action = PageAction::Labels(pages, self.label.clone());
                    output.push(Action::from(action).into());
                }
            });
        });
    }
}

fn position(ui: &mut Ui, l: Language, label: &mut PageLabel) {
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut label.align, Alignment::Left, l.pick("Слева", "Left"));
        ui.selectable_value(
            &mut label.align,
            Alignment::Center,
            l.pick("По центру", "Center"),
        );
        ui.selectable_value(
            &mut label.align,
            Alignment::Right,
            l.pick("Справа", "Right"),
        );
    });
    let edge = if label.top {
        l.pick("От верха, пт", "From top, pt")
    } else {
        l.pick("От низа, пт", "From bottom, pt")
    };
    margin(ui, l, edge, &mut label.edge_margin);
    let side = match label.align {
        Alignment::Center => {
            label.side_margin = None;
            return;
        }
        Alignment::Left => l.pick("От левого края, пт", "From left, pt"),
        Alignment::Right => l.pick("От правого края, пт", "From right, pt"),
    };
    margin(ui, l, side, &mut label.side_margin);
}

fn margin(ui: &mut Ui, l: Language, title: &str, margin: &mut Option<f32>) {
    ui.horizontal_wrapped(|ui| {
        let name = ui.label(title);
        let mut points = margin.unwrap_or(18.0);
        let field = DragValue::new(&mut points)
            .speed(0.5)
            .max_decimals(2)
            .range(0.0..=14_400.0);
        if ui.add(field).labelled_by(name.id).changed() {
            *margin = Some(points);
        }
        if ui
            .selectable_label(margin.is_none(), l.pick("Авто", "Auto"))
            .on_hover_text(l.pick(
                "18 пт или меньше для маленьких страниц",
                "18 pt or less on small pages",
            ))
            .clicked()
        {
            *margin = margin.is_none().then_some(points);
        }
    });
}

fn field(ui: &mut Ui, title: &str, value: &mut String) {
    let name = ui.label(title);
    let input = ro_view_kit::singleline(value)
        .desired_width(f32::INFINITY)
        .char_limit(512);
    ui.add(input).labelled_by(name.id);
}

fn numbering(ui: &mut Ui, l: Language, label: &mut PageLabel) {
    let choices = [
        (Numbering::None, l.pick("Без номера", "No number")),
        (Numbering::Decimal, "1, 2, 3"),
        (Numbering::RomanUpper, "I, II, III"),
        (Numbering::RomanLower, "i, ii, iii"),
        (Numbering::LettersUpper, "A, B, C"),
        (Numbering::LettersLower, "a, b, c"),
    ];
    let name = choices
        .iter()
        .find(|(kind, _)| *kind == label.numbering)
        .map_or("", |(_, name)| *name);
    ui.horizontal_wrapped(|ui| {
        let title = ui.label(l.pick("Нумерация", "Numbering"));
        ComboBox::from_id_salt("numbering")
            .selected_text(name)
            .show_ui(ui, |ui| {
                for (kind, name) in choices {
                    ui.selectable_value(&mut label.numbering, kind, name);
                }
            })
            .response
            .labelled_by(title.id);
        if ui
            .button("Bates")
            .on_hover_text(l.pick(
                "Шесть цифр с нулями слева, например 000001",
                "Six digits with leading zeros, e.g. 000001",
            ))
            .clicked()
        {
            label.numbering = Numbering::Decimal;
            label.digits = 6;
        }
    });
    if label.numbering == Numbering::None {
        return;
    }
    let range = match label.numbering {
        Numbering::RomanUpper | Numbering::RomanLower => 1..=3999,
        Numbering::Decimal => 0..=u32::MAX,
        _ => 1..=u32::MAX,
    };
    ui.horizontal_wrapped(|ui| {
        let start = ui.label(l.pick("Начать с", "Start at"));
        ui.add(DragValue::new(&mut label.start).range(range))
            .labelled_by(start.id);
        if label.numbering == Numbering::Decimal {
            let digits = ui.label(l.pick("Цифр", "Digits"));
            ui.add(DragValue::new(&mut label.digits).range(1..=10))
                .labelled_by(digits.id);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_pdf::{Document, Page, Selection};
    use ro_shell::Command;
    use ro_stage::{Stage, click};

    #[test]
    fn bates_uses_the_selected_range_and_sends_one_action() {
        let mut session = PdfSession::new(Document {
            pages: vec![Page::blank(300., 400.); 4],
            ..Document::default()
        });
        session.select(Selection::of_pages(1..3));
        let mut stage = Stage::new(360., 860.);
        let mut panel = Headers::default();
        let mut requests = Vec::new();
        let mut show = |ui: &mut Ui| {
            panel.show(ui, Language::English, &session, &mut requests);
        };
        stage.frame(Vec::new(), &mut show);
        for title in [
            "Headers and page numbers",
            "Header",
            "Right",
            "Bates",
            "Add headers or footers",
        ] {
            let at = stage
                .find(title)
                .unwrap_or_else(|| panic!("{title}: {}", stage.text()))
                .center();
            stage.frame(click(at.x, at.y), &mut show);
            for _ in 0..3 {
                stage.frame(Vec::new(), &mut show);
            }
        }
        let [Request::Command(Command::Edit(Action::Page(PageAction::Labels(pages, label))))] =
            &requests[..]
        else {
            panic!("ожидалось одно действие для диапазона страниц");
        };
        assert_eq!(pages, &(1..3));
        assert!(label.top);
        assert_eq!(label.align, Alignment::Right);
        assert_eq!(label.side_margin, None);
        assert_eq!(label.edge_margin, None);
        assert_eq!(label.text(1).unwrap(), "000002");
    }
}
