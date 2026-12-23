//! Презентация, слайд и выделение.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use ro_session::Lane;
use ro_shapes::{Backdrop, Theme};

use crate::{
    EditError, Effect, Layout, Master, PageKind, Shape, Start, TableStyle, TextParagraph,
    Transition,
};

pub const EMU_PER_POINT: i64 = 12_700;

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
pub struct SlideId(pub u32);

/// Номер фигуры на слайде. Совпадает с идентификатором в файле, на него
/// ссылается временная шкала анимации.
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
pub struct ShapeId(pub u32);

/// Номер макета в презентации.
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
pub struct LayoutId(pub u32);

impl fmt::Display for SlideId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind() {
            crate::PageKind::Slide => write!(f, "s{}", self.0),
            crate::PageKind::Layout(layout) => write!(f, "layout{}", layout.0 + 1),
            crate::PageKind::Master(master) => write!(f, "master{}", master + 1),
        }
    }
}

impl fmt::Display for ShapeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "o{}", self.0)
    }
}

/// Предел координат DrawingML.
const LIMIT: i64 = 27_273_042_316_900;

/// Положение и размер в EMU, поворот в шестидесятитысячных долях градуса.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Frame {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
    pub rotation: i64,
    /// Отражение слева направо и сверху вниз.
    pub flips: (bool, bool),
}

impl Frame {
    /// Прямоугольник, который занимает повёрнутая фигура.
    pub fn covered(&self) -> [i64; 4] {
        let angle = (self.rotation as f64 / 60_000.0).to_radians();
        let (sin, cos) = (angle.sin().abs(), angle.cos().abs());
        let (width, height) = (self.width as f64, self.height as f64);
        let (wide, high) = (width * cos + height * sin, width * sin + height * cos);
        let (x, y) = (self.x as f64 + width / 2.0, self.y as f64 + height / 2.0);
        [
            (x - wide / 2.0).round() as i64,
            (y - high / 2.0).round() as i64,
            (x + wide / 2.0).round() as i64,
            (y + high / 2.0).round() as i64,
        ]
    }

    pub fn new(x: i64, y: i64, width: i64, height: i64) -> Self {
        Self {
            x,
            y,
            width,
            height,
            ..Self::default()
        }
    }

