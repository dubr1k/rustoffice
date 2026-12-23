//! Образцы и макеты: состав макетов, заполнители и оформление их текста.

use std::collections::BTreeSet;

use ro_i18n::{Language, Phrase};
use ro_session::Model;

use super::text::plain;
use crate::{
    BodyStyle, EditError, Frame, HolderKey, Layout, LayoutId, Level, Operation, Own, PageKind,
    Presentation, Selection, Shape, ShapeKind, Slide, SlideId, SlidesTransaction, TextParagraph,
    TextPlace, TextRun, TextSpan, TextStyle,
};

/// Вид нового заполнителя.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolderKind {
    Title,
    /// Текст, таблица, диаграмма или изображение — что выберет автор слайда.
    Content,
    Text,
    Picture,
    Chart,
    Table,
    Media,
    Date,
    Footer,
    SlideNumber,
}

impl HolderKind {
    pub const ALL: [Self; 10] = [
        Self::Title,
        Self::Content,
        Self::Text,
        Self::Picture,
        Self::Chart,
        Self::Table,
        Self::Media,
        Self::Date,
        Self::Footer,
        Self::SlideNumber,
    ];

    pub fn label(self) -> Phrase {
        match self {
            Self::Title => Phrase::new("Заголовок", "Title"),
            Self::Content => Phrase::new("Содержимое", "Content"),
            Self::Text => Phrase::new("Текст", "Text"),
            Self::Picture => Phrase::new("Рисунок", "Picture"),
            Self::Chart => Phrase::new("Диаграмма", "Chart"),
            Self::Table => Phrase::new("Таблица", "Table"),
            Self::Media => Phrase::new("Звук или видео", "Media"),
            Self::Date => Phrase::new("Дата", "Date"),
            Self::Footer => Phrase::new("Нижний колонтитул", "Footer"),
            Self::SlideNumber => Phrase::new("Номер слайда", "Slide number"),
        }
    }

    /// Тип из файла и привычный номер на образце и макете. `None` вместо
    /// номера — он выбирается среди свободных.
    fn key(self) -> (Option<&'static str>, [Option<u32>; 2]) {
        match self {
            Self::Title => (Some("title"), [None, None]),
            Self::Content => (None, [Some(1), None]),
            Self::Text => (Some("body"), [Some(1), None]),
            Self::Picture => (Some("pic"), [None, None]),
            Self::Chart => (Some("chart"), [None, None]),
            Self::Table => (Some("tbl"), [None, None]),
            Self::Media => (Some("media"), [None, None]),
            Self::Date => (Some("dt"), [Some(2), Some(10)]),
            Self::Footer => (Some("ftr"), [Some(3), Some(11)]),
            Self::SlideNumber => (Some("sldNum"), [Some(4), Some(12)]),
        }
    }

    /// Общий заполнитель: на странице он один.
    fn is_single(self) -> bool {
        matches!(
            self,
            Self::Title | Self::Date | Self::Footer | Self::SlideNumber
        )
    }

    /// Подсказка, которую видит автор слайда.
    fn prompt(self, language: Language) -> Vec<TextParagraph> {
        let line = |level: u8, text: Phrase| TextParagraph {
            level,
            ..TextParagraph::plain(text.get(language))
        };
        match self {
            Self::Title => vec![line(0, Phrase::new("Образец заголовка", "Master title"))],
            Self::Content | Self::Text => vec![
                line(0, Phrase::new("Образец текста", "Master text")),
                line(1, Phrase::new("Второй уровень", "Second level")),
                line(2, Phrase::new("Третий уровень", "Third level")),
                line(3, Phrase::new("Четвёртый уровень", "Fourth level")),
                line(4, Phrase::new("Пятый уровень", "Fifth level")),
            ],
            Self::SlideNumber => vec![TextParagraph {
                runs: vec![TextRun {
                    text: "‹#›".to_owned(),
                    locked: true,
                    is_number: true,
                    ..TextRun::default()
                }],
                ..TextParagraph::default()
            }],
            _ => vec![TextParagraph::plain("")],
        }
    }
}

/// Свободный номер заполнителя. До 12 стоят дата, колонтитул и номер слайда.
fn free_index<'a>(shapes: impl Iterator<Item = &'a Shape>) -> u32 {
    let known = shapes.filter_map(|shape| shape.holder.as_ref());
    let taken: BTreeSet<u32> = known.filter_map(|key| key.index).collect();
    let mut free = 13..;
    free.find(|index| !taken.contains(index)).unwrap_or(13)
}

