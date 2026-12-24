//! Создание, правка и удаление стилей, нумерация заголовков.

use ro_i18n::{Language, Phrase};

use crate::commands::is_font_name;

use super::{Style, StyleKind, StyleLook, resolve_styles};
use crate::{
    Alignment, Document, EditError, FormatChange, LayoutEdit, List, ListLevel, ListMark,
    NumberStyle, Operation, PageRule, Paragraph, ParagraphFormat, Selection, TextFormat,
    WriterTransaction,
};

/// Действие со стилями документа.
#[derive(Debug, Clone, PartialEq)]
pub enum StyleEdit {
    /// Новый стиль по образцу выделения. Выделение сразу его получает.
    Create(String, StyleKind),
    /// Прямое оформление абзаца переходит в его стиль.
    Adopt,
    Change(String, StyleChange),
    Remove(String),
    /// Включает или убирает номера 1, 1.1, 1.1.1 у стилей заголовков.
    NumberHeadings(bool),
}

/// Правка одного свойства стиля.
#[derive(Debug, Clone, PartialEq)]
pub enum StyleChange {
    Name(String),
    Parent(Option<String>),
    Next(Option<String>),
    Text(FormatChange),
    Align(Alignment),
    /// Интервалы и отступы.
    Layout(LayoutEdit),
    Rule(PageRule, bool),
}

const MAX_NAME: usize = 200;

pub(super) const IN_USE: Phrase = Phrase::new(
    "стиль ещё используется в документе",
    "the style is still used in the document",
);

fn wrong(russian: &'static str, english: &'static str) -> EditError {
    EditError::Structure(Phrase::new(russian, english))
}

impl Document {
    pub fn edit_style(
        &self,
        selection: &Selection,
        edit: &StyleEdit,
    ) -> Result<WriterTransaction, EditError> {
        match edit {
            StyleEdit::Create(name, kind) => self.capture_style(selection, name, *kind),
            StyleEdit::Adopt => self.adopt_style(selection),
            StyleEdit::Change(id, change) => self.change_style(id, std::slice::from_ref(change)),
            StyleEdit::Remove(id) => self.remove_style(id),
            StyleEdit::NumberHeadings(enabled) => self.number_headings(*enabled),
        }
    }

    /// Пустой стиль с проверенным именем. Свойства задаёт `change_style`.
    pub fn new_style(
        &self,
        name: &str,
        kind: StyleKind,
        parent: Option<&str>,
    ) -> Result<Style, EditError> {
        let name = self.free_name(name, None)?;
        let style = Style {
            id: self.free_style_id(&name),
            name,
            kind,
            is_custom: true,
            is_new: true,
            ..Style::default()
        };
        let parent = match kind {
            StyleKind::Paragraph => parent.or(self.default_style.as_deref()),
            StyleKind::Character => parent,
        };
        self.based_on(style, parent)
    }

    pub fn add_style(&self, style: Style) -> WriterTransaction {
        WriterTransaction::single(
            Phrase::new("Новый стиль", "New style"),
            self.append_style(style),
        )
    }

    fn append_style(&self, style: Style) -> Operation {
        Operation::PutStyle {
            index: self.styles.len(),
            id: style.id.clone(),
            style: Some(Box::new(style)),
        }
    }

    /// Имя без лишних пробелов, которое не занято другим стилем.
    fn free_name(&self, name: &str, own: Option<&str>) -> Result<String, EditError> {
        let name = name.trim();
        let is_bad = |symbol: char| symbol.is_control() || ",;\\{}".contains(symbol);
        if name.is_empty() || name.chars().count() > MAX_NAME || name.contains(is_bad) {
            return Err(wrong(
                "имя стиля занимает от 1 до 200 знаков и не содержит , ; \\ { }",
                "a style name has 1 to 200 characters without , ; \\ { }",
            ));
        }
        if Style::is_built_in(name) {
            return Err(wrong(
                "это имя занято встроенным стилем",
                "this name belongs to a built-in style",
            ));
        }
        let lower = name.to_lowercase();
        let mut others = self.styles.iter().filter(|style| Some(&*style.id) != own);
        let is_taken = others.any(|style| {
            style.name.to_lowercase() == lower
                || Language::ALL
                    .iter()
                    .any(|language| style.display_name(*language).to_lowercase() == lower)
        });
        let mut hidden = self.reserved_styles.iter();
        if is_taken || hidden.any(|(_, name)| name.to_lowercase() == lower) {
            return Err(wrong(
                "стиль с таким именем уже есть",
                "a style with this name already exists",
            ));
        }
        Ok(name.to_owned())
    }

