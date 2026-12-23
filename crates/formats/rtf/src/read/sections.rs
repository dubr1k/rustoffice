//! Страницы, разделы и завершение чтения.

use ro_i18n::Phrase;
use ro_manuscript::{Manuscript, Section, Start};

use super::state::State;
use super::{Reader, settle};

impl Reader {
    pub(super) fn section_word(&mut self, word: &str, value: Option<i32>) -> bool {
        let number = value.unwrap_or_default();
        let is_on = value != Some(0);
        match word {
            "paperw" => self.page.width = number,
            "paperh" => self.page.height = number,
            "margl" => self.page.left = number,
            "margr" => self.page.right = number,
            "margt" => self.page.top = number,
            "margb" => self.page.bottom = number,
            "gutter" => self.page.gutter = number,
            "landscape" => self.page.is_landscape = true,
            "facingp" => self.manuscript.has_even = is_on,
            "deftab" => self.manuscript.tab_step = value,
            "sectd" => {
                // Колонтитулы, прочитанные до этого слова, остаются.
                let (headers, footers) = (
                    std::mem::take(&mut self.section.headers),
                    std::mem::take(&mut self.section.footers),
                );
                self.section = Section {
                    page: self.page,
                    headers,
                    footers,
                    ..Section::default()
                };
                self.has_section = true;
            }
            "sbknone" => self.section.start = Start::Continuous,
            "sbkpage" | "sbkcol" => self.section.start = Start::NextPage,
            "sbkeven" => self.section.start = Start::EvenPage,
            "sbkodd" => self.section.start = Start::OddPage,
            "cols" => self.section.columns = number.clamp(1, 45) as u32,
            "colsx" => self.section.gap = number,
            "pgwsxn" => self.section.page.width = number,
            "pghsxn" => self.section.page.height = number,
            "marglsxn" => self.section.page.left = number,
            "margrsxn" => self.section.page.right = number,
            "margtsxn" => self.section.page.top = number,
            "margbsxn" => self.section.page.bottom = number,
            "guttersxn" => self.section.page.gutter = number,
            "headery" => self.section.page.header = number,
            "footery" => self.section.page.footer = number,
            "lndscpsxn" => self.section.page.is_landscape = true,
            "titlepg" => self.section.has_first = true,
            "pgnstarts" => {
                self.first_page = number.clamp(0, 32_767) as u32;
                let start = &mut self.section.number_from;
                *start = start.map(|_| self.first_page);
            }
            // Без этого слова начальный номер не действует.
            "pgnrestart" => self.section.number_from = Some(self.first_page),
            "pgncont" => self.section.number_from = None,
            _ => return false,
        }
        true
    }

    pub(super) fn end_section(&mut self, state: &State) {
        // Раздел внутри сноски или ячейки — ошибка файла.
        if self.flows.len() > 1 {
            return;
        }
        if !self.flow().line.is_empty() || self.flow().blocks.is_empty() {
            self.end_paragraph(state);
        }
        self.flow().close_tables(0);
        let mut section = std::mem::take(&mut self.section);
        section.end = self.flow().blocks.len();
        if !self.has_section {
            section.page = self.page;
        }
        self.section.page = section.page;
        self.manuscript.sections.push(section);
    }

    pub(super) fn finish(mut self) -> (Manuscript, Vec<Phrase>) {
        self.flush();
        let state = self.state.clone();
        // Последний `\par` закрывает абзац, пустой хвост текстом не считается.
        while self.flows.len() > 1 {
            let blocks = self.leave(&state);
            self.flow().aside.extend(blocks);
        }
        self.end_section(&state);
        self.manuscript.blocks = std::mem::take(&mut self.flow().blocks);
        self.manuscript.text = self.plain();
        let widow = &mut self.manuscript.paragraph.widow_control;
        *widow = Some(widow.unwrap_or_default());
        self.styles();
        settle::settle(&mut self.manuscript);
        (self.manuscript, self.notices)
    }

    /// Переносит стили и связывает их по номерам.
    fn styles(&mut self) {
        for raw in self.sheet.styles.values_mut() {
            let level = raw.style.paragraph.list.map_or(0, |(_, level)| level);
            let place = raw.list.and_then(|list| self.lists.place(list));
            raw.style.paragraph.list = place.map(|place| (place, level));
        }
        self.manuscript.lists = self.lists.finish();
        let id = |number: Option<i32>, is_character: bool| {
            let raw = self.sheet.styles.get(&(is_character, number?));
            raw.map(|raw| raw.style.id.clone())
        };
        let mut styles = Vec::new();
        for ((is_character, _), raw) in &self.sheet.styles {
            let mut style = raw.style.clone();
            style.parent = id(raw.parent, *is_character).filter(|parent| *parent != style.id);
            style.next = id(raw.next, *is_character);
            styles.push(style);
        }
        self.manuscript.styles = styles;
    }
}