/// Копия заполнителя, номер которого уже занят. Общие заполнители не
/// повторяются.
pub(super) fn next_key(page: &Slide, added: &[Shape], key: &HolderKey) -> Option<HolderKey> {
    let is_free = matches!(page.id.kind(), PageKind::Layout(_));
    let is_single = !matches!(key.family(), "body" | "clipArt" | "dgm");
    (is_free && !is_single).then(|| HolderKey {
        index: Some(free_index(page.shapes.iter().chain(added))),
        ..key.clone()
    })
}

impl Presentation {
    /// Новый макет с заголовком и колонтитулами образца. `after` — макет, за
    /// которым он встанет, или образец.
    pub fn add_layout(&self, after: SlideId, name: &str) -> Result<SlidesTransaction, EditError> {
        let near = self.page(after)?;
        let master = self.master_index(near);
        let master = master.ok_or(EditError::UnknownSlide(after))?;
        let at = match after.kind() {
            PageKind::Layout(layout) => layout.0 as usize + 1,
            _ => {
                let mut known = self.layouts.iter();
                let next = known.position(|layout| layout.master > master);
                next.unwrap_or(self.layouts.len())
            }
        };
        let mut page = Slide {
            shows_master: true,
            ..Slide::default()
        };
        for shape in &self.masters[master].page.shapes {
            let Some(key) = &shape.holder else {
                continue;
            };
            let single = HolderKind::ALL.into_iter().filter(|kind| kind.is_single());
            let mut single = single.map(HolderKind::key);
            let known = single.find(|(kind, _)| *kind == Some(key.family()));
            if let Some((_, [_, index])) = known {
                let id = page.free_id(self.lane);
                page.shapes.push(self.lent(master, shape, id, index));
            }
        }
        let layout = Layout {
            name: self.free_layout_name(name)?,
            kind: "cust".to_owned(),
            master,
            page,
            ..Layout::default()
        };
        let label = Phrase::new("Новый макет", "New layout");
        Ok(insertion(label, at, layout))
    }

    /// Заполнитель макета по фигуре образца: место и вид остаются за
    /// образцом.
    fn lent(&self, master: usize, shape: &Shape, id: crate::ShapeId, index: Option<u32>) -> Shape {
        let key = HolderKey {
            index,
            ..shape.holder.clone().unwrap_or_default()
        };
        let mut output = Shape {
            id,
            own: Own::default(),
            look: ro_shapes::Look::default(),
            body: BodyStyle {
                color: shape.body.color.clone(),
                ..BodyStyle::default()
            },
            ..shape.clone()
        };
        if let Some(master) = self.masters.get(master) {
            output.inherit(&crate::by_layout(master, Some(&key)));
        }
        output.holder = Some(key);
        output
    }

    pub fn duplicate_layout(&self, page: SlideId) -> Result<SlidesTransaction, EditError> {
        let (at, known) = self.layout_at(page)?;
        let mut names = (1..).map(|number| format!("{number}_{}", known.name));
        let is_free = |name: &String| self.layouts.iter().all(|known| known.name != *name);
        let layout = Layout {
            name: names.find(is_free).unwrap_or_default(),
            part: String::new(),
            ..known.clone()
        };
        let label = Phrase::new("Копия макета", "Duplicate layout");
        Ok(insertion(label, at + 1, layout))
    }

    /// Удаляет макет, на котором не стоит ни один слайд.
    pub fn remove_layout(&self, page: SlideId) -> Result<SlidesTransaction, EditError> {
        let (at, known) = self.layout_at(page)?;
        if self.is_layout_used(LayoutId(at as u32)) {
            return Err(EditError::LayoutInUse(known.name.clone()));
        }
        let is_near = |at: usize| {
            let near = self.layouts.get(at);
            near.is_some_and(|near| near.master == known.master)
        };
        let next = match (is_near(at + 1), at.checked_sub(1)) {
            // Следующий макет займёт освободившийся номер.
            (true, _) => at,
            (false, Some(previous)) if is_near(previous) => previous,
            _ => return Err(EditError::LastLayout),
        };
        let selection = Selection::slide(SlideId::of_layout(LayoutId(next as u32)));
        Ok(SlidesTransaction::single(
            Phrase::new("Удаление макета", "Delete layout"),
            Operation::RemoveLayout { at },
        )
        .select(selection))
    }

    pub fn rename_layout(&self, page: SlideId, name: &str) -> Result<SlidesTransaction, EditError> {
        let (at, known) = self.layout_at(page)?;
        let name = plain(name).trim().to_owned();
        if name.is_empty() {
            return Err(EditError::NoName);
        }
        let layout = LayoutId(at as u32);
        let operations = match name == known.name {
            true => Vec::new(),
            false => vec![Operation::RenameLayout { layout, name }],
        };
        let label = Phrase::new("Название макета", "Rename layout");
        Ok(SlidesTransaction::new(label, operations).select(Selection::slide(page)))
    }

