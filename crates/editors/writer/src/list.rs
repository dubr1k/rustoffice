//! Списки: готовые виды, уровень пункта, начало и продолжение нумерации.

use ro_i18n::Phrase;

use crate::{
    Document, EditError, List, ListLevel, ListMark, NumberStyle, Operation, Paragraph, Selection,
    WriterTransaction,
};

const LABEL: Phrase = Phrase::new("Список", "List");
/// Уровней в определении списка Word.
const LEVELS: usize = 9;

/// Готовый вид списка со всеми уровнями.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListPreset {
    Bullets,
    Dashes,
    Checks,
    /// 1. a. i.
    Numbers,
    /// 1) a) i)
    Parentheses,
    /// а) 1) a)
    Russian,
    /// a) 1) i)
    Latin,
    /// I. A. 1.
    Roman,
    /// 1. 1.1. 1.1.1.
    Outline,
}

/// Правка списка в выделенных абзацах.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListEdit {
    Set(ListPreset),
    /// Уровнем глубже или выше.
    Shift(i8),
    /// Нумерация с этого пункта начинается с указанного числа.
    Restart(u32),
    /// Нумерация продолжает предыдущий такой же список.
    Continue,
}

impl ListPreset {
    pub const ALL: [Self; 9] = [
        Self::Bullets,
        Self::Dashes,
        Self::Checks,
        Self::Numbers,
        Self::Parentheses,
        Self::Russian,
        Self::Latin,
        Self::Roman,
        Self::Outline,
    ];

    pub fn is_bulleted(self) -> bool {
        matches!(self, Self::Bullets | Self::Dashes | Self::Checks)
    }

    /// Первые маркеры списка, чтобы узнать его в меню.
    pub fn sample(self) -> String {
        let count = if self.is_bulleted() { 1 } else { 3 };
        let list = self.list(String::new());
        let mut paragraphs: Vec<Paragraph> = (0..count)
            .map(|index| Paragraph {
                list: Some(ListMark {
                    list: String::new(),
                    level: if self == Self::Outline { index } else { 0 },
                    label: String::new(),
                    number: 0,
                }),
                ..Paragraph::new(crate::ParagraphId(u32::from(index)), "")
            })
            .collect();
        let mut numbering = crate::Numbering::default();
        numbering.lists.insert(String::new(), list);
        numbering.label(&mut paragraphs);
        let labels = paragraphs
            .into_iter()
            .filter_map(|paragraph| paragraph.list);
        let labels: Vec<String> = labels.map(|mark| mark.label).collect();
        labels.join(" ")
    }

    /// Уровни совпадают со списками нового документа, поэтому он обходится
    /// теми, что в нём уже есть.
    fn levels(self) -> Vec<ListLevel> {
        use NumberStyle::{
            Bullet, Decimal, LowerLetter, LowerRoman, RussianLower, UpperLetter, UpperRoman,
        };
        /// Отступ текста и выступ номера многоуровневого списка Word.
        const OUTLINE: [(i32, i32); LEVELS] = [
            (360, 360),
            (792, 432),
            (1224, 504),
            (1728, 648),
            (2232, 792),
            (2736, 936),
            (3240, 1080),
            (3744, 1224),
            (4320, 1440),
        ];
        let numbers = |styles: [NumberStyle; 3], end: &str, at: usize| {
            (styles[at % 3], format!("%{}{end}", at + 1))
        };
        (0..LEVELS)
            .map(|at| {
                let (style, pattern) = match self {
                    Self::Bullets => (Bullet, ["•", "◦", "▪"][at % 3].to_owned()),
                    Self::Dashes => (Bullet, "–".to_owned()),
                    Self::Checks => (Bullet, "✓".to_owned()),
                    Self::Numbers => numbers([Decimal, LowerLetter, LowerRoman], ".", at),
                    Self::Parentheses => numbers([Decimal, LowerLetter, LowerRoman], ")", at),
                    Self::Russian => numbers([RussianLower, Decimal, LowerLetter], ")", at),
                    Self::Latin => numbers([LowerLetter, Decimal, LowerRoman], ")", at),
                    Self::Roman => numbers([UpperRoman, UpperLetter, Decimal], ".", at),
                    Self::Outline => {
                        let parts = (1..=at + 1).map(|level| format!("%{level}."));
                        (Decimal, parts.collect())
                    }
                };
                let (start, hanging) = match self {
                    Self::Outline => OUTLINE[at],
                    _ => (720 * (at as i32 + 1), 360),
                };
                ListLevel {
                    start: 1,
                    style,
                    pattern,
                    indent_start: Some(start),
                    indent_first: Some(-hanging),
                }
            })
            .collect()
    }

    fn list(self, definition: String) -> List {
        List {
            definition,
            levels: self.levels(),
            ..List::default()
        }
    }

