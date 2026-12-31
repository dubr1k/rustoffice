//! Правка абзаца в инспекторе. Пока PDF не прошёл проверку записи,
//! черновик остаётся в поле и его можно исправить.

use std::ops::Range;

use egui::{Button, DragValue, Label, RichText, TextEdit, Ui};
use ro_i18n::{Language, Localize};
use ro_pdf::{Page, Paragraph, ParagraphFont, PdfSession};
use ro_session::{DocumentId, Revision};
use ro_shell::Action;
use ro_shell::actions::ContentAction;
use ro_view_kit::{Icon, illustrated};

use crate::inspector::heading;
use crate::request::Request;

type Key = (DocumentId, Revision, usize);

#[derive(Default)]
pub(super) struct Editor {
    draft: Option<Draft>,
    cached: Option<(Key, usize, Option<Vec<usize>>)>,
}

struct Draft {
    key: Key,
    group: Vec<usize>,
    positions: Range<usize>,
    input: Paragraph<Vec<usize>>,
    neighbor: Option<Vec<usize>>,
    paired: bool,
    original: String,
    focus: bool,
}

impl Editor {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        language: Language,
        session: &PdfSession,
        page: &Page,
        line: usize,
        output: &mut Vec<Request>,
    ) -> bool {
        let key = (session.id(), session.revision(), session.selection().page);
        if !matches!(&self.cached,Some((previous,at,_)) if *previous==key && *at==line) {
            let group = page
                .column_lines(line)
                .or_else(|| page.paragraph_lines(line).map(Iterator::collect));
            self.cached = Some((key, line, group));
        }
        let Some((_, _, Some(group))) = &self.cached else {
            return false;
        };
        let active = self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.key == key && draft.input.lines.contains(&line));
        if !active {
            let open = language.pick("Править абзац…", "Edit paragraph…");
            if !ui.add(illustrated(Icon::Rewrite, open)).clicked() {
                return false;
            }
            self.draft = Some(Draft::new(key, page, group.clone(), 0..group.len(), false));
        }
        let Some(draft) = &mut self.draft else {
            return false;
        };
        if draft.fields(ui, language, page, line, output) {
            self.draft = None;
        }
        true
    }
}

impl Draft {
    fn new(
        key: Key,
        page: &Page,
        group: Vec<usize>,
        positions: Range<usize>,
        paired: bool,
    ) -> Self {
        let lines = group[positions.clone()].to_vec();
        let neighbor = page.next_column(&lines);
        let next = if paired {
            neighbor.as_deref().unwrap_or_default()
        } else {
            &[]
        };
        let original = lines
            .iter()
            .chain(next)
            .map(|&index| page.text[index].text.trim())
            .collect::<Vec<_>>()
            .join("\n");
        let original = original.trim_matches('\n').to_owned();
        let width = if paired {
            None
        } else {
            page.paragraph_width(&lines).ok()
        };
        let bundled = lines.iter().chain(next).all(|&index| {
            page.line_edits
                .get(&index)
                .is_some_and(|edit| edit.font == ParagraphFont::UbuntuLight)
        });
        let font = if bundled {
            ParagraphFont::UbuntuLight
        } else {
            ParagraphFont::Original
        };
        Self {
            key,
            group,
            positions,
            neighbor,
            paired,
            input: Paragraph {
                lines,
                width,
                font,
                text: original.clone(),
            },
            original,
            focus: true,
        }
    }

    /// Изменение диапазона перечитывает исходные строки. Не затираем уже набранное.
    fn range(&mut self, ui: &mut Ui, l: Language, page: &Page, line: usize) {
        let Some(at) = self.group.iter().position(|&id| id == line) else {
            return;
        };
        let sequential = self.group.windows(2).all(|p| p[0] + 1 == p[1]);
        let base = if sequential { self.group[0] } else { 0 };
        let mut first = base + self.positions.start + 1;
        let mut last = base + self.positions.end;
        ui.add_enabled_ui(self.input.text == self.original, |ui| {
            ui.horizontal_wrapped(|ui| {
                let from = ui.label(if sequential {
                    l.pick("Строки с", "Lines from")
                } else {
                    l.pick("Строки колонки с", "Column lines from")
                });
                let field = DragValue::new(&mut first)
                    .range(base + 1..=(base + at + 1).min(last - 1))
                    .update_while_editing(false);
                ui.add(field).labelled_by(from.id);
                let to = ui.label(l.pick("по", "to"));
                let field = DragValue::new(&mut last)
                    .range((base + at + 1).max(first + 1)..=base + self.group.len())
                    .update_while_editing(false);
                ui.add(field).labelled_by(to.id);
            });
        });
        let lines = first - base - 1..last - base;
        if lines != self.positions {
            *self = Self::new(self.key, page, self.group.clone(), lines, false);
        }
    }

