use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use ro_i18n::Phrase;

use crate::{
    Body, Bookmark, Field, ImageEdit, LineEdit, Link, PageSource, Part, Point, Rect, Widget,
};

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
pub struct AnnotationId(pub u32);

impl fmt::Display for AnnotationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "a{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum AnnotationKind {
    Highlight,
    Rectangle,
    Note,
    Underline,
    Strikeout,
    /// Надпись поверх страницы.
    TextBox,
    /// Нарисовано пером.
    Ink,
    /// Изображение или штамп поверх страницы.
    Stamp,
    /// Содержимое под отметкой удалится, когда файл запишут с применением
    /// отметок.
    Redaction,
    /// Вид, который показывается и сохраняется без изменения.
    Other,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Annotation {
    pub id: AnnotationId,
    pub kind: AnnotationKind,
    pub rect: Rect,
    pub contents: String,
    pub author: String,
    pub color: [u8; 3],
    pub body: Body,
    /// Номер объекта в исходном файле. У новых пометок его нет.
    pub origin: Option<(u32, u16)>,
}

/// Извлечённый фрагмент текстового слоя.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextFragment {
    pub text: String,
    pub rect: Rect,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OcrWord {
    pub text: String,
    pub rect: Rect,
    /// Уверенность распознавания от 0 до 100.
    pub confidence: f32,
    pub corrected: bool,
    /// Номер строки в распознанной области.
    pub line: u32,
}

impl OcrWord {
    /// Слово, которое стоит показать человеку.
    pub fn is_doubtful(&self) -> bool {
        !self.corrected && self.confidence < 75.0
    }
}

/// Результат распознавания области. Становится текстом файла после подтверждения.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OcrLayer {
    pub region: Rect,
    pub language: String,
    pub words: Vec<OcrWord>,
    /// Поворот страницы, при котором строки распознаны горизонтально.
    /// Число четвертей то же, что в `Page::turns`.
    pub turns: u8,
}

impl OcrLayer {
    pub fn text(&self) -> String {
        let mut output = String::new();
        let mut line = None;
        for word in &self.words {
            if let Some(previous) = line {
                output.push(if previous == word.line { ' ' } else { '\n' });
            }
            line = Some(word.line);
            output.push_str(&word.text);
        }
        output
    }
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Page {
    pub source: PageSource,
    /// Отношение реальной длины к длине на бумаге до проверки надписей.
    #[serde(default)]
    pub drawing_scale: DrawingScale,
    /// Четверти поворота по часовой стрелке, добавленные к исходной странице.
    pub turns: u8,
    pub width: f32,
    pub height: f32,
    /// Поворот в градусах вместе с `turns`, уже учтённый в координатах.
    pub rotation: u16,
    pub text: Vec<TextFragment>,
    /// Области растровых изображений. У удалённого стороны нулевые.
    pub images: Vec<Rect>,
    /// Номера исходных растров с наклоном, упорядочены как images.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub angled_images: Vec<usize>,
    /// Правки строк и изображений самой страницы по их номерам.
    pub line_edits: BTreeMap<usize, LineEdit>,
    pub image_edits: BTreeMap<usize, ImageEdit>,
    pub annotations: Vec<Annotation>,
    pub links: Vec<Link>,
    /// Места полей формы.
    pub widgets: Vec<Widget>,
    /// В том числе XFA и места полей, не распознанные как редактируемые.
    #[serde(default)]
    pub has_form_data: bool,
    pub ocr: Vec<OcrLayer>,
}

/// Подсказка калибровки не меняет единицы страницы или настройки линейки.
#[derive(Debug, Default, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DrawingScale {
    #[default]
    Unknown,
    Ratio(f64),
    /// Разные участки листа или ненадёжная запись масштаба.
    Manual,
    /// Надписи остались прежними, но размер рисунка на бумаге изменился.
    Resized,
}

impl Page {
    pub fn bounds(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width, self.height)
    }

    /// Встроенную прямо в страницу пометку без собственной ссылки читаем
    /// как Other. Среди таких пометок может быть и область удаления данных.
    pub fn may_hide_data(&self, area: &Rect) -> bool {
        self.annotations.iter().any(|mark| {
            (mark.kind == AnnotationKind::Redaction
                || (mark.kind == AnnotationKind::Other && mark.origin.is_none()))
                && mark.rect.intersects(area)
        })
    }

    /// Можно ли показывать ошибки этого фрагмента текста или слова OCR.
    /// Под отметкой удаления исходный текст может сохраняться вплоть до записи.
    pub fn can_check_text(&self, text: &str, rect: &Rect) -> bool {
        !text.trim().is_empty()
            && rect.is_finite()
            && rect.width > 0.0
            && rect.height > 0.0
            && self.bounds().intersects(rect)
            && !self.may_hide_data(rect)
    }

    pub fn plain_text(&self) -> String {
        let mut output = String::new();
        let mut previous: Option<&TextFragment> = None;
        for fragment in self.text.iter().filter(|fragment| !fragment.is_blank()) {
            if let Some(last) = previous {
                let same_line = (last.rect.y - fragment.rect.y).abs()
                    < last.rect.height.max(fragment.rect.height) * 0.5;
                output.push(if same_line { ' ' } else { '\n' });
            }
            output.push_str(fragment.text.trim());
            previous = Some(fragment);
        }
        for layer in &self.ocr {
            let text = layer.text();
            if !text.is_empty() {
                if !output.is_empty() {
                    output.push('\n');
                }
                output.push_str(&text);
            }
        }
        output
    }

    /// Текстовый слой или уже подтверждённое распознавание внутри области.
    pub fn has_text_in(&self, region: &Rect) -> bool {
        self.text
            .iter()
            .any(|fragment| !fragment.text.trim().is_empty() && fragment.rect.intersects(region))
            || self
                .ocr
                .iter()
                .flat_map(|layer| &layer.words)
                .any(|word| word.rect.intersects(region))
    }

    pub fn annotation_at(&self, point: Point) -> Option<&Annotation> {
        self.annotations
            .iter()
            .rev()
            .find(|annotation| annotation.rect.contains(point))
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Document {
    pub pages: Vec<Page>,
    pub bookmarks: Arc<[Bookmark]>,
    /// Закладки прочитаны не все, запись потеряла бы остальные.
    pub has_broken_bookmarks: bool,
    /// Поля формы по возрастанию номеров.
    pub fields: Vec<Field>,
    /// Сведения о файле: название, автор, даты.
    pub properties: ro_properties::Properties,
    /// При записи содержимое под отметками удаляется вместе с ними.
    pub redacts: bool,
    /// Белая заливка после удаления данных. Иначе используется цвет отметки.
    pub whiteout: bool,
    /// Подпись станет недействительной после любой записи.
    pub is_signed: bool,
    /// Причина, по которой файл доступен только для чтения.
    pub read_only: Option<Phrase>,
    /// Откуда берутся номера новых пометок и закладок.
    pub lane: ro_session::Lane,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Selection {
    pub page: usize,
    /// Сколько страниц выделено вслед за `page`.
    pub extent: usize,
    pub region: Option<Rect>,
    pub annotation: Option<AnnotationId>,
    /// Строка или изображение самой страницы.
    pub part: Option<Part>,
}