    pub fn offset(self, dx: i64, dy: i64) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }

    pub fn contains(&self, x: i64, y: i64) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.width >= 0
            && self.height >= 0
            && [self.x, self.y, self.width, self.height]
                .iter()
                .all(|value| (-LIMIT..=LIMIT).contains(value))
    }

    /// Рамка в пределах формата. Запись приходит из чужого файла.
    pub fn limited(self) -> Self {
        Self {
            x: self.x.clamp(-LIMIT, LIMIT),
            y: self.y.clamp(-LIMIT, LIMIT),
            width: self.width.clamp(0, LIMIT),
            height: self.height.clamp(0, LIMIT),
            rotation: self.rotation % 21_600_000,
            ..self
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Slide {
    pub id: SlideId,
    /// Слайд файла, из которого при записи берётся всё, чего модель не знает.
    /// У нового слайда его нет, у копии он тот же, что у оригинала.
    pub source: Option<SlideId>,
    /// Фигуры в порядке слоёв, снизу вверх.
    pub shapes: Vec<Shape>,
    pub notes: String,
    pub hidden: bool,
    pub layout: LayoutId,
    /// Показывать ли фигуры образца и макета под содержимым слайда.
    pub shows_master: bool,
    /// Собственный фон. Без него виден фон макета или образца.
    pub background: Option<Backdrop>,
    /// Собственная карта цветов вместо карты макета или образца.
    pub map: Option<[u8; 12]>,
    /// Анимация в порядке воспроизведения.
    pub effects: Vec<Effect>,
    /// Переход при появлении слайда.
    pub transition: Option<Transition>,
    /// Обсуждения в порядке файла.
    pub comments: Vec<crate::Comment>,
}

impl Slide {
    pub fn shape(&self, id: ShapeId) -> Result<&Shape, EditError> {
        self.shapes
            .iter()
            .find(|shape| shape.id == id)
            .ok_or(EditError::UnknownShape(id))
    }

    /// Записан ли для слайда закадровый голос.
    pub fn has_voice(&self) -> bool {
        self.shapes.iter().any(Shape::is_narration)
    }

    /// Есть ли на слайде фигуры эффекта. Эффект удалённой фигуры остаётся в
    /// модели до отмены удаления, но не проигрывается и не записывается.
    pub fn plays(&self, effect: &Effect) -> bool {
        let is_known = |shape: ShapeId| self.shape(shape).is_ok();
        is_known(effect.shape) && effect.trigger.is_none_or(is_known)
    }

    /// Сколько частей текста эффект показывает по очереди.
    pub fn effect_parts(&self, effect: &Effect) -> usize {
        let Some(letters) = effect.letters else {
            return 1;
        };
        let text = self.shape(effect.shape).ok();
        let text = text.and_then(|shape| shape.text.as_ref());
        let lines = text.into_iter().flatten().zip(0_u32..);
        let own = lines.filter(|(_, at)| effect.covers(*at));
        let count: usize = own
            .map(|(line, _)| letters.unit.split(&line.text()).len())
            .sum();
        count.max(1)
    }

    /// Время эффекта вместе с показом по буквам. `None` — эффект идёт до смены
    /// слайда.
    pub fn effect_length(&self, effect: &Effect) -> Option<u32> {
        let own = effect.length()?;
        let Some(letters) = effect.letters else {
            return Some(own);
        };
        let waits = (self.effect_parts(effect) - 1) as f64;
        let waits = letters.wait(effect.duration()) * waits;
        let whole = (f64::from(own) + waits).round();
        Some(whole.min(f64::from(crate::FOREVER - 1)) as u32)
    }

    /// Щелчков, которых ждёт анимация слайда.
    pub fn animation_steps(&self) -> usize {
        let own = self.effects.iter().filter(|effect| {
            let waits = effect.start == Start::Click && effect.trigger.is_none();
            waits && self.plays(effect)
        });
        own.count()
    }

    pub fn title_shape(&self) -> Option<&Shape> {
        self.shapes
            .iter()
            .find(|shape| shape.placeholder() == Some(crate::Placeholder::Title))
    }

    pub fn title(&self) -> String {
        self.title_shape()
            .map(Shape::plain_text)
            .unwrap_or_default()
    }

    /// Верхняя фигура под точкой.
    pub fn shape_at(&self, x: i64, y: i64) -> Option<&Shape> {
        self.shapes
            .iter()
            .rev()
            .find(|shape| shape.frame.contains(x, y))
    }

    /// Все тексты слайда: фигуры и видимые ячейки таблиц.
    pub fn texts(&self) -> impl Iterator<Item = (TextPlace, &[TextParagraph])> {
        self.shapes.iter().flat_map(|shape| {
            let place = TextPlace::new(self.id, shape.id);
            let own = shape.text.as_deref().map(|text| (place, text));
            let rows = shape
                .table
                .iter()
                .flat_map(|table| table.rows.iter().enumerate());
            let cells = rows.flat_map(move |(row, line)| {
                let cells = line.cells.iter().enumerate();
                cells
                    .filter(|(_, cell)| !cell.is_covered)
                    .map(move |(column, cell)| {
                        let inner = TextPlace {
                            cell: Some((row, column)),
                            ..place
                        };
                        (inner, cell.text.as_slice())
                    })
            });
            own.into_iter().chain(cells)
        })
    }

    /// Свободный номер фигуры: после него свободны и следующие. Номер
    /// удалённой фигуры занят, пока на неё ссылается анимация.
    pub fn free_id(&self, lane: Lane) -> ShapeId {
        fn collect(shapes: &[Shape], output: &mut BTreeSet<u32>) {
            for shape in shapes {
                output.insert(shape.id.0);
                let inner = shape.group.as_ref();
                inner
                    .iter()
                    .for_each(|group| collect(&group.shapes, output));
            }
        }
        let mut taken = BTreeSet::new();
        collect(&self.shapes, &mut taken);
        for effect in &self.effects {
            taken.insert(effect.shape.0);
            taken.extend(effect.trigger.map(|trigger| trigger.0));
        }
        // Единица занята корнем дерева фигур.
        let range = lane.range();
        let start = range.start.max(2);
        let last = taken.range(start..range.end).next_back();
        let after = last.map_or(start, |last| last + 1);
        if after < range.end - ROOM {
            return ShapeId(after);
        }
        // Повреждённый файл занял последние номера: берётся первый промежуток.
        let mut free = start;
        for id in taken.split_off(&start) {
            if id >= free + ROOM {
                break;
            }
            free = free.max(id.saturating_add(1));
        }
        ShapeId(free)
    }
}

/// Столько номеров подряд хватит вставке вместе с вложенными фигурами.
const ROOM: u32 = 100_000;

/// Файл, добавленный в презентацию: изображение, звук или видео.
#[derive(Clone, PartialEq, Eq)]
pub struct Media {
    /// Расширение имени части, например `png`.
    pub extension: &'static str,
    pub bytes: Arc<[u8]>,
}

impl Media {
    /// Расширение из списка известных презентации.
    pub fn known_extension(name: &str) -> Option<&'static str> {
        let known = [
            "png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "emf", "wmf", "svg", "webp", "mp4",
            "m4v", "mov", "avi", "wmv", "webm", "mpg", "mpeg", "mkv", "ogv", "mp3", "m4a", "aac",
            "wav", "wma", "ogg", "oga", "flac", "aif", "aiff", "au", "mid",
        ];
        known.into_iter().find(|own| own.eq_ignore_ascii_case(name))
    }
}

impl<'de> serde::Deserialize<'de> for Media {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let (name, bytes) = <(String, Arc<[u8]>)>::deserialize(deserializer)?;
        let extension = Self::known_extension(&name);
        let extension = extension.ok_or_else(|| serde::de::Error::custom("unknown media"))?;
        Ok(Self { extension, bytes })
    }
}

