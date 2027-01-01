use std::collections::BTreeMap;

use crate::{
    EditError, Numbering, Paragraph, ParagraphFormat, ParagraphId, Place, Position, Selection,
    Style, StyleLook, TextFormat,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CellMargins(pub [i32; 4]);

impl Default for CellMargins {
    /// Поля, которые Word использует без указания в файле.
    fn default() -> Self {
        Self([108, 0, 108, 0])
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Table {
    pub borders: crate::TableBorders,
    pub border_styles: [crate::BorderStyle; 6],
    /// У строки или ячейки заданы собственные границы.
    pub border_overrides: bool,
    /// Линии из стиля таблицы, строк и ячеек. Нужны для показа.
    pub edges: crate::TableEdges,
    /// Где стоит таблица: в тексте или в ячейке другой таблицы.
    pub place: Place,
    /// Сколько таблиц стоит прямо в ячейках. С ними сетка защищена.
    pub nested: u32,
    pub rows: u32,
    pub columns: u32,
    /// Ширина столбцов в двадцатых долях пункта.
    pub widths: Vec<u32>,
    pub protected_widths: bool,
    /// Сетку нельзя менять: есть исправления структуры, неровные строки или
    /// неизвестные части.
    pub protected_structure: bool,
    /// Вместе с таблицей исчезли бы части, которых модель не показывает.
    pub protected_removal: bool,
    /// Номер таблицы в исходном файле. У новых его нет.
    pub origin: Option<u32>,
    pub row_lines: Vec<crate::TableLine>,
    pub column_lines: Vec<crate::TableLine>,
    /// Поля внутри ячеек в двадцатых долях пункта: слева, сверху, справа, снизу.
    pub margins: CellMargins,
    /// Отступ таблицы от левого поля в двадцатых долях пункта.
    pub indent: i32,
    /// Место таблицы уже колонки. Отступ действует только у левого края.
    pub align: crate::Alignment,
    /// Объединённые ячейки: сколько строк и столбцов занимает ячейка.
    pub spans: BTreeMap<(u32, u32), (u32, u32)>,
    /// Начало и конец закладок и примечаний, которые охватывают несколько
    /// ячеек. Правка сетки не должна менять их местами.
    pub ranges: Vec<(ParagraphId, ParagraphId)>,
}

/// Размер и поля страницы в двадцатых долях пункта. По умолчанию A4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PageSetup {
    pub width: u32,
    pub height: u32,
    pub margin_top: u32,
    pub margin_bottom: u32,
    pub margin_left: u32,
    pub margin_right: u32,
    /// От края листа до верхнего и нижнего колонтитула.
    pub header: u32,
    pub footer: u32,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self {
            width: 11906,
            height: 16838,
            margin_top: 1134,
            margin_bottom: 1134,
            margin_left: 1701,
            margin_right: 850,
            header: 708,
            footer: 708,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum NoteKind {
    Footnote,
    Endnote,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Note {
    pub id: String,
    pub kind: NoteKind,
    pub text: String,
    /// Код единственного поля CITATION в сноске со ссылкой.
    #[serde(default)]
    pub citation: Option<String>,
    /// Внутри есть оформление частей, поля или объекты. Текст не правится.
    pub is_protected: bool,
    /// Байты до и после результата единственной безопасной ссылки.
    #[serde(default)]
    pub citation_frame: Option<(usize, usize)>,
    /// Коды, с которыми нельзя расстаться при изменении источников.
    #[serde(default)]
    pub protected_citations: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Document {
    pub(crate) paragraphs: Vec<Paragraph>,
    pub(crate) next_id: u32,
    /// Откуда берутся номера новых абзацев, сносок, списков и примечаний.
    pub(crate) lane: ro_session::Lane,
    pub styles: Vec<Style>,
    pub default_style: Option<String>,
    /// Общие умолчания, поверх которых ложатся стили абзацев.
    pub style_base: StyleLook,
    /// Идентификаторы и имена стилей таблиц и списков, которых модель не
    /// показывает.
    pub reserved_styles: Vec<(String, String)>,
    pub tables: Vec<Table>,
    pub notes: Vec<Note>,
    /// Старший номер служебных разделителей файла.
    pub reserved_notes: u32,
    pub(crate) note_numbers: crate::note::Numbers,
    pub comments: Vec<crate::Comment>,
    pub numbering: Numbering,
    /// Последний раздел. Остальные хранят их последние абзацы.
    pub last_section: crate::Section,
    /// У чётных страниц свои колонтитулы.
    pub has_even: bool,
    /// Правки текста записываются исправлениями.
    pub tracks_changes: bool,
    /// Действующее ограничение правки.
    pub protection: Option<crate::Protection>,
    /// Кто правит документ сейчас. В файл попадает только подписью новых
    /// исправлений.
    pub reviewer: ro_comments::Signature,
    /// Имя файла, время и вёрстка для полей.
    pub surroundings: crate::Surroundings,
    /// Текст, вместо которого сейчас открыт колонтитул.
    pub(crate) aside: Option<Box<crate::band::Aside>>,
    /// Источники для ссылок и списка литературы.
    pub sources: crate::Sources,
    /// Сведения о файле: название, автор, даты.
    pub properties: ro_properties::Properties,
    /// Проект VBA. Код хранится и показывается, сам не запускается.
    pub macros: Option<std::sync::Arc<ro_macros::Project>>,
    /// Цвета и шрифты темы файла для диаграмм.
    pub theme: std::sync::Arc<ro_shapes::Theme>,
    /// Шаг табуляции после заданных позиций. `None` — полдюйма, как в Word.
    pub tab_step: Option<i32>,
    /// Таблицы стоят по правилам Word до версии 2013: левее текста на поле
    /// ячейки.
    pub has_old_tables: bool,
    /// Соседние числовые интервалы складываются, режим «авто» не действует.
    pub adds_paragraph_spacing: bool,
}

impl Document {
    /// Документ из строк со стилями по умолчанию.
    pub fn from_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> Self {
        let mut document = Self {
            styles: crate::style::default_styles(),
            default_style: Some("Normal".into()),
            ..Self::default()
        };
        for line in lines {
            let id = document.allocate_id();
            document.paragraphs.push(Paragraph::new(id, line));
        }
        document.ensure_paragraph();
        document
    }

    /// Собирает документ из готовых абзацев. Используется адаптерами форматов.
    pub fn from_paragraphs(paragraphs: Vec<Paragraph>) -> Self {
        let mut document = Self {
            next_id: paragraphs.iter().map(|p| p.id.0 + 1).max().unwrap_or(0),
            paragraphs,
            ..Self::default()
        };
        document.ensure_paragraph();
        document
    }

    /// Обновляет номера списков и сносок.
    pub fn renumber(&mut self) {
        self.number_notes();
        self.numbering.label(&mut self.paragraphs);
    }

    fn ensure_paragraph(&mut self) {
        if self.paragraphs.is_empty() {
            let id = self.allocate_id();
            self.paragraphs.push(Paragraph::new(id, ""));
        }
    }

    /// Учитывает номер появившегося абзаца. Чужие номера свой счёт не сдвигают.
    pub(crate) fn meet(&mut self, id: ParagraphId) {
        if self.lane.owns(id.0) {
            self.next_id = self.next_id.max(id.0 + 1);
        }
    }

    /// Продолжает счёт номеров в своём промежутке.
    pub(crate) fn recount(&mut self) {
        let next = self.lane.next(self.paragraphs.iter().map(|own| own.id.0));
        self.next_id = match self.lane.owns(self.next_id) {
            true => self.next_id.max(next),
            false => next,
        };
    }

    pub(crate) fn allocate_id(&mut self) -> ParagraphId {
        let id = ParagraphId(self.next_id);
        self.next_id += 1;
        id
    }

    pub fn paragraphs(&self) -> &[Paragraph] {
        &self.paragraphs
    }

    pub fn index_of(&self, id: ParagraphId) -> Result<usize, EditError> {
        // Обычно номер совпадает с местом, поэтому сначала проверяем его.
        let guess = id.0 as usize;
        if self.paragraphs.get(guess).is_some_and(|p| p.id == id) {
            return Ok(guess);
        }
        self.paragraphs
            .iter()
            .position(|paragraph| paragraph.id == id)
            .ok_or(EditError::UnknownParagraph(id))
    }

    pub fn paragraph(&self, id: ParagraphId) -> Result<&Paragraph, EditError> {
        self.index_of(id).map(|index| &self.paragraphs[index])
    }

    pub fn style(&self, id: &str) -> Option<&Style> {
        self.styles.iter().find(|style| style.id == id)
    }

    pub fn style_of(&self, paragraph: &Paragraph) -> Option<&Style> {
        paragraph
            .style
            .as_deref()
            .or(self.default_style.as_deref())
            .and_then(|id| self.style(id))
    }

    /// Стиль заголовка указанного уровня.
    pub fn heading_style(&self, level: u8) -> Option<&Style> {
        self.styles
            .iter()
            .find(|style| style.heading == Some(level))
    }

    pub fn heading_level(&self, paragraph: &Paragraph) -> Option<u8> {
        self.style_of(paragraph).and_then(|style| style.heading)
    }

    pub fn paragraph_format(&self, paragraph: &Paragraph) -> ParagraphFormat {
        self.resolve_paragraph_format(paragraph, paragraph.format.clone())
    }

    pub(crate) fn resolve_paragraph_format(
        &self,
        paragraph: &Paragraph,
        mut format: ParagraphFormat,
    ) -> ParagraphFormat {
        // Отступы пункта важнее стиля, но уступают прямому оформлению.
        let level = paragraph
            .list
            .as_ref()
            .and_then(|mark| self.numbering.level(&mark.list, mark.level));
        if let Some(level) = level {
            format.indent_start = format.indent_start.or(level.indent_start);
            format.indent_first = format.indent_first.or(level.indent_first);
        }
        let direct = format.clone();
        let style = self.style_of(paragraph).map(|style| &style.paragraph);
        format = format.over(style.unwrap_or(&self.style_base.paragraph));
        // Стиль таблицы слабее стиля абзаца, но сильнее умолчаний документа.
        if let Place::Cell { table, row, column } = paragraph.place
            && let Some(table) = self.tables.get(table as usize)
            && table.edges.style.is_some()
        {
            let look = table.cell_look(row, column);
            let base = &self.style_base.paragraph;
            fn pick<T: PartialEq>([direct, own, base, look]: [Option<T>; 4]) -> Option<T> {
                match direct.is_none() && (own.is_none() || own == base) {
                    true => look.or(own),
                    false => own,
                }
            }
            format.alignment = pick([
                direct.alignment,
                format.alignment,
                base.alignment,
                look.alignment,
            ]);
            // Число и режим выбираем вместе. Например, нулевой интервал
            // в ячейке перекрывает «авто» из общих умолчаний документа.
            let spacing = |direct: (Option<i32>, Option<bool>),
                           own: (Option<i32>, Option<bool>),
                           base: (Option<i32>, Option<bool>),
                           cell: (Option<i32>, Option<bool>)| {
                if direct == (None, None)
                    && (own == base || own == (None, None))
                    && cell != (None, None)
                {
                    (cell.0.or(base.0), cell.1.or(cell.0.map(|_| false)))
                } else {
                    own
                }
            };
            (format.space_before, format.auto_before) = spacing(
                (direct.space_before, direct.auto_before),
                (format.space_before, format.auto_before),
                (base.space_before, base.auto_before),
                (look.space_before, look.auto_before),
            );
            (format.space_after, format.auto_after) = spacing(
                (direct.space_after, direct.auto_after),
                (format.space_after, format.auto_after),
                (base.space_after, base.auto_after),
                (look.space_after, look.auto_after),
            );
            format.line = pick([direct.line, format.line, base.line, look.line]);
            format.contextual = pick([
                direct.contextual,
                format.contextual,
                base.contextual,
                look.contextual,
            ]);
        }
        format
    }

    /// Итоговое оформление символов с учётом стиля абзаца.
    pub fn text_format(&self, paragraph: &Paragraph, direct: &TextFormat) -> TextFormat {
        let base = self
            .style_of(paragraph)
            .map_or_else(|| self.style_base.text.clone(), |style| style.text.clone());
        let character = direct
            .style
            .as_deref()
            .and_then(|id| self.style(id))
            .map(|style| style.text.over(&base))
            .unwrap_or(base);
        let mut format = direct.over(&character);
        // Стиль таблицы слабее стилей текста.
        if let Place::Cell { table, row, column } = paragraph.place
            && let Some(table) = self.tables.get(table as usize)
            && table.edges.style.is_some()
        {
            let look = table.cell_look(row, column);
            format.bold = format.bold.or(look.bold);
            format.italic = format.italic.or(look.italic);
            format.color = format.color.or(look.color);
        }
        format
    }

    /// Возвращает ближайшее допустимое положение.
    pub fn clamp(&self, position: Position) -> Position {
        let paragraph = match self.paragraph(position.paragraph) {
            Ok(paragraph) => paragraph,
            Err(_) => &self.paragraphs[0],
        };
        let text = paragraph.text();
        let mut offset = position.offset.min(text.len());
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        Position::new(paragraph.id, offset)
    }

    /// Концы выделения в порядке документа.
    pub fn ordered(&self, selection: &Selection) -> (Position, Position) {
        let anchor = self.clamp(selection.anchor);
        let head = self.clamp(selection.head);
        let key = |position: Position| {
            (
                self.index_of(position.paragraph).unwrap_or(0),
                position.offset,
            )
        };
        if key(anchor) <= key(head) {
            (anchor, head)
        } else {
            (head, anchor)
        }
    }

    pub fn selected_text(&self, selection: &Selection) -> String {
        let (start, end) = self.ordered(selection);
        let (Ok(first), Ok(last)) = (self.index_of(start.paragraph), self.index_of(end.paragraph))
        else {
            return String::new();
        };
        let mut output = String::new();
        for (index, paragraph) in self.paragraphs[first..=last].iter().enumerate() {
            let from = if index == 0 { start.offset } else { 0 };
            let to = if first + index == last {
                end.offset
            } else {
                paragraph.len()
            };
            if index > 0 {
                output.push('\n');
            }
            // Удалённый исправлением текст читатель уже не считает своим.
            let kept = paragraph.content.slice(from..to);
            let kept = kept.and_then(|part| part.only(|format| !crate::review::is_deleted(format)));
            output.push_str(&kept.unwrap_or_default().shown());
        }
        output
    }

    /// Заголовки документа: уровень, абзац, текст.
    pub fn outline(&self) -> Vec<(u8, ParagraphId, String)> {
        self.paragraphs
            .iter()
            .filter_map(|paragraph| {
                let level = self.heading_level(paragraph)?;
                Some((level, paragraph.id, paragraph.visible_text()))
            })
            .collect()
    }

    /// Абзацы одной ячейки в порядке чтения.
    pub fn cell(&self, table: u32, row: u32, column: u32) -> impl Iterator<Item = &Paragraph> {
        let place = Place::Cell { table, row, column };
        self.paragraphs
            .iter()
            .filter(move |paragraph| paragraph.place == place)
    }
}
