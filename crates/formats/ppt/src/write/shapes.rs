//! Фигуры слайда: надписи, линии, рисунки и группы.

use ro_codecs::bytes::Put;
use ro_odraw::write::{Drawn, Ink, container, figure, group, turned};
use ro_odraw::{DATA, id};
use ro_slides::figures::{Anchor as Side, Body, Figure, Flow as Turn};
use ro_slides::{Anchor, Flow, Frame, Group, LevelStyle, Shape, ShapeKind, TextParagraph};

use super::loss::Loss;
use super::page::{Extra, Page, bounds, is_sideways, place};
use super::records::atom;
use super::steps::Tongue;
use super::words::{self, Source, Words};
use crate::ids;

/// Глубже настоящие группы не вкладывают.
const MAX_DEPTH: usize = 16;
/// Прочий текст.
pub const OTHER: u16 = 4;
const HAS_PLACE: u32 = 0x200;

/// Место фигуры среди заполнителей страницы.
#[derive(Debug, Clone, Copy)]
pub struct Role {
    /// Вид заполнителя и его порядковый номер на странице.
    pub kind: u8,
    pub position: u32,
    /// Вид текста: заголовок, содержимое или прочее.
    pub text: u16,
    /// Фигура образца, свойства которой наследуются.
    pub master: Option<u32>,
    /// Запись, которой отмечено поле.
    pub field: u16,
}

/// Запись о заполнителе.
pub fn holder(kind: u8, position: u32) -> Vec<u8> {
    let mut data = Vec::new();
    data.put_u32(position);
    data.put(&[kind, 0, 0, 0]);
    atom(ids::HOLDER, 0, &data)
}

/// Поля, направление и место текста общей моделью.
pub fn body(anchor: Anchor, insets: [i64; 4], wraps: bool, flow: Flow) -> Body {
    Body {
        paragraphs: Vec::new(),
        anchor: match anchor {
            Anchor::Top => Side::Top,
            Anchor::Middle => Side::Middle,
            Anchor::Bottom => Side::Bottom,
        },
        insets,
        wraps,
        flow: match flow {
            Flow::Horizontal => Turn::Horizontal,
            Flow::Down => Turn::Down,
            Flow::Up => Turn::Up,
        },
    }
}