impl serde::Serialize for Media {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (self.extension, &self.bytes).serialize(serializer)
    }
}

impl fmt::Debug for Media {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Media({}, {} Б)", self.extension, self.bytes.len())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Presentation {
    pub slides: Vec<Slide>,
    /// Секции по порядку. Если они есть, вместе покрывают все слайды.
    pub sections: crate::Sections,
    pub custom_shows: crate::CustomShows,
    pub show_options: crate::ShowOptions,
    pub width: i64,
    pub height: i64,
    pub masters: Vec<Arc<Master>>,
    pub layouts: Arc<Vec<Layout>>,
    pub table_styles: Arc<Vec<TableStyle>>,
    /// Стиль новой таблицы.
    pub table_style: String,
    /// Добавленные файлы. Имя начинается с `?`: у частей пакета таких не бывает.
    pub media: BTreeMap<String, Media>,
    /// Файл хранит примечания в виде до 2021 года: без отметки о решении и
    /// привязки к фигуре. Новые пишутся так же.
    pub old_comments: bool,
    /// Сведения о файле: название, автор, даты.
    pub properties: ro_properties::Properties,
    /// Проект VBA. Код хранится и показывается, сам не запускается.
    pub macros: Option<Arc<ro_macros::Project>>,
    /// Откуда берутся номера новых слайдов, фигур и примечаний.
    pub lane: Lane,
}

impl Default for Presentation {
    fn default() -> Self {
        Self {
            slides: Vec::new(),
            sections: Arc::default(),
            custom_shows: Arc::default(),
            show_options: crate::ShowOptions::default(),
            width: 12_192_000,
            height: 6_858_000,
            masters: vec![Arc::default()],
            layouts: Arc::new(vec![Layout::default()]),
            table_styles: Arc::default(),
            table_style: String::new(),
            media: BTreeMap::new(),
            old_comments: false,
            properties: ro_properties::Properties::default(),
            macros: None,
            lane: Lane::HOST,
        }
    }
}

impl Presentation {
    /// Место слайда в показе. У образцов и макетов его нет.
    pub fn index_of(&self, id: SlideId) -> Result<usize, EditError> {
        if id.is_page() {
            return Err(EditError::OnlySlides);
        }
        self.slides
            .iter()
            .position(|slide| slide.id == id)
            .ok_or(EditError::UnknownSlide(id))
    }