    /// Добавляет заполнитель на макет или возвращает удалённый общий на
    /// образец. Без рамки общий заполнитель встаёт на место из образца.
    pub fn add_holder(
        &self,
        page: SlideId,
        kind: HolderKind,
        frame: Option<Frame>,
        language: Language,
    ) -> Result<SlidesTransaction, EditError> {
        let target = self.page(page)?;
        let is_master = matches!(page.kind(), PageKind::Master(_));
        let (name, [on_master, on_layout]) = kind.key();
        let index = match is_master {
            true if kind.is_single() || kind == HolderKind::Text => on_master,
            true => return Err(EditError::NoHolder),
            false => match on_layout {
                None if !kind.is_single() => Some(free_index(target.shapes.iter())),
                known => known,
            },
        };
        let mut key = HolderKey {
            kind: name.map(str::to_owned),
            index,
        };
        let known = || {
            target
                .shapes
                .iter()
                .filter_map(|shape| shape.holder.as_ref())
        };
        if (is_master || kind.is_single()) && known().any(|known| known.family() == key.family()) {
            return Err(EditError::HolderExists);
        }
        if key.index.is_some() && known().any(|known| known.index == key.index) {
            key.index = Some(free_index(target.shapes.iter()));
        }
        let id = target.free_id(self.lane);
        let master = self.master_index(target).filter(|_| !is_master);
        let base = master.and_then(|master| {
            let mut shapes = self.masters.get(master)?.page.shapes.iter();
            let is_same = |shape: &&Shape| {
                let known = shape.holder.as_ref();
                known.is_some_and(|known| kind.is_single() && known.family() == key.family())
            };
            Some((master, shapes.find(is_same)?))
        });
        let mut shape = match base {
            Some((master, shape)) => self.lent(master, shape, id, key.index),
            None => Shape {
                kind: ShapeKind::Figure,
                name: format!("{} {}", kind.label().get(language), id.0 - 1),
                holder: Some(key),
                text: Some(kind.prompt(language)),
                ..Shape::default()
            },
        };
        let is_placed = self
            .inherited_on(target, shape.holder.as_ref())
            .frame
            .is_some_and(|_| kind.is_single());
        if frame.is_some() || !is_placed {
            let usual = || self.middle(self.width / 2, self.height / 3);
            shape.frame = frame.unwrap_or_else(usual);
            shape.own.frame = true;
        }
        let mut edit = self.add_shape(page, shape)?;
        edit.label = Phrase::new("Новый заполнитель", "New placeholder");
        Ok(edit)
    }

    fn layout_at(&self, page: SlideId) -> Result<(usize, &Layout), EditError> {
        self.page(page)?;
        let PageKind::Layout(layout) = page.kind() else {
            return Err(EditError::OnlyLayouts);
        };
        let at = layout.0 as usize;
        let known = self.layouts.get(at).ok_or(EditError::UnknownPlace(at))?;
        Ok((at, known))
    }

    fn free_layout_name(&self, name: &str) -> Result<String, EditError> {
        let name = plain(name).trim().to_owned();
        if name.is_empty() {
            return Err(EditError::NoName);
        }
        let is_free = |name: &str| self.layouts.iter().all(|known| known.name != name);
        if is_free(&name) {
            return Ok(name);
        }
        let mut names = (2..).map(|number| format!("{name} {number}"));
        Ok(names.find(|name| is_free(name)).unwrap_or_default())
    }

    /// Дополняет правку страницы: фигуры, которые теряют вместе с
    /// заполнителем своё место, остаются там, где стояли.
    pub(super) fn keep_places(&self, page: SlideId, operations: Vec<Operation>) -> Vec<Operation> {
        if !page.is_page() {
            return operations;
        }
        let mut pins: Vec<Operation> = Vec::new();
        let (pages, slides) = self.followers(page);
        for targets in [pages, slides] {
            let mut after = self.clone();
            let mut steps = pins.iter().chain(&operations);
            if steps.any(|step| after.apply(step).is_err()) {
                return operations;
            }
            for id in targets {
                let Ok(target) = self.slide(id) else {
                    continue;
                };
                let held = target.shapes.iter().filter(|shape| !shape.own.frame);
                for shape in held {
                    let Some(key) = shape.holder.as_ref() else {
                        continue;
                    };
                    let place = |deck: &Self| deck.inherited_on(target, Some(key)).frame;
                    if place(self).is_some() && place(&after).is_none() {
                        pins.push(Operation::SetFrame {
                            slide: id,
                            shape: shape.id,
                            frame: shape.frame,
                            own: true,
                        });
                    }
                }
            }
        }
        pins.extend(operations);
        pins
    }