impl Page<'_, '_> {
    /// Записывает фигуру и возвращает её номер. `depth` — глубина в группах.
    pub fn shape(
        &mut self,
        own: &Shape,
        role: Option<Role>,
        depth: usize,
        output: &mut Vec<u8>,
    ) -> Option<u32> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.book.losses.fill(&own.look.fill);
        self.book.losses.fill(&own.look.line.fill);
        if own.track.is_some() {
            self.book.losses.add(Loss::Track);
        }
        match own.kind {
            ShapeKind::Figure | ShapeKind::Line => {
                return Some(self.figure(own, role, depth, output));
            }
            ShapeKind::Picture => self.picture(own, depth, output),
            ShapeKind::Table => {
                let cells = self.table(own, depth);
                self.group(own, &cells, depth, output);
            }
            ShapeKind::Group => self.nested(own, own.group.as_ref(), depth, output),
            ShapeKind::Chart if own.chart.is_some() => {
                self.book.losses.add(Loss::Drawn);
                let marks = self.chart(own);
                self.group(own, &marks, depth, output);
            }
            ShapeKind::Chart | ShapeKind::Diagram | ShapeKind::Unknown => {
                self.book.losses.add(Loss::Drawn);
                match &own.preview {
                    Some(preview) => self.nested(own, Some(preview), depth, output),
                    None => self.picture(own, depth, output),
                }
            }
        }
        None
    }

    fn nested(&mut self, own: &Shape, group: Option<&Group>, depth: usize, output: &mut Vec<u8>) {
        let Some(group) = group else {
            return;
        };
        let mut inner = Vec::new();
        for shape in &group.shapes {
            let shape = shape.lifted(&group.space, &own.frame);
            self.shape(&shape, None, depth + 1, &mut inner);
        }
        self.group(own, &inner, depth, output);
    }

    /// Группа из готовых фигур. Их места уже отсчитаны от угла слайда.
    fn group(&mut self, own: &Shape, inner: &[u8], depth: usize, output: &mut Vec<u8>) {
        if inner.is_empty() {
            return;
        }
        let id = self.next();
        let whole = bounds(&own.frame);
        let mut names = Drawn::default();
        names.name(&own.name, &own.description);
        names.place(own.frame.rotation, own.frame.flips);
        let mut head = Vec::new();
        if !names.table.is_empty() {
            names.table.put(&mut head);
        }
        if own.kind == ShapeKind::Table {
            match super::table::marker(own) {
                Some(marker) => head.put(&marker),
                None => self.book.losses.add(Loss::Table),
            }
        }
        let shown = turned(&whole, is_sideways(&own.frame));
        head.put(&place(&shown, depth > 0));
        let action = self.action(own);
        if !action.is_empty() {
            head.put(&container(DATA, 0, &action));
        }
        let flags = names.flags | HAS_PLACE | if depth > 0 { 2 } else { 0 };
        output.put(&group(id, flags, &whole, &head, inner));
    }

    /// Действие по щелчку. Пустое, если его нет или оно не записывается.
    fn action(&mut self, own: &Shape) -> Vec<u8> {
        let Some(link) = &own.link else {
            return Vec::new();
        };
        let action = self.book.links.action(link);
        if action.is_none() {
            self.book.losses.add(Loss::Link);
        }
        action.unwrap_or_default()
    }

    fn figure(
        &mut self,
        own: &Shape,
        role: Option<Role>,
        depth: usize,
        output: &mut Vec<u8>,
    ) -> u32 {
        let frame = &own.frame;
        let is_line = own.kind == ShapeKind::Line;
        let text = own.text.as_deref().filter(|_| !is_line);
        let source = Figure {
            geometry: own.geometry.clone(),
            look: own.look.clone(),
            rotation: frame.rotation,
            flips: frame.flips,
            is_line,
            is_text_box: own.is_text_box || own.holder.is_some(),
            body: text.map(|_| body(own.anchor, own.insets, own.wraps, own.flow)),
        };
        let size = (frame.width as f64, frame.height as f64);
        let mut drawn = self.paints(|paints| figure(&source, size, paints));
        drawn.name(&own.name, &own.description);
        if own.body.grows {
            drawn.table.flag(id::TEXT_FLAGS, 1, true);
        }
        if let Some(master) = role.and_then(|role| role.master) {
            drawn.table.set(id::MASTER, master);
            // Тень образца сама не исчезает.
            if own.look.effects.shadow.is_none() {
                drawn.table.flag(id::SHADOW_FLAGS, 1, false);
            }
        }
        let mut extra = Extra {
            data: self.action(own),
            text: Vec::new(),
        };
        if let Some(role) = role {
            extra.data.put(&holder(role.kind, role.position));
        }
        let is_empty = text.is_none_or(|text| text.iter().all(TextParagraph::is_empty));
        match text {
            Some(text) if !is_empty => {
                let (kind, field) =
                    role.map_or((OTHER, ids::NUMBER_FIELD), |own| (own.text, own.field));
                let words = self.words((kind, field), text, &own.levels, own.shrink);
                extra.text = [words.records, words.ruler].concat();
                extra.data.put(&words.numbering.unwrap_or_default());
            }
            _ => {
                if let Some(role) = role {
                    extra.text = words::head(role.text);
                }
            }
        }
        self.add(&drawn, frame, depth > 0, &extra, output)
    }

    /// Текст фигуры. Записанное запоминается для сверки.
    pub fn words(
        &mut self,
        (kind, field): (u16, u16),
        text: &[TextParagraph],
        levels: &[LevelStyle],
        shrink: (u32, u32),
    ) -> Words {
        for run in text.iter().flat_map(|line| &line.runs) {
            if let Some(index) = run.date_format {
                super::date_mark(&mut self.said, index);
                continue;
            }
            match run.is_number {
                true => self.said += &self.number.to_string(),
                false => self.said += &run.text,
            }
        }
        let source = Source {
            kind,
            text,
            levels,
            base: self.sheet.levels(kind),
            field,
        };
        let book = &mut *self.book;
        let mut tongue = Tongue {
            theme: &self.theme,
            fonts: &mut book.fonts,
            shrink,
            is_rough: false,
        };
        words::write(&source, &mut tongue, &mut book.links, &mut book.losses)
    }

    fn picture(&mut self, own: &Shape, depth: usize, output: &mut Vec<u8>) {
        let resource = own.resource.as_deref();
        let number = self.paints(|paints| resource.and_then(|name| paints.picture(name)));
        let Some(number) = number else {
            return self.book.losses.add(Loss::Picture);
        };
        let mut drawn = Drawn::picture(number, own.crop);
        drawn.place(own.frame.rotation, own.frame.flips);
        drawn.name(&own.name, &own.description);
        self.paints(|paints| drawn.line(&own.look.line, paints));
        let has_tone = own.tone != ro_slides::shapes::Tone::default();
        drawn.is_rough |= has_tone || !own.geometry.is_rectangle() || !own.look.effects.is_empty();
        let extra = Extra {
            data: self.action(own),
            text: Vec::new(),
        };
        self.add(&drawn, &own.frame, depth > 0, &extra, output);
    }

    /// Фигура без имени и действий: часть таблицы или диаграммы.
    pub fn part(
        &mut self,
        own: &Figure,
        frame: &Frame,
        words: Option<Words>,
        output: &mut Vec<u8>,
    ) {
        self.book.losses.fill(&own.look.fill);
        self.book.losses.fill(&own.look.line.fill);
        let size = (frame.width as f64, frame.height as f64);
        let drawn = self.paints(|paints| figure(own, size, paints));
        let mut extra = Extra::default();
        if let Some(words) = words {
            extra.text = [words.records, words.ruler].concat();
            extra.data = words.numbering.unwrap_or_default();
        }
        self.add(&drawn, frame, true, &extra, output);
    }
}