    /// Слайд или страница образца и макета.
    pub fn slide(&self, id: SlideId) -> Result<&Slide, EditError> {
        match id.is_page() {
            true => self.page(id),
            false => self.index_of(id).map(|index| &self.slides[index]),
        }
    }

    pub fn shape(&self, slide: SlideId, shape: ShapeId) -> Result<&Shape, EditError> {
        self.slide(slide)?.shape(shape)
    }

    /// Макет слайда. Для страницы макета это он сам, у образца макета нет.
    pub fn layout(&self, slide: &Slide) -> Option<&Layout> {
        match slide.id.kind() {
            PageKind::Master(_) => None,
            _ => self.layouts.get(slide.layout.0 as usize),
        }
    }

    pub fn master(&self, slide: &Slide) -> Option<&Arc<Master>> {
        self.masters.get(self.master_index(slide)?)
    }

    /// Номер образца, которому подчиняется слайд или страница.
    pub fn master_index(&self, slide: &Slide) -> Option<usize> {
        match slide.id.kind() {
            PageKind::Master(at) => Some(at),
            _ => self.layout(slide).map(|layout| layout.master),
        }
    }

    /// Название макета слайда.
    pub fn layout_name(&self, slide: &Slide) -> &str {
        self.layout(slide).map_or("", |layout| layout.name.as_str())
    }

    /// Тема слайда. Без образца действует тема Office.
    pub fn theme(&self, slide: &Slide) -> Cow<'_, Theme> {
        static OFFICE: std::sync::LazyLock<Theme> = std::sync::LazyLock::new(Theme::default);
        let known = self.master(slide).map_or(&*OFFICE, |master| &master.theme);
        let map = slide.map.or_else(|| self.layout(slide)?.map);
        match map.filter(|map| *map != known.map) {
            Some(map) => Cow::Owned(Theme {
                map,
                ..known.clone()
            }),
            None => Cow::Borrowed(known),
        }
    }

    /// Неизменяемые фигуры под содержимым слайда.
    pub fn backdrop<'a>(&'a self, slide: &'a Slide) -> impl Iterator<Item = &'a Shape> {
        let layout = self.layout(slide).filter(|_| slide.shows_master);
        let master = layout.filter(|layout| layout.shows_master);
        let master = master.and_then(|layout| self.masters.get(layout.master));
        let below = master.into_iter().flat_map(|master| &master.shapes);
        // Фигуры самой страницы макета рисуются как её содержимое.
        let layout = layout.filter(|_| !slide.id.is_page());
        below.chain(layout.into_iter().flat_map(|layout| &layout.shapes))
    }

    /// Фон с учётом макета и образца.
    pub fn background<'a>(&'a self, slide: &'a Slide) -> Option<&'a Backdrop> {
        let layout = self.layout(slide);
        let own = slide.background.as_ref();
        own.or_else(|| layout?.background.as_ref())
            .or_else(|| self.master(slide)?.background.as_ref())
    }

    /// Байты добавленного файла.
    pub fn resource(&self, name: &str) -> Option<&[u8]> {
        self.media.get(name).map(|media| media.bytes.as_ref())
    }

    /// Свободный номер слайда. Меньше 256 формат не допускает.
    pub(crate) fn free_slide(&self) -> SlideId {
        let known = self.slides.iter().map(|slide| slide.id.0);
        let next = self.lane.next(known.chain([255]));
        if next < SlideId::LIMIT {
            return SlideId(next);
        }
        // Файл занял последний номер: берётся первый свободный.
        let taken: BTreeSet<u32> = self.slides.iter().map(|slide| slide.id.0).collect();
        let mut free = 256..SlideId::LIMIT;
        SlideId(free.find(|id| !taken.contains(id)).unwrap_or(256))
    }
}

/// Место в тексте: абзац и смещение в байтах.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Caret {
    pub paragraph: usize,
    pub offset: usize,
}

impl Caret {
    pub fn new(paragraph: usize, offset: usize) -> Self {
        Self { paragraph, offset }
    }
}

