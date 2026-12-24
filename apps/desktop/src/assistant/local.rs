//! Локальная сверка одного слова. Устаревший просмотр нельзя применить.
use super::Step;
use crate::request::Request;
use egui::Ui;
use ro_i18n::Language;
use ro_shell::Target;

#[test]
fn suggests_digits_only_for_numeric_words() {
    assert_eq!(suggest("1О5,0"), "105,0");
    assert_eq!(suggest("ООО"), "ООО");
    assert_eq!(suggest("O2-code"), "O2-code");
    assert_eq!(suggest("1I2"), "112");
}

fn suggest(before: &str) -> String {
    if before.chars().any(|c| c.is_ascii_digit())
        && before
            .chars()
            .all(|c| c.is_ascii_digit() || ".,+-oOоОlI".contains(c))
    {
        before
            .replace(['o', 'O', 'о', 'О'], "0")
            .replace(['l', 'I'], "1")
    } else {
        before.into()
    }
}

#[derive(Default)]
pub(super) struct Review {
    key: Option<(Target, [usize; 3])>,
    text: String,
    checked: Option<Vec<String>>,
    skip: usize,
}

impl Review {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        l: Language,
        target: Target,
        session: &ro_pdf::PdfSession,
        page: usize,
        output: &mut Vec<Request>,
    ) {
        let selection = session.selection();
        let region = selection.region;
        let page = if region.is_some() {
            selection.page
        } else {
            page
        };
        let Some(source) = session.model().pages.get(page) else {
            return;
        };
        if self
            .key
            .is_some_and(|(key, at)| key != target || at[0] != page)
        {
            *self = Self::default();
        }
        let words = source.ocr.iter().enumerate().flat_map(|(layer, content)| {
            content
                .words
                .iter()
                .enumerate()
                .map(move |(word, item)| ([page, layer, word], item))
        });
        let mut matches = words
            .filter(|(_, w)| region.map_or_else(|| w.is_doubtful(), |r| w.rect.intersects(&r)));
        let Some((at, word)) = matches.nth(self.skip) else {
            self.skip = 0;
            self.key = None;
            self.checked = None;
            ui.label(l.pick(
                "Выделите распознанное слово на странице.",
                "Select a recognized word on the page.",
            ));
            return;
        };
        if self.key != Some((target, at)) {
            self.key = Some((target, at));
            self.text = suggest(&word.text);
            self.checked = None;
        }
        ui.label(format!(
            "{} {} · {} {} · {} {} · {:.0}%",
            l.pick("Страница", "Page"),
            page + 1,
            l.pick("слой", "layer"),
            at[1] + 1,
            l.pick("слово", "word"),
            at[2] + 1,
            word.confidence
        ));
        ui.label(word.text.as_str());
        let label = ui.label(l.pick("Предлагаемая замена", "Suggested replacement"));
        if ui
            .add(ro_view_kit::singleline(&mut self.text).char_limit(512))
            .labelled_by(label.id)
            .changed()
        {
            self.checked = None;
        }
        let after = self.text.trim();
        if after.is_empty() || after.chars().any(|c| c.is_whitespace() || c.is_control()) {
            ui.label(l.pick("Введите одно слово.", "Enter one word."));
        } else if let Some(notes) = &self.checked {
            ui.strong(format!("{} → {after}", word.text));
            for note in notes {
                ui.label(note.as_str());
            }
            ui.label(l.pick(
                "Сверьте со сканом. Изменится только поисковый текст.",
                "Compare with the scan. Only the searchable text will change.",
            ));
            if ui
                .button(l.pick("Подтвердить слово", "Confirm word"))
                .clicked()
            {
                output.push(Step::ConfirmWord(target, at, after.to_owned()).into());
                self.checked = None;
            }
        } else if ui
            .button(l.pick("Проверить исправление", "Check correction"))
            .clicked()
        {
            self.checked = Some(if after == word.text {
                Vec::new()
            } else {
                ro_commands::ocr_doubts(word, after, l)
            });
        }
        ui.horizontal(|ui| {
            if self.skip > 0 && ui.button(l.pick("Назад", "Back")).clicked() {
                self.skip -= 1;
            }
            if matches.next().is_some() && ui.button(l.pick("Дальше", "Next")).clicked() {
                self.skip += 1;
            }
        });
    }
}
