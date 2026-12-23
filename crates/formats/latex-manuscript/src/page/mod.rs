//! Страница: класс документа, поля, колонки и разрывы.

mod bands;
mod class;
mod geometry;

use ro_manuscript::{Section, Start};

pub(crate) use bands::{Bands, PageStyle};

use crate::NoticeKind;
use crate::count::Digits;
use crate::engine::Engine;
use crate::measure::{points, twips};
use crate::token::source;
use crate::words::Tongue;

/// То, что известно о странице до сборки разделов.
pub(crate) struct Page {
    pub has_chapters: bool,
    pub has_title_page: bool,
    /// Первая страница без номера.
    pub has_bare_first: bool,
    /// Главы нумеруются: не вводная и не заключительная часть книги.
    pub is_main: bool,
    pub is_appendix: bool,
    /// После заголовка тоже стоит отступ.
    pub indents_first: bool,
    /// Межстрочный множитель.
    pub stretch: f64,
    pub usual_stretch: f64,
    /// Отступ первой строки в основном стиле.
    pub usual_first: i32,
    pub is_landscape: bool,
    /// Основной язык документа.
    pub tongue: Tongue,
    columns: u32,
    pub style: PageStyle,
    pub bands: Bands,
    /// Вид номера страницы в коде поля.
    digits: &'static str,
    number_from: Option<u32>,
    start: Start,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            has_chapters: false,
            has_title_page: false,
            has_bare_first: false,
            is_main: true,
            is_appendix: false,
            indents_first: false,
            stretch: 1.0,
            usual_stretch: 1.0,
            usual_first: 0,
            is_landscape: false,
            tongue: Tongue::English,
            columns: 1,
            style: PageStyle::Plain,
            bands: Bands::default(),
            digits: "",
            number_from: None,
            start: Start::NextPage,
        }
    }
}

