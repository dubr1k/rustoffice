//! Правка строк и изображений самой страницы.
//!
//! Правка хранит исходный вид и координаты страницы без поворота,
//! добавленного в документе, поэтому поворот её не меняет.

use crate::{Page, ParagraphFont, Picture, Point, Rect, TextFragment};

/// Строка или изображение страницы по номеру.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Part {
    Line(usize),
    Image(usize),
}

pub(crate) const MAX_TEXT: usize = 2000;

/// Новый вид строки.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LineEdit {
    /// Строка в том виде, в каком она записана в файле.
    pub origin: TextFragment,
    /// Пустой текст — строка удалена.
    pub text: String,
    pub shift: Point,
    /// Во сколько раз изменился кегль.
    pub scale: f32,
    /// `None` — прежний цвет.
    pub color: Option<[u8; 3]>,
    #[serde(default)]
    pub font: ParagraphFont,
    /// Доступное место от начала этой строки до правой границы абзаца.
    #[serde(default)]
    pub paragraph_width: Option<f32>,
}

/// Новый вид изображения.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ImageEdit {
    /// Место изображения в файле.
    pub origin: Rect,
    /// `None` — изображение удалено.
    pub rect: Option<Rect>,
    /// Другое изображение на этом месте.
    pub picture: Option<Picture>,
}

impl LineEdit {
    pub fn new(origin: TextFragment) -> Self {
        Self {
            text: origin.text.clone(),
            origin,
            shift: Point::default(),
            scale: 1.0,
            color: None,
            font: ParagraphFont::Original,
            paragraph_width: None,
        }
    }

    /// Строка осталась такой, какой была.
    pub fn is_idle(&self) -> bool {
        *self == Self::new(self.origin.clone())
    }

    /// Новая строка. Точная ширина известна только после записи, здесь она
    /// оценивается по встроенному шрифту.
    pub fn fragment(&self) -> TextFragment {
        let from = self.origin.rect;
        let width = |text: &str| ro_lettering::width(text, 1.0).max(0.1);
        let stretch = match self.text == self.origin.text {
            true => 1.0,
            false => width(&self.text) / width(&self.origin.text),
        };
        // Базовая линия стоит на пятую часть кегля выше нижнего края.
        let is_upright = self.origin.is_upright();
        let (along, across) = match is_upright {
            true => (from.height, from.width),
            false => (from.width, from.height),
        };
        let along = match self.font {
            ParagraphFont::Original => along * stretch,
            ParagraphFont::UbuntuLight => width(&self.text) * across,
        };
        let (along, across) = (along * self.scale, across * self.scale);
        let rect = match is_upright {
            true => Rect::new(from.x, from.y, across, along),
            false => {
                let base = from.bottom() - from.height * 0.2;
                Rect::new(from.x, base - across * 0.8, along, across)
            }
        };
        TextFragment {
            text: self.text.clone(),
            rect: Rect {
                x: rect.x + self.shift.x,
                y: rect.y + self.shift.y,
                ..rect
            },
        }
    }
}

impl TextFragment {
    /// Строка идёт вверх или вниз по странице.
    pub fn is_upright(&self) -> bool {
        self.rect.height > self.rect.width * 1.5 && self.text.chars().count() > 2
    }

    /// Кегль: высота строки складывается из верха и низа букв.
    pub fn size(&self) -> f32 {
        match self.is_upright() {
            true => self.rect.width,
            false => self.rect.height,
        }
    }

    /// Удалённая строка остаётся в списке: номера остальных не меняются.
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }
}

impl ImageEdit {
    pub fn new(origin: Rect) -> Self {
        Self {
            origin,
            rect: Some(origin),
            picture: None,
        }
    }

    pub fn is_idle(&self) -> bool {
        self.rect == Some(self.origin) && self.picture.is_none()
    }
}

impl Page {
    /// Стороны страницы без добавленного поворота.
    pub(crate) fn straight_size(&self) -> (f32, f32) {
        match self.turns % 2 {
            0 => (self.width, self.height),
            _ => (self.height, self.width),
        }
    }