    /// Word сравнивает идентификаторы без учёта регистра.
    fn free_style_id(&self, name: &str) -> String {
        let letters: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
        let stem = match letters.is_empty() {
            true => "Style".to_owned(),
            false => letters,
        };
        let is_free = |id: &str| {
            let known = self.styles.iter().map(|style| style.id.as_str());
            let mut known = known.chain(self.reserved_styles.iter().map(|(id, _)| id.as_str()));
            !known.any(|known| known.eq_ignore_ascii_case(id))
        };
        let numbered = (1_u32..).map(|number| format!("{stem}{number}"));
        std::iter::once(stem.clone())
            .chain(numbered)
            .find(|id| is_free(id))
            .unwrap_or(stem)
    }

    /// Меняет образец. Круг из стилей и образец другого вида запрещены.
    fn based_on(&self, mut style: Style, parent: Option<&str>) -> Result<Style, EditError> {
        let mut known = parent;
        for _ in 0..=self.styles.len() {
            let Some(id) = known else {
                style.parent = parent.map(str::to_owned);
                return Ok(style);
            };
            let base = self
                .style(id)
                .ok_or_else(|| EditError::UnknownStyle(id.to_owned()))?;
            if base.kind != style.kind {
                return Err(wrong(
                    "стиль абзаца и стиль символов нельзя основать друг на друге",
                    "paragraph and character styles cannot be based on each other",
                ));
            }
            if id == style.id {
                break;
            }
            // Образец образца в чужом файле может пропасть или сменить вид.
            known = base
                .parent
                .as_deref()
                .filter(|id| self.style(id).is_some_and(|other| other.kind == style.kind));
        }
        Err(wrong(
            "стиль нельзя основать на нём самом или на производном от него",
            "a style cannot be based on itself or on a style derived from it",
        ))
    }

    pub fn change_style(
        &self,
        id: &str,
        changes: &[StyleChange],
    ) -> Result<WriterTransaction, EditError> {
        let known = self
            .style(id)
            .ok_or_else(|| EditError::UnknownStyle(id.to_owned()))?;
        let mut style = known.clone();
        for change in changes {
            style = self.changed(style, change)?;
        }
        let label = Phrase::new("Правка стиля", "Edit style");
        if style == *known {
            return Ok(WriterTransaction::new(label, Vec::new()));
        }
        Ok(WriterTransaction::new(label, self.restyled(vec![style])))
    }

