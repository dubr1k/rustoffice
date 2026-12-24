use std::fmt;
use std::ops::Range;

use ro_equations::Equation;

use crate::{Alignment, EditError, ParagraphFormat, TextFormat};

/// Символ, который занимает в тексте место встроенного объекта.
pub const OBJECT: char = '\u{FFFC}';

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct ParagraphId(pub u32);

impl fmt::Display for ParagraphId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "p{}", u64::from(self.0) + 1)
    }
}

impl ParagraphId {
    /// Разбирает запись `p12`. Первый абзац открытого файла — `p1`.
    pub fn parse(text: &str) -> Option<Self> {
        let number: u32 = text.strip_prefix('p')?.parse().ok()?;
        number.checked_sub(1).map(Self)
    }
}

/// Где находится абзац.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Place {
    #[default]
    Body,
    Cell {
        table: u32,
        row: u32,
        column: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ListMark {
    /// Список из [`crate::Numbering`].
    pub list: String,
    pub level: u8,
    /// Готовый маркер: «•», «1.», «а)». Обновляется после каждой правки вместе
    /// с номером пункта на его уровне.
    pub label: String,
    pub number: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ObjectKind {
    Image,
    Chart,
    /// Фигура, надпись или группа фигур.
    Shape,
    Footnote,
    Endnote,
    Math,
    Field,
    PageBreak,
    /// Незнакомый элемент. Хранится и записывается без изменений.
    Opaque,
}

impl ObjectKind {
    /// Объект со своими размерами и обтеканием.
    pub fn is_framed(self) -> bool {
        matches!(self, Self::Image | Self::Chart | Self::Shape)
    }
}

/// Объект внутри строки текста.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InlineObject {
    pub kind: ObjectKind,
    /// Короткое описание для пользователя: имя рисунка, текст поля, номер
    /// сноски, запись уравнения.
    pub label: String,
    /// Размер в пунктах, если он известен.
    pub size: Option<(f32, f32)>,
    pub protected_size: bool,
    /// Поворот и обрезка рисунка. Размер задан до поворота.
    pub look: crate::PictureLook,
    /// None означает, что исходное расположение нельзя безопасно преобразовать.
    pub image_wrap: Option<crate::ImageWrap>,
    /// Новое изображение до записи пакета. История разделяет исходные байты.
    pub image_data: Option<std::sync::Arc<[u8]>>,
    /// Диаграмма и её данные.
    pub chart: Option<Box<crate::EmbeddedChart>>,
    pub shape: Option<Box<crate::EmbeddedShape>>,
    /// Ресурс внутри файла, например часть с изображением.
    pub resource: Option<String>,
    /// Номер объекта в исходном файле. По нему адаптер находит исходную запись.
    pub origin: Option<u32>,
    /// Уравнение, которое можно править. У остальных формул есть только описание.
    pub equation: Option<Equation>,
    /// Выравнивание формулы, которая стоит отдельной строкой. `None` — она
    /// внутри текста.
    pub block: Option<Alignment>,
    /// Поле с номером страницы или их числом.
    pub number: Option<crate::PageNumber>,
    /// Код остальных полей. `None` у поля, которое модель не разбирает.
    pub field: Option<crate::Field>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protected_citations: Vec<String>,
}

impl InlineObject {
    pub fn new(kind: ObjectKind, label: impl Into<String>) -> Self {
        Self {
            kind,
            label: label.into(),
            size: None,
            protected_size: false,
            look: crate::PictureLook::default(),
            image_wrap: kind.is_framed().then_some(crate::ImageWrap::Inline),
            image_data: None,
            chart: None,
            shape: None,
            resource: None,
            origin: None,
            equation: None,
            block: None,
            number: None,
            field: None,
            protected_citations: Vec::new(),
        }
    }

    pub fn math(equation: Equation) -> Self {
        Self {
            equation: Some(equation.clone()),
            ..Self::new(ObjectKind::Math, equation.to_string())
        }
    }

    /// Можно ли удалить объект обычной правкой текста без потери связей.
    pub fn is_removable(&self) -> bool {
        self.kind.is_framed()
            || self.kind == ObjectKind::PageBreak
            || self.number.is_some()
            || self.field.is_some()
            || self.equation.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Run {
    /// Длина в байтах UTF-8.
    pub len: usize,
    pub format: TextFormat,
}

/// Кусок строки с оформлением и объектами.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Fragment {
    text: String,
    runs: Vec<Run>,
    objects: Vec<InlineObject>,
}

impl Fragment {
    /// Текст от пользователя. Управляющие символы, кроме табуляции и перевода
    /// строки, отбрасываются.
    pub fn plain(text: &str, format: TextFormat) -> Self {
        let mut fragment = Self::default();
        fragment.push_text(text, format);
        fragment
    }

    pub fn push_text(&mut self, text: &str, format: TextFormat) {
        let clean: String = text
            .chars()
            .filter(|c| *c != OBJECT && (!c.is_control() || matches!(c, '\t' | '\n')))
            .collect();
        self.push_run(clean.len(), format);
        self.text.push_str(&clean);
    }

    pub fn push_object(&mut self, object: InlineObject, format: TextFormat) {
        self.push_run(OBJECT.len_utf8(), format);
        self.text.push(OBJECT);
        self.objects.push(object);
    }

    pub fn extend(&mut self, other: Fragment) {
        for run in other.runs {
            self.push_run(run.len, run.format);
        }
        self.text.push_str(&other.text);
        self.objects.extend(other.objects);
    }

    fn push_run(&mut self, len: usize, format: TextFormat) {
        if len == 0 {
            return;
        }
        match self.runs.last_mut() {
            Some(last) if last.format == format => last.len += len,
            _ => self.runs.push(Run { len, format }),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    pub fn objects(&self) -> &[InlineObject] {
        &self.objects
    }

    pub(crate) fn object_mut(&mut self, index: usize) -> Option<&mut InlineObject> {
        self.objects.get_mut(index)
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    /// Изменяет оформление каждого участка.
    pub fn restyle(mut self, change: impl Fn(&mut TextFormat)) -> Self {
        let runs = std::mem::take(&mut self.runs);
        for mut run in runs {
            change(&mut run.format);
            self.push_run(run.len, run.format);
        }
        self
    }

    /// Оставляет участки, оформление которых подходит под условие.
    pub(crate) fn only(&self, keep: impl Fn(&TextFormat) -> bool) -> Result<Fragment, EditError> {
        let mut output = Fragment::default();
        let mut offset = 0;
        for run in &self.runs {
            if keep(&run.format) {
                output.extend(self.slice(offset..offset + run.len)?);
            }
            offset += run.len;
        }
        Ok(output)
    }

    pub(crate) fn check_range(&self, range: &Range<usize>) -> Result<(), EditError> {
        if self.text.get(range.clone()).is_some() {
            Ok(())
        } else {
            Err(EditError::InvalidRange {
                start: range.start,
                end: range.end,
            })
        }
    }

    pub fn slice(&self, range: Range<usize>) -> Result<Fragment, EditError> {
        self.check_range(&range)?;
        let mut output = Fragment::default();
        let mut start = 0;
        for run in &self.runs {
            let end = start + run.len;
            let from = start.max(range.start);
            let to = end.min(range.end);
            if from < to {
                output.push_run(to - from, run.format.clone());
            }
            start = end;
        }
        let skipped = count_objects(&self.text[..range.start]);
        let taken = count_objects(&self.text[range.clone()]);
        output.text = self.text[range].to_owned();
        output.objects = self.objects[skipped..skipped + taken].to_vec();
        Ok(output)
    }

    /// Заменяет диапазон и возвращает прежнее содержимое.
    pub(crate) fn splice(
        &mut self,
        range: Range<usize>,
        with: Fragment,
    ) -> Result<Fragment, EditError> {
        let removed = self.slice(range.clone())?;
        let mut output = self.slice(0..range.start)?;
        output.extend(with);
        output.extend(self.slice(range.end..self.text.len())?);
        *self = output;
        Ok(removed)
    }

    /// Оформление символа перед позицией. Его наследует набираемый текст.
    pub fn format_before(&self, offset: usize) -> TextFormat {
        let mut start = 0;
        for run in &self.runs {
            if offset > start && offset <= start + run.len {
                return run.format.clone();
            }
            start += run.len;
        }
        self.runs
            .first()
            .map(|run| run.format.clone())
            .unwrap_or_default()
    }
}

impl Fragment {
    /// Оформление символа после позиции. В конце строки оно пустое.
    pub fn format_after(&self, offset: usize) -> TextFormat {
        let mut end = 0;
        for run in &self.runs {
            end += run.len;
            if offset < end {
                return run.format.clone();
            }
        }
        TextFormat::default()
    }
}

impl Fragment {
    /// Выравнивание формулы, которая занимает отдельную строку. Новая формула
    /// теряет её, когда рядом появляется текст, как в Word.
    pub fn own_line(&self, object: &InlineObject) -> Option<Alignment> {
        let is_alone = self.text.len() == OBJECT.len_utf8();
        object.block.filter(|_| is_alone || object.origin.is_some())
    }

    /// Объекты вместе с оформлением участка, в котором они стоят.
    pub fn styled_objects(&self) -> impl Iterator<Item = (&InlineObject, &TextFormat)> {
        let mut at = 0;
        let formats = self.runs.iter().flat_map(move |run| {
            let text = &self.text[at..at + run.len];
            at += run.len;
            std::iter::repeat_n(&run.format, count_objects(text))
        });
        self.objects.iter().zip(formats)
    }
}

fn count_objects(text: &str) -> usize {
    text.matches(OBJECT).count()
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Paragraph {
    pub id: ParagraphId,
    pub place: Place,
    pub style: Option<String>,
    pub format: ParagraphFormat,
    pub list: Option<ListMark>,
    pub content: Fragment,
    /// Номер абзаца в исходном файле. У новых абзацев его нет.
    pub origin: Option<u32>,
    /// Исходный абзац, от которого отделён новый. Запись в файл берёт у него
    /// свойства, которых модель не знает.
    pub template: Option<u32>,
    /// Раздел, который завершает абзац: бумага, колонки и колонтитулы.
    pub section: Option<Box<crate::Section>>,
    /// Исправление конца абзаца: его добавили или удалили.
    pub mark: Option<crate::RevisionMark>,
}

impl Paragraph {
    pub fn new(id: ParagraphId, text: &str) -> Self {
        Self {
            id,
            place: Place::Body,
            style: None,
            format: ParagraphFormat::default(),
            list: None,
            content: Fragment::plain(text, TextFormat::default()),
            origin: None,
            template: None,
            section: None,
            mark: None,
        }
    }

    pub fn text(&self) -> &str {
        self.content.text()
    }

    pub fn len(&self) -> usize {
        self.content.len()
    }

    pub fn is_empty(&self) -> bool {
        self.content.is_empty()
    }

    /// Текст, каким его видит читатель: без удалённого исправлениями и без
    /// знаков объектов.
    pub fn current_text(&self) -> String {
        self.current().replace(OBJECT, "")
    }

    /// Текст без удалённого исправлениями. Знаки объектов остаются.
    pub fn current(&self) -> String {
        let (mut output, mut at) = (String::new(), 0);
        for run in self.content.runs() {
            if !crate::review::is_deleted(&run.format) {
                output.push_str(&self.text()[at..at + run.len]);
            }
            at += run.len;
        }
        output
    }

    /// Место в полном тексте по месту в [`Self::current`].
    pub fn full_offset(&self, current: usize) -> usize {
        let (mut left, mut at) = (current, 0);
        for run in self.content.runs() {
            if !crate::review::is_deleted(&run.format) {
                if left <= run.len {
                    return at + left;
                }
                left -= run.len;
            }
            at += run.len;
        }
        at
    }

    /// Есть ли в отрезке текст, удалённый исправлением.
    pub fn is_struck(&self, range: &Range<usize>) -> bool {
        let mut at = 0;
        self.content.runs().iter().any(|run| {
            let start = at;
            at += run.len;
            start < range.end && range.start < at && crate::review::is_deleted(&run.format)
        })
    }

    /// Текст без служебных символов объектов, для поиска и передачи наружу.
    pub fn visible_text(&self) -> String {
        self.text().replace(OBJECT, "")
    }
}
