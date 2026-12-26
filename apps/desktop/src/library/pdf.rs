//! Позиция чтения принадлежит записи в списке файлов. Не сохраняем
//! выделение, координаты фрагмента, текст и сведения о защищённых страницах.

use crate::{app::App, views::View};
use ro_documents::OpenDocument;
use ro_pdf_view::FitMode;
use ro_shell::TabId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Reading {
    /// Номер листа с единицы.
    page: usize,
    /// Ручной масштаб в сотых долях процента.
    zoom: u16,
    fit: Option<Fit>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Fit {
    Page,
    Width,
    Height,
    Content,
}

impl App {
    /// Только что открытый файл. Повторный выбор открытой вкладки
    /// не должен возвращать её к давно прочитанному месту.
    pub(crate) fn restore_pdf_view(&mut self, id: TabId) {
        let library = &self.shared.library;
        if library.is_paused {
            return;
        }
        let Some(tab) = self.window.tab_mut(id) else {
            return;
        };
        let (Some(source), OpenDocument::Pdf(opened)) = (&tab.source, &mut tab.document) else {
            return;
        };
        let known = library.files.iter().find(|f| f.path == source.path);
        let Some(reading) = known.and_then(|file| file.pdf) else {
            return;
        };
        if opened.file.is_locked() || opened.session.model().pages.is_empty() {
            return;
        }
        let last = opened.session.model().pages.len() - 1;
        let page = reading.page.saturating_sub(1).min(last);
        opened.session.select(ro_pdf::Selection {
            page,
            ..Default::default()
        });
        tab.set_zoom(f32::from(reading.zoom) / 10_000.);
        if let Some(view) = self.view(id).and_then(View::pdf_mut) {
            match reading.fit {
                Some(fit) => view.set_fit_mode(Some(match fit {
                    Fit::Page => FitMode::Page,
                    Fit::Width => FitMode::Width,
                    Fit::Height => FitMode::Height,
                    Fit::Content => FitMode::Content,
                })),
                None => view.resume_at(page),
            }
        }
    }

    /// До обработки команд кадра, пока показанную вкладку ещё не закрыли.
    pub(crate) fn remember_pdf_view(&mut self, reader_page: Option<usize>) {
        self.pdf_views.retain(|id, _| self.views.contains_key(id));
        let library = &mut self.shared.library;
        let Some(tab) = self.window.active() else {
            return;
        };
        let (Some(source), OpenDocument::Pdf(opened)) = (&tab.source, &tab.document) else {
            return;
        };
        let Some(view) = self.views.get(&tab.id()).and_then(View::pdf) else {
            return;
        };
        let Some(file) = library.files.iter_mut().find(|f| f.path == source.path) else {
            return;
        };
        let next = (!opened.file.is_locked()).then(|| Reading {
            page: reader_page.map_or_else(|| view.current_page(), |index| index + 1),
            zoom: (tab.zoom() * 10_000.).round() as u16,
            fit: match view.fit_mode() {
                Some(FitMode::Page) => Some(Fit::Page),
                Some(FitMode::Width) => Some(Fit::Width),
                Some(FitMode::Height) => Some(Fit::Height),
                Some(FitMode::Content) => Some(Fit::Content),
                Some(FitMode::Region) | None => None,
            },
        });
        let previous = match next {
            Some(reading) => self.pdf_views.insert(tab.id(), reading),
            None => self.pdf_views.remove(&tab.id()),
        };
        if !library.is_paused && file.record_pdf(previous, next) {
            self.shared.file_writes.defer();
        }
    }
}

impl super::Known {
    fn record_pdf(&mut self, previous: Option<Reading>, next: Option<Reading>) -> bool {
        // Очистка оставляет избранные файлы в списке. Дождёмся, пока
        // пользователь изменит положение или снова откроет вкладку.
        if self.pdf == next || (self.is_favorite && self.pdf.is_none() && next == previous) {
            return false;
        }
        self.pdf = next;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Library, LibraryEdit};
    use std::path::Path;

    #[test]
    fn no_pdf_positions_in_favorites_after_pause_or_clear() {
        let path = Path::new("one.pdf");
        let old = br#"{"files":[{"path":"one.pdf","opened_at":42,"is_favorite":true}]}"#;
        let mut library: Library = serde_json::from_slice(old).unwrap();
        assert!(library.files[0].pdf.is_none());
        for edit in [LibraryEdit::Clear, LibraryEdit::Pause(true)] {
            let reading = Reading {
                page: 5,
                zoom: 12_500,
                fit: Some(Fit::Width),
            };
            library.files[0].pdf = Some(reading);
            library.change(&edit, 43);
            assert!(library.is_favorite(path));
            assert!(library.files[0].pdf.is_none());
            library.change(&LibraryEdit::Pause(false), 44);
            assert!(!library.files[0].record_pdf(Some(reading), Some(reading)));
            assert!(
                !serde_json::to_string(&library)
                    .unwrap()
                    .contains("\"zoom\"")
            );
            let moved = Reading { page: 6, ..reading };
            assert!(library.files[0].record_pdf(Some(reading), Some(moved)));
            assert_eq!(library.files[0].pdf, Some(moved));
        }
    }
}