    fn changed(&self, mut style: Style, change: &StyleChange) -> Result<Style, EditError> {
        match change {
            StyleChange::Text(FormatChange::Style(_)) => return Err(EditError::InvalidFragment),
            StyleChange::Text(FormatChange::Font(name)) if !is_font_name(name) => {
                return Err(wrong(
                    "имя шрифта занимает от 1 до 200 знаков",
                    "a font name has 1 to 200 characters",
                ));
            }
            _ => {}
        }
        let is_paragraph = style.kind == StyleKind::Paragraph;
        if !is_paragraph && !matches!(change, StyleChange::Name(_) | StyleChange::Parent(_)) {
            let StyleChange::Text(change) = change else {
                return Err(wrong(
                    "у стиля символов нет свойств абзаца",
                    "a character style has no paragraph properties",
                ));
            };
            change.apply(&mut style.own.text);
            return Ok(style);
        }
        match change {
            StyleChange::Name(_) if !style.is_custom => {
                return Err(wrong(
                    "встроенный стиль нельзя переименовать",
                    "a built-in style cannot be renamed",
                ));
            }
            StyleChange::Name(name) => style.name = self.free_name(name, Some(&style.id))?,
            StyleChange::Parent(parent) => return self.based_on(style, parent.as_deref()),
            StyleChange::Next(next) => {
                if let Some(id) = next {
                    let known = self.style(id).filter(|next| next.kind == style.kind);
                    known.ok_or_else(|| EditError::UnknownStyle(id.clone()))?;
                }
                style.next.clone_from(next);
            }
            StyleChange::Text(change) => change.apply(&mut style.own.text),
            StyleChange::Align(alignment) => style.own.paragraph.alignment = Some(*alignment),
            StyleChange::Rule(rule, value) => *rule.slot(&mut style.own.paragraph) = Some(*value),
            StyleChange::Layout(edit) => {
                if !style.own.paragraph.space(edit)? {
                    return Err(wrong(
                        "это свойство не хранится в стиле",
                        "this property is not kept in a style",
                    ));
                }
            }
        }
        Ok(style)
    }

    /// Записывает стили и переводит их абзацы в новый список.
    fn restyled(&self, changed: Vec<Style>) -> Vec<Operation> {
        let mut styles = self.styles.clone();
        for style in &changed {
            if let Some(slot) = styles.iter_mut().find(|known| known.id == style.id) {
                *slot = style.clone();
            }
        }
        resolve_styles(&mut styles, &self.style_base);
        let mut operations: Vec<Operation> = changed
            .into_iter()
            .map(|style| Operation::PutStyle {
                index: self.styles.len(),
                id: style.id.clone(),
                style: Some(Box::new(style)),
            })
            .collect();
        let moved: Vec<(&Style, &Style)> = self
            .styles
            .iter()
            .zip(&styles)
            .filter(|(old, new)| old.list != new.list)
            .collect();
        if moved.is_empty() {
            return operations;
        }
        for paragraph in self.paragraphs() {
            let id = paragraph.style.as_deref().or(self.default_style.as_deref());
            let found = moved.iter().find(|(old, _)| Some(old.id.as_str()) == id);
            // Свой список абзаца важнее списка стиля.
            if let Some((old, new)) = found
                && list_of(paragraph) == old.list
            {
                operations.push(set_list(paragraph, new.list.clone()));
            }
        }
        operations
    }

    /// Назначает абзацу стиль. Список, который задавал прежний стиль, меняется
    /// вместе с ним.
    pub(crate) fn assign_style(
        &self,
        paragraph: &Paragraph,
        style: Option<&str>,
        list: Option<(String, u8)>,
    ) -> Vec<Operation> {
        let mut operations = vec![Operation::SetStyle {
            paragraph: paragraph.id,
            style: style.map(str::to_owned),
        }];
        let previous = self
            .style_of(paragraph)
            .and_then(|style| style.list.clone());
        let current = list_of(paragraph);
        if list != current && (list.is_some() || current == previous) {
            operations.push(set_list(paragraph, list));
        }
        operations
    }