    /// Тот же ли это вид. Простые маркеры и номера узнаются и в списках Word,
    /// где отступы и знаки свои.
    fn matches(self, list: &List) -> bool {
        let Some(first) = list.levels.first() else {
            return false;
        };
        match self {
            Self::Bullets => first.style == NumberStyle::Bullet,
            Self::Numbers => first.style == NumberStyle::Decimal && first.pattern == "%1.",
            _ => list.levels == self.levels(),
        }
    }
}

impl Document {
    pub fn edit_list(
        &self,
        selection: &Selection,
        edit: &ListEdit,
    ) -> Result<WriterTransaction, EditError> {
        match edit {
            ListEdit::Set(preset) => self.make_list(selection, *preset),
            ListEdit::Shift(step) => self.shift_list(selection, *step),
            ListEdit::Restart(value) => self.restart_list(selection, *value),
            ListEdit::Continue => self.continue_list(selection),
        }
    }

    /// Вид списка, в котором стоит абзац. `None` — свой список документа или
    /// абзац вне списка.
    pub fn list_preset(&self, paragraph: &Paragraph) -> Option<ListPreset> {
        let list = self.numbering.lists.get(&paragraph.list.as_ref()?.list)?;
        let mut presets = ListPreset::ALL.into_iter();
        presets.find(|preset| list.levels == preset.levels())
    }

    /// Номер пункта на его уровне. `None` — абзац без номера.
    pub fn list_number(&self, paragraph: &Paragraph) -> Option<u32> {
        let mark = paragraph.list.as_ref()?;
        self.is_numbered(paragraph).then_some(mark.number)
    }

    /// Можно ли задать номер пункта у начала выделения.
    pub fn is_numbered(&self, paragraph: &Paragraph) -> bool {
        let level = paragraph
            .list
            .as_ref()
            .and_then(|mark| self.numbering.level(&mark.list, mark.level));
        level.is_some_and(|level| !matches!(level.style, NumberStyle::Bullet | NumberStyle::None))
    }

    /// Превращает абзацы в пункты. Рядом с таким же списком они продолжают
    /// его, иначе начинается новый.
    pub fn make_list(
        &self,
        selection: &Selection,
        preset: ListPreset,
    ) -> Result<WriterTransaction, EditError> {
        let (id, created) = match self.list_above(selection, preset)? {
            Some(id) => (id, None),
            None => self.new_list(preset),
        };
        let mut operations: Vec<Operation> = created.into_iter().collect();
        for paragraph in self.touched(selection)? {
            let level = paragraph.list.as_ref().map_or(0, |mark| mark.level);
            operations.push(put(paragraph, Some((&id, level))));
        }
        Ok(WriterTransaction::new(LABEL, operations))
    }

    /// Такой же список у абзаца прямо над выделением.
    fn list_above(
        &self,
        selection: &Selection,
        preset: ListPreset,
    ) -> Result<Option<String>, EditError> {
        let first = self.index_of(self.ordered(selection).0.paragraph)?;
        let place = self.paragraphs()[first].place;
        let above = first
            .checked_sub(1)
            .map(|at| &self.paragraphs()[at])
            .filter(|above| above.place == place)
            .and_then(|above| above.list.as_ref());
        Ok(above
            .filter(|mark| {
                let list = self.numbering.lists.get(&mark.list);
                list.is_some_and(|list| preset.matches(list))
            })
            .map(|mark| mark.list.clone()))
    }

    /// Список этого вида, который начинается с первого номера.
    fn new_list(&self, preset: ListPreset) -> (String, Option<Operation>) {
        let wanted = preset.levels();
        let known = self.numbering.lists.iter();
        let mut known = known.filter(|(_, list)| list.levels == wanted && list.linked.is_empty());
        let free = known.clone().find(|(_, list)| {
            preset.is_bulleted() || (list.restarts.is_empty() && !self.is_continued(list))
        });
        if let Some((id, _)) = free {
            return (id.clone(), None);
        }
        let list = match known.next() {
            Some((_, list)) => self.restarted(list, 0, 1),
            None => preset.list(self.numbering.free_definition(self.lane)),
        };
        let id = self.numbering.free_id(self.lane);
        let create = Operation::PutList(id.clone(), Some(Box::new(list)));
        (id, Some(create))
    }

    /// Есть ли уже пункты, чью нумерацию продолжил бы этот список.
    fn is_continued(&self, list: &List) -> bool {
        let same = |other: &str| {
            let other = self.numbering.lists.get(other);
            other.is_some_and(|other| other.definition == list.definition)
        };
        let marks = self.paragraphs().iter();
        let mut marks = marks.filter_map(|paragraph| paragraph.list.as_ref());
        let mut styles = self.styles.iter().filter_map(|style| style.list.as_ref());
        marks.any(|mark| same(&mark.list)) || styles.any(|(known, _)| same(known))
    }