    fn columns(&mut self, ui: &mut Ui, l: Language, page: &Page) {
        if self.neighbor.is_none() {
            return;
        }
        let action = if self.paired {
            l.pick("Только левая колонка", "Left column only")
        } else {
            l.pick("Включить правую колонку", "Include right column")
        };
        if ui
            .add_enabled(self.input.text == self.original, Button::new(action))
            .clicked()
        {
            *self = Self::new(
                self.key,
                page,
                self.group.clone(),
                self.positions.clone(),
                !self.paired,
            );
        }
        if self.paired {
            ui.label(l.pick(
                "Сначала заполняется левая колонка, затем правая. Ширина каждой сохраняется.",
                "Text fills the left column first, then the right. Each keeps its width.",
            ));
        }
    }

    fn fields(
        &mut self,
        ui: &mut Ui,
        l: Language,
        page: &Page,
        line: usize,
        output: &mut Vec<Request>,
    ) -> bool {
        heading(ui, l.pick("Абзац страницы", "Page paragraph"));
        if !self.paired {
            self.range(ui, l, page, line);
        }
        self.columns(ui, l, page);
        let title = l.pick("Текст абзаца", "Paragraph text");
        let field = TextEdit::multiline(&mut self.input.text)
            .id_salt((
                "pdf paragraph",
                self.key,
                self.input.lines.clone(),
                self.paired,
            ))
            .desired_width(f32::INFINITY)
            .desired_rows(5);
        let field = ui.add(field).accessible_name(title);
        if std::mem::take(&mut self.focus) {
            field.request_focus();
        }
        let join = l.pick("Объединить строки", "Join lines");
        if ui
            .add_enabled(
                self.input.text.contains('\n'),
                illustrated(Icon::Merge, join),
            )
            .clicked()
        {
            self.input.text = self.input.text.lines().collect::<Vec<_>>().join(" ");
        }
        let help = l.pick("Enter задаёт перенос. Слова переносятся автоматически. Неиспользованные строки будут очищены.", "Enter starts a new line. Words wrap automatically. Unused lines will be cleared.");
        ui.add(Label::new(RichText::new(help).weak()).wrap());
        if let Some(width) = &mut self.input.width {
            ui.horizontal_wrapped(|ui| {
                let label = ui.label(l.pick("Ширина, пт", "Width, pt"));
                let field = DragValue::new(width)
                    .range(1.0..=14_400.0)
                    .speed(0.5)
                    .max_decimals(2);
                ui.add(field).labelled_by(label.id);
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(l.pick("Шрифт", "Font"));
            ui.selectable_value(
                &mut self.input.font,
                ParagraphFont::Original,
                l.pick("Исходный", "Original"),
            );
            ui.selectable_value(
                &mut self.input.font,
                ParagraphFont::UbuntuLight,
                "Ubuntu Light",
            );
        });
        let next = if self.paired {
            self.neighbor.as_deref().unwrap_or_default()
        } else {
            &[]
        };
        let preview = page.wrap_columns(&self.input, next);
        let mut changed = false;
        match preview {
            Ok(rows) => {
                let title = l.pick("Переносы на странице", "Line breaks on page");
                ui.label(RichText::new(title).strong());
                for (index, row) in self.input.lines.iter().chain(next).copied().zip(rows) {
                    if next.first() == Some(&index) {
                        ui.label(RichText::new(l.pick("Правая колонка", "Right column")).strong());
                    }
                    let before = page
                        .line_edits
                        .get(&index)
                        .map_or(ParagraphFont::Original, |edit| edit.font);
                    changed |= row.text != page.text[index].text || before != row.font;
                    let text = if row.text.is_empty() {
                        l.pick("пусто", "empty")
                    } else {
                        &row.text
                    };
                    ui.add(Label::new(format!("{} · {text}", index + 1)).wrap());
                }
            }
            Err(error) => {
                let reason = RichText::new(error.localize(l)).color(ui.visuals().error_fg_color);
                ui.add(Label::new(reason).wrap());
            }
        }
        ui.horizontal_wrapped(|ui| {
            let apply = l.pick("Применить абзац", "Apply paragraph");
            if ui.add_enabled(changed, Button::new(apply)).clicked() {
                let action =
                    ContentAction::Paragraph(self.key.2, self.input.clone(), next.to_vec());
                output.push(Request::Commit(Action::Content(action)));
            }
            ui.button(l.pick("Отмена", "Cancel")).clicked()
        })
        .inner
    }
}