    fn capture_style(
        &self,
        selection: &Selection,
        name: &str,
        kind: StyleKind,
    ) -> Result<WriterTransaction, EditError> {
        let (start, end) = self.ordered(selection);
        let paragraph = self.paragraph(start.paragraph)?;
        let mut operations = Vec::new();
        if kind == StyleKind::Character {
            let direct = match start == end {
                true => paragraph.content.format_before(start.offset),
                false => paragraph.content.format_after(start.offset),
            };
            let base = direct.style.as_deref();
            let base = base.filter(|id| self.style(id).is_some());
            let mut style = self.new_style(name, kind, base)?;
            style.own.text = plain(&direct);
            let (id, look) = (style.id.clone(), style.own.clone());
            operations.push(self.append_style(style));
            let select = |format: &mut TextFormat| {
                forget_text(format, &look.text);
                format.style = Some(id.clone());
            };
            operations.extend(self.restyle_text(selection, select)?);
            let label = Phrase::new("Новый стиль", "New style");
            return Ok(WriterTransaction::new(label, operations));
        }
        let mut style = self.new_style(name, kind, paragraph.style.as_deref())?;
        style.own = direct_look(paragraph);
        let (id, look) = (style.id.clone(), style.own.clone());
        let list = self
            .style_of(paragraph)
            .and_then(|style| style.list.clone());
        operations.push(self.append_style(style));
        for paragraph in self.touched(selection)? {
            operations.extend(self.assign_style(paragraph, Some(&id), list.clone()));
            operations.extend(absorbed(paragraph, &look)?);
        }
        Ok(WriterTransaction::new(
            Phrase::new("Новый стиль", "New style"),
            operations,
        ))
    }

    /// Есть ли у абзаца прямое оформление, которое может принять стиль.
    pub fn can_adopt_style(&self, selection: &Selection) -> bool {
        let start = self.ordered(selection).0.paragraph;
        self.paragraph(start).is_ok_and(|paragraph| {
            self.style_of(paragraph).is_some() && direct_look(paragraph) != StyleLook::default()
        })
    }

    fn adopt_style(&self, selection: &Selection) -> Result<WriterTransaction, EditError> {
        let paragraph = self.paragraph(self.ordered(selection).0.paragraph)?;
        let known = self
            .style_of(paragraph)
            .ok_or_else(|| EditError::UnknownStyle(String::new()))?;
        let look = direct_look(paragraph);
        let mut style = known.clone();
        style.own = look.over(&known.own);
        let mut operations = self.restyled(vec![style]);
        operations.extend(absorbed(paragraph, &look)?);
        Ok(WriterTransaction::new(
            Phrase::new("Обновление стиля", "Update style"),
            operations,
        ))
    }

    /// Почему стиль нельзя удалить. `None` — можно.
    pub fn style_lock(&self, id: &str) -> Option<Phrase> {
        let style = self.style(id)?;
        if !style.is_custom || self.default_style.as_deref() == Some(id) {
            return Some(Phrase::new(
                "встроенный стиль нельзя удалить",
                "a built-in style cannot be deleted",
            ));
        }
        if style.is_shared {
            return Some(Phrase::new(
                "стиль нужен колонтитулам, сноскам или надписям",
                "headers, notes or text boxes use this style",
            ));
        }
        let mut others = self.styles.iter();
        let has_children = others.any(|other| other.parent.as_deref() == Some(id));
        has_children.then_some(Phrase::new(
            "на этом стиле основаны другие, сначала смените им образец",
            "other styles are based on this one, change their base first",
        ))
    }

    fn remove_style(&self, id: &str) -> Result<WriterTransaction, EditError> {
        let style = self
            .style(id)
            .ok_or_else(|| EditError::UnknownStyle(id.to_owned()))?;
        if let Some(reason) = self.style_lock(id) {
            return Err(EditError::Structure(reason));
        }
        let parent = style.parent.as_deref().and_then(|id| self.style(id));
        let base = parent.map(|parent| parent.id.as_str());
        let base = base.filter(|id| Some(*id) != self.default_style.as_deref());
        let list = parent.and_then(|parent| parent.list.clone());
        let mut operations = Vec::new();
        for paragraph in self.paragraphs() {
            if paragraph.style.as_deref() == Some(id) {
                operations.extend(self.assign_style(paragraph, base, list.clone()));
            }
            let is_same = |format: &TextFormat| format.style.as_deref() == Some(id);
            if paragraph
                .content
                .runs()
                .iter()
                .any(|run| is_same(&run.format))
            {
                let content = &paragraph.content;
                operations.push(Operation::Replace {
                    paragraph: paragraph.id,
                    range: 0..content.len(),
                    with: content.slice(0..content.len())?.restyle(|format| {
                        if is_same(format) {
                            format.style = base.map(str::to_owned);
                        }
                    }),
                });
            }
        }
        for other in &self.styles {
            if other.next.as_deref() == Some(id) && other.id != id {
                let mut other = other.clone();
                other.next = None;
                operations.extend(self.restyled(vec![other]));
            }
        }
        operations.push(Operation::PutStyle {
            index: 0,
            id: id.to_owned(),
            style: None,
        });
        Ok(WriterTransaction::new(
            Phrase::new("Удаление стиля", "Delete style"),
            operations,
        ))
    }