impl Engine<'_> {
    /// Преамбула закончилась: размеры страницы и отступы больше не меняются.
    pub(crate) fn start_document(&mut self) {
        if self.in_body {
            return;
        }
        self.in_body = true;
        self.page.tongue = self.scope.tongue;
        self.read_stretch();
        self.page.usual_stretch = self.page.stretch;
        self.page.usual_first = twips(self.length("parindent").unwrap_or(0.0));
        self.fit_column();
    }

    /// Ширина колонки по ширине текста.
    fn fit_column(&mut self) {
        let width = self.length("textwidth").unwrap_or(345.0);
        let gap = self.length("columnsep").unwrap_or(10.0);
        let columns = f64::from(self.page.columns.max(1));
        self.scope.width = twips((width - gap * (columns - 1.0)) / columns);
    }

    /// `\baselinestretch` задают и командой, и пакетом `setspace`.
    fn read_stretch(&mut self) {
        if self.macros.contains_key("baselinestretch") {
            let value = self.word("baselinestretch");
            let value = value.replace(',', ".").parse::<f64>().unwrap_or(1.0);
            self.page.stretch = value.clamp(0.5, 5.0);
        }
    }

    pub(crate) fn space_command(&mut self, name: &str) -> bool {
        match name {
            "vspace" | "vskip" | "addvspace" => {
                self.star();
                let space = match name {
                    "vskip" => self.quantity(),
                    _ => {
                        let space = self.required();
                        self.amount(&space)
                    }
                };
                self.skip(space);
            }
            "bigskip" | "medskip" | "smallskip" | "bigbreak" | "medbreak" | "smallbreak" => {
                let kind = name.trim_end_matches("skip").trim_end_matches("break");
                let space = self.length(&format!("{kind}skipamount")).unwrap_or(6.0);
                self.skip(space);
            }
            "vfill" | "vfil" => self.skip(60.0),
            "hspace" | "hskip" | "kern" => {
                self.star();
                let space = match name {
                    "hspace" => {
                        let space = self.required();
                        if source(&space).contains("\\fill") {
                            self.fill("hfill");
                            return true;
                        }
                        self.amount(&space)
                    }
                    _ => self.quantity(),
                };
                let count = (space / self.em()).round().clamp(0.0, 40.0) as usize;
                match count {
                    0 if space > 1.0 => self.write("\u{2009}"),
                    count => self.write(&"\u{2003}".repeat(count)),
                }
            }
            "hfill" | "hfil" | "hrulefill" | "dotfill" | "hss" => self.fill(name),
            "newpage" | "clearpage" | "cleardoublepage" | "pagebreak" | "eject" => {
                self.optional();
                if self.in_body && !self.flow.is_inline {
                    self.settle_item();
                    self.end_paragraph();
                    self.flow.has_page_break = !self.flow.blocks.is_empty();
                }
            }
            "linebreak" => {
                self.optional();
                self.break_line();
            }
            "noindent" => {
                if self.flow.line.is_none() {
                    self.flow.is_tight = true;
                }
            }
            "indent" => {
                if self.flow.line.is_none() {
                    self.flow.is_after_heading = false;
                }
            }
            "singlespacing" | "onehalfspacing" | "doublespacing" => {
                self.page.stretch = match name {
                    "onehalfspacing" => 1.25,
                    "doublespacing" => 1.667,
                    _ => 1.0,
                };
            }
            "setstretch" | "linespread" => {
                let value = self.required();
                self.page.stretch = self.amount(&value).clamp(0.5, 5.0);
            }
            "rule" => self.rule(),
            _ => return false,
        }
        true
    }

    fn skip(&mut self, space: f64) {
        if !self.in_body || self.flow.is_inline {
            return;
        }
        // Внутри строки промежуток относится к следующему абзацу.
        self.flow.before = (self.flow.before + twips(space)).clamp(-2000, 20_000);
    }

    /// Растяжимый пробел: табуляция до правого края строки.
    fn fill(&mut self, name: &str) {
        use ro_manuscript::{Line, Tab, TabAlign};
        if !self.in_body || !self.flow.panels.is_empty() {
            return;
        }
        self.start_line();
        let place = self.width() + self.scope.start;
        let leader = match name {
            "hrulefill" => Line::Solid,
            "dotfill" => Line::Dots,
            _ => Line::None,
        };
        if let Some(line) = &mut self.flow.line {
            let tab = Tab {
                place,
                align: TabAlign::End,
                leader,
            };
            let tabs = &mut line.paragraph.look.tabs;
            // Второй пробел делит строку пополам: средняя часть — по центру.
            if tabs.iter().any(|own| own.place == place) {
                tabs.insert(
                    0,
                    Tab {
                        place: place / 2,
                        align: TabAlign::Center,
                        leader,
                    },
                );
            } else {
                tabs.push(tab);
            }
        }
        self.write("\t");
    }

    /// Линейка: длинная становится чертой под абзацем.
    fn rule(&mut self) {
        self.optional();
        let (width, height) = (self.required(), self.required());
        let (width, height) = (self.amount(&width), self.amount(&height));
        if !self.in_body || width <= 0.5 || height <= 0.0 {
            return;
        }
        let is_long = width > points(self.width()) * 0.4;
        if !is_long || self.flow.has_text() || self.flow.is_inline {
            let count = (width / self.em() * 2.0).round().clamp(1.0, 200.0) as usize;
            return self.write(&"_".repeat(count));
        }
        self.flow.close();
        let mut paragraph = self.paragraph();
        paragraph.look.edges[2] = Some(ro_manuscript::Edge {
            width: (height * 8.0).round().clamp(2.0, 96.0) as u16,
            ..Default::default()
        });
        paragraph.look.leading = Some(ro_manuscript::Leading::Exactly(60));
        self.flow
            .blocks
            .push(ro_manuscript::Block::Paragraph(paragraph));
        self.flow.is_tight = true;
    }

    pub(crate) fn page_command(&mut self, name: &str) -> bool {
        match name {
            "documentclass" | "documentstyle" | "LoadClass" => {
                let options = self.optional().unwrap_or_default();
                let class = self.name();
                self.optional();
                let options = self.settings(&options);
                self.class(&class, &options);
            }
            "geometry" | "newgeometry" => {
                let options = self.required();
                let options = self.settings(&options);
                if name == "newgeometry" {
                    self.turn(Start::NextPage);
                }
                self.geometry(&options);
                if self.in_body {
                    self.fit_column();
                }
            }
            "restoregeometry" => {}
            "twocolumn" | "onecolumn" => {
                self.optional();
                if self.in_body {
                    self.turn(Start::NextPage);
                }
                self.page.columns = if name == "twocolumn" { 2 } else { 1 };
                self.fit_column();
            }
            "frontmatter" | "mainmatter" | "backmatter" => {
                if self.in_body {
                    self.turn(Start::NextPage);
                }
                self.page.is_main = name == "mainmatter";
                if name != "backmatter" {
                    self.page.digits = if name == "frontmatter" { "roman" } else { "" };
                    self.page.number_from = Some(1);
                }
            }
            "pagenumbering" => {
                let own = self.name();
                if self.in_body && !self.is_section_empty() {
                    self.turn(Start::NextPage);
                }
                self.page.digits = match own.as_str() {
                    "roman" => "roman",
                    "Roman" => "ROMAN",
                    "alph" => "alphabetic",
                    "Alph" => "ALPHABETIC",
                    _ => "",
                };
                self.page.number_from = Some(1);
            }
            _ => return self.band_command(name),
        }
        true
    }

    /// Поле с номером страницы. Запись цифр задаёт сама команда, а для
    /// обычных — `\pagenumbering`.
    pub(crate) fn print_page(&mut self, digits: Digits) {
        let digits = match digits {
            Digits::LowerRoman => "roman",
            Digits::UpperRoman => "ROMAN",
            Digits::LowerLetter => "alphabetic",
            Digits::UpperLetter => "ALPHABETIC",
            _ => self.page.digits,
        };
        let code = match digits {
            "" => "PAGE".to_owned(),
            digits => format!("PAGE \\* {digits}"),
        };
        let shown = ro_manuscript::Piece::Text("1".to_owned(), self.scope.look.clone());
        self.piece(ro_manuscript::Piece::Field(code, vec![shown]));
    }

    pub(crate) fn begin_page(&mut self, name: &str) -> bool {
        match name {
            "multicols" | "multicols*" => {
                let count = self.required();
                let count = self.number(&count).clamp(1, 10);
                let intro = self.optional();
                if let Some(intro) = intro {
                    let blocks = self.blocks(intro);
                    self.flow.close();
                    self.flow.blocks.extend(blocks);
                }
                self.turn(Start::Continuous);
                self.page.columns = count as u32;
                self.fit_column();
            }
            "landscape" => {
                self.turn(Start::NextPage);
                self.page.is_landscape = !self.page.is_landscape;
                self.scope.width = twips(self.length("textheight").unwrap_or(500.0));
            }
            "spacing" | "onehalfspace" | "doublespace" | "singlespace" => {
                let value = match name {
                    "spacing" => {
                        let value = self.required();
                        self.amount(&value)
                    }
                    "onehalfspace" => 1.25,
                    "doublespace" => 1.667,
                    _ => 1.0,
                };
                self.end_paragraph();
                self.page.stretch = value.clamp(0.5, 5.0);
            }
            "samepage" | "sloppypar" | "small" | "footnotesize" | "large" | "sloppy" => {
                self.face_command(name);
            }
            "otherlanguage" | "otherlanguage*" | "russian" | "english" => {
                let own = match name {
                    "russian" | "english" => name.to_owned(),
                    _ => self.name(),
                };
                self.speak(&own);
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn end_page(&mut self, name: &str) -> bool {
        match name {
            "multicols" | "multicols*" => {
                self.turn(Start::Continuous);
                self.page.columns = 1;
            }
            "landscape" => {
                self.turn(Start::NextPage);
                self.page.is_landscape = !self.page.is_landscape;
            }
            "spacing" | "onehalfspace" | "doublespace" | "singlespace" => {
                self.end_paragraph();
                self.page.stretch = self.page.usual_stretch;
            }
            _ => return false,
        }
        true
    }

    /// Язык текста отсюда и до конца группы.
    pub(crate) fn speak(&mut self, name: &str) {
        if let Some(tongue) = crate::words::Tongue::of(name) {
            self.scope.tongue = tongue;
            if self.in_body {
                self.scope.look.language = Some(tongue.tag().to_owned());
            }
        }
    }

    fn is_section_empty(&self) -> bool {
        let start = self.sections.last().map_or(0, |own| own.end);
        self.flow.blocks.len() <= start && !self.flow.has_text()
    }

    /// Заканчивает раздел. Следующий начнётся так, как сказано.
    fn turn(&mut self, start: Start) {
        // Внутри ячеек и сносок разделов нет.
        if !self.in_body || self.depth > 0 {
            return;
        }
        self.settle_item();
        self.interrupt();
        if !self.is_section_empty() {
            let mut section = self.finished_section();
            section.end = self.flow.blocks.len();
            self.sections.push(section);
            self.page.start = start;
            self.page.has_bare_first = false;
            self.page.number_from = None;
        }
        if start != Start::Continuous {
            self.flow.has_page_break = false;
        }
    }

    /// Раздел с нынешними полями и колонтитулами.
    pub(crate) fn finished_section(&mut self) -> Section {
        let page = self.setup();
        let (headers, footers) = self.band_blocks();
        Section {
            end: 0,
            start: self.page.start,
            page,
            columns: self.page.columns,
            gap: twips(self.length("columnsep").unwrap_or(10.0)),
            headers,
            footers,
            has_first: self.page.has_bare_first,
            number_from: self.page.number_from,
        }
    }

    /// Замечание о классе, которого сборщик не знает.
    fn unknown_class(&mut self, name: &str) {
        self.notice(NoticeKind::Class(name.to_owned()));
    }
}