    /// Область исходной страницы на повёрнутой.
    pub(crate) fn turned(&self, rect: &Rect) -> Rect {
        rect.turned_by(self.turns, self.straight_size())
    }

    /// Область повёрнутой страницы на исходной.
    pub(crate) fn straight(&self, rect: &Rect) -> Rect {
        rect.turned_by((4 - self.turns % 4) % 4, (self.width, self.height))
    }

    /// Правит ли документ содержимое этой страницы.
    pub fn has_content_edits(&self) -> bool {
        !self.line_edits.is_empty() || !self.image_edits.is_empty()
    }

    /// Изображения, которые остались на странице, со своими номерами.
    pub fn shown_images(&self) -> impl Iterator<Item = (usize, &Rect)> {
        let all = self.images.iter().enumerate();
        all.filter(|(_, rect)| rect.width > 0.0 && rect.height > 0.0)
    }

    pub fn part_rect(&self, part: Part) -> Option<Rect> {
        match part {
            Part::Line(index) => {
                let line = self.text.get(index).filter(|line| !line.is_blank())?;
                Some(line.rect)
            }
            Part::Image(index) => {
                let mut shown = self.shown_images();
                shown.find(|(at, _)| *at == index).map(|(_, rect)| *rect)
            }
        }
    }

    /// Строка под точкой, а если её нет — верхнее изображение.
    pub fn part_at(&self, point: Point) -> Option<Part> {
        let lines = self.text.iter().enumerate().rev();
        let mut lines = lines.filter(|(_, line)| !line.is_blank());
        let line = lines.find(|(_, line)| line.rect.contains(point));
        let image = || {
            let found = self.shown_images().filter(|(_, rect)| rect.contains(point));
            found.last().map(|(index, _)| Part::Image(index))
        };
        line.map(|(index, _)| Part::Line(index)).or_else(image)
    }

    /// Нынешняя правка строки или её исходный вид.
    pub fn line_edit(&self, index: usize) -> Option<LineEdit> {
        let known = self.line_edits.get(&index).cloned();
        known.or_else(|| {
            self.text
                .get(index)
                .cloned()
                .map(|line| self.untouched(line))
        })
    }

    fn untouched(&self, line: TextFragment) -> LineEdit {
        LineEdit::new(TextFragment {
            rect: self.straight(&line.rect),
            ..line
        })
    }

    pub fn image_edit(&self, index: usize) -> Option<ImageEdit> {
        let known = self.image_edits.get(&index).cloned();
        let rect = || Some(ImageEdit::new(self.straight(self.images.get(index)?)));
        known.or_else(rect)
    }

    /// Ставит правку строки и возвращает прежнюю.
    pub(crate) fn set_line(&mut self, index: usize, edit: Option<LineEdit>) -> Option<LineEdit> {
        let before = match &edit {
            Some(edit) => self.line_edits.insert(index, edit.clone()),
            None => self.line_edits.remove(&index),
        };
        let shown = match (&edit, &before) {
            (Some(edit), _) => Some(edit.fragment()),
            (None, Some(before)) => Some(before.origin.clone()),
            (None, None) => None,
        };
        if let Some(mut shown) = shown {
            shown.rect = self.turned(&shown.rect);
            if let Some(slot) = self.text.get_mut(index) {
                *slot = shown;
            }
        }
        before
    }

    pub(crate) fn set_image(&mut self, index: usize, edit: Option<ImageEdit>) -> Option<ImageEdit> {
        let before = match &edit {
            Some(edit) => self.image_edits.insert(index, edit.clone()),
            None => self.image_edits.remove(&index),
        };
        let shown = match (&edit, &before) {
            (Some(edit), _) => Some(edit.rect),
            (None, Some(before)) => Some(Some(before.origin)),
            (None, None) => None,
        };
        if let Some(shown) = shown {
            let rect = shown.map(|rect| self.turned(&rect)).unwrap_or_default();
            if let Some(slot) = self.images.get_mut(index) {
                *slot = rect;
            }
        }
        before
    }
}