/// Выделенный текст. `head` — подвижный край.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct TextSpan {
    pub anchor: Caret,
    pub head: Caret,
}

impl TextSpan {
    pub fn caret(at: Caret) -> Self {
        Self {
            anchor: at,
            head: at,
        }
    }

    /// Диапазон внутри одного абзаца.
    pub fn within(paragraph: usize, range: std::ops::Range<usize>) -> Self {
        Self {
            anchor: Caret::new(paragraph, range.start),
            head: Caret::new(paragraph, range.end),
        }
    }

    pub fn start(&self) -> Caret {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> Caret {
        self.anchor.max(self.head)
    }

    pub fn is_caret(&self) -> bool {
        self.anchor == self.head
    }

    /// Часть выделения в абзаце длиной `length`.
    pub fn part(&self, paragraph: usize, length: usize) -> Option<std::ops::Range<usize>> {
        let (start, end) = (self.start(), self.end());
        if !(start.paragraph..=end.paragraph).contains(&paragraph) {
            return None;
        }
        let from = match paragraph == start.paragraph {
            true => start.offset,
            false => 0,
        };
        let to = match paragraph == end.paragraph {
            true => end.offset,
            false => length,
        };
        Some(from.min(length)..to.min(length))
    }
}

/// Выделение: слайд, фигура на нём и положение в её тексте.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Selection {
    pub slide: SlideId,
    /// Главная выделенная фигура: её свойства показывает инспектор.
    pub shape: Option<ShapeId>,
    /// Другие фигуры, выделенные вместе с главной.
    pub others: Vec<ShapeId>,
    /// Ячейка таблицы: строка и столбец.
    pub cell: Option<(usize, usize)>,
    /// Диапазон, если редактируется текст.
    pub text: Option<TextSpan>,
}

impl Selection {
    pub fn slide(slide: SlideId) -> Self {
        Self {
            slide,
            ..Self::default()
        }
    }

    pub fn shape(slide: SlideId, shape: ShapeId) -> Self {
        Self {
            slide,
            shape: Some(shape),
            ..Self::default()
        }
    }

    /// Несколько фигур. Главной становится последняя.
    pub fn many(slide: SlideId, mut shapes: Vec<ShapeId>) -> Self {
        let shape = shapes.pop();
        Self {
            slide,
            shape,
            others: shapes,
            ..Self::default()
        }
    }

    /// Все выделенные фигуры, главная последней.
    pub fn all(&self) -> Vec<ShapeId> {
        self.others.iter().copied().chain(self.shape).collect()
    }

    pub fn contains(&self, shape: ShapeId) -> bool {
        self.shape == Some(shape) || self.others.contains(&shape)
    }

    /// Добавляет фигуру к выделению или убирает из него.
    pub fn toggle(&self, shape: ShapeId) -> Self {
        let mut all = self.all();
        match all.iter().position(|known| *known == shape) {
            Some(at) => drop(all.remove(at)),
            None => all.push(shape),
        }
        Self::many(self.slide, all)
    }

    /// Текст, который правят: фигура и ячейка, если это таблица.
    pub fn place(&self) -> Option<TextPlace> {
        Some(TextPlace {
            slide: self.slide,
            shape: self.shape?,
            cell: self.cell,
        })
    }
}

/// Где лежит текст: в самой фигуре или в ячейке её таблицы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct TextPlace {
    pub slide: SlideId,
    pub shape: ShapeId,
    pub cell: Option<(usize, usize)>,
}

impl TextPlace {
    pub fn new(slide: SlideId, shape: ShapeId) -> Self {
        Self {
            slide,
            shape,
            cell: None,
        }
    }

    pub fn selection(self, text: Option<TextSpan>) -> Selection {
        Selection {
            slide: self.slide,
            shape: Some(self.shape),
            cell: self.cell,
            text,
            others: Vec::new(),
        }
    }
}

impl From<(SlideId, ShapeId)> for TextPlace {
    fn from((slide, shape): (SlideId, ShapeId)) -> Self {
        Self::new(slide, shape)
    }
}