    /// Встроенные стили заголовков по уровням.
    fn headings(&self) -> impl Iterator<Item = (u8, &Style)> {
        let paragraphs = |style: &&Style| style.kind == StyleKind::Paragraph;
        (1..=9).filter_map(move |level| {
            let mut styles = self.styles.iter().filter(paragraphs);
            let found = styles.find(|style| Style::heading_of_name(&style.name) == Some(level));
            Some((level, found?))
        })
    }

    /// Нумеруются ли заголовки. `None` — в документе нет их стилей.
    pub fn has_numbered_headings(&self) -> Option<bool> {
        let mut headings = self.headings().peekable();
        headings.peek()?;
        Some(headings.any(|(_, style)| style.list.is_some()))
    }

    fn number_headings(&self, enabled: bool) -> Result<WriterTransaction, EditError> {
        let headings: Vec<(u8, &Style)> = self.headings().collect();
        if headings.is_empty() {
            return Err(wrong(
                "в документе нет стилей заголовков",
                "the document has no heading styles",
            ));
        }
        let mut operations = Vec::new();
        let list = enabled.then(|| {
            let linked = headings.iter();
            let linked = linked.map(|(level, style)| (level - 1, style.id.clone()));
            let list = List {
                definition: self.numbering.free_definition(self.lane),
                levels: heading_levels(),
                linked: linked.collect(),
                ..List::default()
            };
            let id = self.numbering.free_id(self.lane);
            operations.push(Operation::PutList(id.clone(), Some(Box::new(list))));
            id
        });
        let changed = headings.into_iter().map(|(level, style)| {
            let mut style = style.clone();
            style.own.list = match &list {
                Some(list) => Some((list.clone(), level - 1)),
                None => {
                    let parent = style.parent.as_deref().and_then(|id| self.style(id));
                    let is_listed = parent.is_some_and(|parent| parent.list.is_some());
                    is_listed.then(|| ("0".to_owned(), 0))
                }
            };
            style
        });
        operations.extend(self.restyled(changed.collect()));
        Ok(WriterTransaction::new(
            Phrase::new("Нумерация заголовков", "Heading numbers"),
            operations,
        ))
    }
}

/// Номера `1`, `1.1`, `1.1.1` с выступом, как в многоуровневом списке Word.
fn heading_levels() -> Vec<ListLevel> {
    (0..9)
        .map(|at| {
            let parts: Vec<String> = (1..=at + 1).map(|level| format!("%{level}")).collect();
            let width = 432 + 144 * at;
            ListLevel {
                start: 1,
                style: NumberStyle::Decimal,
                pattern: parts.join("."),
                indent_start: Some(width),
                indent_first: Some(-width),
            }
        })
        .collect()
}

fn list_of(paragraph: &Paragraph) -> Option<(String, u8)> {
    let mark = paragraph.list.as_ref()?;
    Some((mark.list.clone(), mark.level))
}

fn set_list(paragraph: &Paragraph, list: Option<(String, u8)>) -> Operation {
    Operation::SetList {
        paragraph: paragraph.id,
        list: list.map(|(list, level)| ListMark {
            list,
            level,
            label: String::new(),
            number: 0,
        }),
    }
}

/// Свойства символов без ссылки, исправления, примечаний и символьного стиля.
fn plain(format: &TextFormat) -> TextFormat {
    TextFormat {
        style: None,
        revision: None,
        link: None,
        comments: Vec::new(),
        ..format.clone()
    }
}