    /// Список с тем же определением, где уровни начиная с `level` считаются
    /// заново.
    fn restarted(&self, list: &List, level: u8, value: u32) -> List {
        let levels = list.levels.iter().zip(0_u8..);
        let restarts = levels
            .filter(|(_, at)| *at >= level)
            .map(|(known, at)| (at, if at == level { value } else { known.start }));
        List {
            restarts: restarts.collect(),
            ..list.clone()
        }
    }

    fn shift_list(&self, selection: &Selection, step: i8) -> Result<WriterTransaction, EditError> {
        let mut operations = Vec::new();
        for paragraph in self.touched(selection)? {
            let Some(mark) = &paragraph.list else {
                continue;
            };
            let level = mark.level.saturating_add_signed(step);
            if level != mark.level && self.numbering.level(&mark.list, level).is_some() {
                operations.push(put(paragraph, Some((&mark.list, level))));
            }
        }
        Ok(WriterTransaction::new(
            Phrase::new("Уровень списка", "List level"),
            operations,
        ))
    }

    fn restart_list(
        &self,
        selection: &Selection,
        value: u32,
    ) -> Result<WriterTransaction, EditError> {
        let (first, mark) = self.numbered(selection)?;
        let list = self.numbering.lists.get(&mark.list);
        let list = self.restarted(list.ok_or(EditError::NoList)?, mark.level, value);
        let id = self.numbering.free_id(self.lane);
        let mut operations = vec![Operation::PutList(id.clone(), Some(Box::new(list)))];
        operations.extend(self.rest_of(first, &mark.list, &id));
        Ok(WriterTransaction::new(
            Phrase::new("Начало нумерации", "Start of numbering"),
            operations,
        ))
    }

    fn continue_list(&self, selection: &Selection) -> Result<WriterTransaction, EditError> {
        let (first, mark) = self.numbered(selection)?;
        let own = self.numbering.lists.get(&mark.list);
        let own = own.ok_or(EditError::NoList)?;
        let above = self.paragraphs()[..first].iter().rev();
        let above = above.filter_map(|paragraph| paragraph.list.as_ref());
        let previous = above.map(|mark| &mark.list).find(|id| {
            let list = self.numbering.lists.get(*id);
            list.is_some_and(|list| list.definition == own.definition || list.levels == own.levels)
        });
        let previous = previous.ok_or(EditError::NoPreviousList)?;
        let operations = match *previous == mark.list {
            true => Vec::new(),
            false => self.rest_of(first, &mark.list, previous).collect(),
        };
        Ok(WriterTransaction::new(
            Phrase::new("Продолжение нумерации", "Continue numbering"),
            operations,
        ))
    }

    /// Первый выделенный абзац, если у него есть номер.
    fn numbered(&self, selection: &Selection) -> Result<(usize, &ListMark), EditError> {
        let first = self.index_of(self.ordered(selection).0.paragraph)?;
        let paragraph = &self.paragraphs()[first];
        let mark = paragraph.list.as_ref();
        let mark = mark.filter(|_| self.is_numbered(paragraph));
        Ok((first, mark.ok_or(EditError::NoList)?))
    }

    /// Переводит в другой список этот пункт и все следующие.
    fn rest_of<'a>(
        &'a self,
        first: usize,
        from: &'a str,
        to: &'a str,
    ) -> impl Iterator<Item = Operation> + 'a {
        self.paragraphs()[first..]
            .iter()
            .filter_map(move |paragraph| {
                let mark = paragraph.list.as_ref().filter(|mark| mark.list == from)?;
                Some(put(paragraph, Some((to, mark.level))))
            })
    }

    /// Добавляет или убирает определение списка.
    pub(crate) fn put_list(
        &mut self,
        id: &str,
        list: Option<List>,
    ) -> Result<Operation, EditError> {
        let is_mark = |paragraph: &Paragraph| {
            let mark = paragraph.list.as_ref();
            mark.is_some_and(|mark| mark.list == id)
        };
        let is_used = self.paragraphs().iter().any(is_mark)
            || self.hidden_paragraphs().any(is_mark)
            || self.styles.iter().any(|style| {
                let own = style.own.list.as_ref();
                own.is_some_and(|(list, _)| list == id)
            });
        // Пункты без определения остались бы без номеров.
        if is_used && list.is_none() {
            return Err(EditError::InvalidFragment);
        }
        let previous = match list {
            Some(list) => self.numbering.lists.insert(id.to_owned(), list),
            None => self.numbering.lists.remove(id),
        };
        Ok(Operation::PutList(id.to_owned(), previous.map(Box::new)))
    }
}

fn put(paragraph: &Paragraph, list: Option<(&str, u8)>) -> Operation {
    Operation::SetList {
        paragraph: paragraph.id,
        list: list.map(|(list, level)| ListMark {
            list: list.to_owned(),
            level,
            label: String::new(),
            number: 0,
        }),
    }
}