    /// Заполнитель страницы, оформление которого наследуют слайды.
    pub(super) fn is_pattern(&self, place: TextPlace) -> bool {
        let shape = self.shape(place.slide, place.shape);
        place.slide.is_page()
            && place.cell.is_none()
            && shape.is_ok_and(|shape| shape.holder.is_some())
    }

    /// Меняет уровни списка, которых касается диапазон: на слайдах текст
    /// другой, а уровни те же. Прямое оформление подсказки меняется вместе с
    /// ними, иначе оно закрыло бы новое.
    pub(super) fn restyle_levels(
        &self,
        place: TextPlace,
        span: &TextSpan,
        change: impl Fn(&mut TextStyle),
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Оформление образца", "Master formatting");
        self.change_levels(place, span, label, |level, line| {
            change(&mut level.style);
            let plain = TextStyle::default();
            let own = line.runs.iter_mut().filter(|run| run.style != plain);
            own.for_each(|run| change(&mut run.style));
        })
    }

    pub(super) fn reshape_levels(
        &self,
        place: TextPlace,
        span: &TextSpan,
        change: impl Fn(&mut TextParagraph),
    ) -> Result<SlidesTransaction, EditError> {
        let label = Phrase::new("Оформление образца", "Master formatting");
        self.change_levels(place, span, label, |level, line| {
            let own = lines_of(line);
            let mut probe = TextParagraph {
                level: line.level,
                ..paragraph_of(level)
            };
            change(&mut probe);
            if probe.level != line.level {
                // Другой уровень выбирают абзацу подсказки, а не образцу.
                line.level = probe.level;
                return;
            }
            level.align = probe.align;
            level.bullet = probe.bullet;
            level.marker = probe.marker;
            level.margin = probe.margin;
            level.indent = probe.indent;
            level.tabs = probe.tabs;
            level.line = probe.line;
            level.before = probe.before;
            level.after = probe.after;
            if own != lines_of(&TextParagraph::default()) {
                change(line);
            }
        })
    }

    fn change_levels(
        &self,
        place: TextPlace,
        span: &TextSpan,
        label: Phrase,
        change: impl Fn(&mut Level, &mut TextParagraph),
    ) -> Result<SlidesTransaction, EditError> {
        let (first, last) = (span.start().paragraph, span.end().paragraph);
        let text = self.paragraphs(place)?;
        if text.get(first..=last).is_none() {
            return Err(EditError::UnknownParagraph(last));
        }
        let edit = self.change_shape(place.slide, place.shape, label, |shape| {
            let lines = shape.text.iter_mut().flatten();
            let mut levels = shape.body.levels.clone();
            for line in lines.skip(first).take(last - first + 1) {
                let at = usize::from(line.level.min(8));
                if levels.len() <= at {
                    levels.resize(at + 1, Level::default());
                }
                // Несколько абзацев одного уровня меняют его одинаково.
                let mut level = shape.body.levels.get(at).cloned().unwrap_or_default();
                change(&mut level, line);
                levels[at] = level;
            }
            while levels.last() == Some(&Level::default()) {
                levels.pop();
            }
            shape.body.levels = levels;
        })?;
        Ok(edit.select(place.selection(Some(*span))))
    }
}

/// Абзац с теми же свойствами, что у уровня.
fn paragraph_of(level: &Level) -> TextParagraph {
    TextParagraph {
        align: level.align,
        bullet: level.bullet.clone(),
        marker: level.marker.clone(),
        margin: level.margin,
        indent: level.indent,
        tabs: level.tabs.clone(),
        line: level.line,
        before: level.before,
        after: level.after,
        ..TextParagraph::default()
    }
}

/// Прямое оформление абзаца без текста и уровня.
fn lines_of(line: &TextParagraph) -> TextParagraph {
    TextParagraph {
        runs: Vec::new(),
        level: 0,
        origin: None,
        ..line.clone()
    }
}

fn insertion(label: Phrase, at: usize, mut layout: Layout) -> SlidesTransaction {
    let id = SlideId::of_layout(LayoutId(at as u32));
    layout.page.id = id;
    layout.page.layout = LayoutId(at as u32);
    layout.settle();
    let layout = Box::new(layout);
    let step = Operation::InsertLayout { at, layout };
    SlidesTransaction::single(label, step).select(Selection::slide(id))
}