/// Прямое оформление абзаца. Из текста берётся то, что одинаково у всех букв.
fn direct_look(paragraph: &Paragraph) -> StyleLook {
    let runs = paragraph.content.runs();
    let mut runs = runs.iter().filter(|run| run.len > 0);
    let mut text = TextFormat::default();
    if let Some(first) = runs.next() {
        text = plain(&first.format);
        for run in runs {
            let same = &run.format;
            text.bold = text.bold.filter(|value| same.bold == Some(*value));
            text.italic = text.italic.filter(|value| same.italic == Some(*value));
            text.underline = text
                .underline
                .filter(|value| same.underline == Some(*value));
            text.strike = text.strike.filter(|value| same.strike == Some(*value));
            text.fill = text.fill.filter(|value| same.fill == Some(*value));
            text.half_points = text
                .half_points
                .filter(|value| same.half_points == Some(*value));
            text.color = text.color.filter(|value| same.color == Some(*value));
            text.font = text.font.filter(|value| same.font.as_ref() == Some(value));
        }
    }
    StyleLook {
        text,
        paragraph: ParagraphFormat {
            // Табуляция сложнее позиций слева остаётся у абзаца.
            custom_tabs: false,
            ..paragraph.format.clone()
        },
        ..StyleLook::default()
    }
}

/// Убирает из прямого оформления то, что теперь задаёт стиль.
fn forget_text(format: &mut TextFormat, look: &TextFormat) {
    fn forget<T: PartialEq>(own: &mut Option<T>, known: &Option<T>) {
        if own == known {
            *own = None;
        }
    }
    forget(&mut format.bold, &look.bold);
    forget(&mut format.italic, &look.italic);
    forget(&mut format.underline, &look.underline);
    forget(&mut format.strike, &look.strike);
    forget(&mut format.half_points, &look.half_points);
    forget(&mut format.color, &look.color);
    forget(&mut format.fill, &look.fill);
    forget(&mut format.font, &look.font);
}

/// Операции, после которых абзац получает эти свойства только от стиля.
fn absorbed(paragraph: &Paragraph, look: &StyleLook) -> Result<Vec<Operation>, EditError> {
    let known = &look.paragraph;
    let own = &paragraph.format;
    fn rest<T: PartialEq + Copy>(own: Option<T>, known: Option<T>) -> Option<T> {
        own.filter(|_| own != known)
    }
    let format = ParagraphFormat {
        alignment: rest(own.alignment, known.alignment),
        space_before: rest(own.space_before, known.space_before),
        space_after: rest(own.space_after, known.space_after),
        auto_before: rest(own.auto_before, known.auto_before),
        auto_after: rest(own.auto_after, known.auto_after),
        indent_start: rest(own.indent_start, known.indent_start),
        tabs: match own.tabs == known.tabs {
            true => Vec::new(),
            false => own.tabs.clone(),
        },
        custom_tabs: own.custom_tabs,
        indent_end: rest(own.indent_end, known.indent_end),
        indent_first: rest(own.indent_first, known.indent_first),
        line: rest(own.line, known.line),
        page_break_before: rest(own.page_break_before, known.page_break_before),
        keep_with_next: rest(own.keep_with_next, known.keep_with_next),
        keep_lines: rest(own.keep_lines, known.keep_lines),
        widow_control: rest(own.widow_control, known.widow_control),
        fill: rest(own.fill, known.fill),
        edges: rest(own.edges, known.edges),
        contextual: rest(own.contextual, known.contextual),
    };
    let mut operations = Vec::new();
    if format != *own {
        operations.push(Operation::ParagraphLayout(paragraph.id, Box::new(format)));
    }
    let content = &paragraph.content;
    if !content.is_empty() && look.text != TextFormat::default() {
        operations.push(Operation::Replace {
            paragraph: paragraph.id,
            range: 0..content.len(),
            with: content
                .slice(0..content.len())?
                .restyle(|format| forget_text(format, &look.text)),
        });
    }
    Ok(operations)
}
