//! Какой оператор нарисовал каждую букву и каждое изображение.
//!
//! Операторы показа обёрнуты метками содержимого, и разборщик страницы
//! сообщает о метках вместе с буквами. Так место буквы в потоке известно
//! точно, а шрифты и кодировки разбирает одна и та же библиотека.

use std::collections::{BTreeMap, HashMap};

use hayro_interpret::font::GlyphRun;
use hayro_interpret::hayro_cmap::WritingMode;
use hayro_interpret::hayro_syntax::content::TypedIter;
use hayro_interpret::hayro_syntax::object::{Dict, Stream};
use hayro_interpret::hayro_syntax::page::{Page, Resources};
use hayro_interpret::hayro_syntax::xref::XRef;
use hayro_interpret::kurbo::{Affine, BezPath, Rect};
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, interpret,
};
use ro_pdf::TextFragment;

use super::state::{State, Walker};
use crate::read::geometry::to_page;
use crate::read::text::{Collector, Letter, Part, Repeats, page_area};
use crate::syntax::{ObjectId, Operator, operators, plain_name};

const MARK: &[u8] = b"RoMark";
/// Вложенность рисунков и их число на странице.
const MAX_DEPTH: usize = 12;
const MAX_LAYERS: usize = 512;

/// Поток содержимого: страница или вложенный рисунок.
pub(super) struct Layer<'a> {
    pub data: Vec<u8>,
    pub operators: Vec<Operator>,
    pub resources: Resources<'a>,
    /// Словарь ресурсов как в файле.
    pub known: Dict<'a>,
    /// Рисунок и место, где он показан: слой и номер оператора.
    pub form: Option<(Stream<'a>, usize, usize)>,
    pub start: State,
    /// Состояние на операторах, которые показывают текст и изображения.
    pub states: HashMap<usize, State>,
    /// Метки содержимого, внутри которых стоят эти операторы.
    pub marks: HashMap<usize, Vec<usize>>,
}

impl<'a> Layer<'a> {
    /// Объект рисунка или изображения с этим именем.
    pub fn object(&self, name: &[u8]) -> Option<ObjectId> {
        let id = self.resources.x_objects.get_ref(name)?;
        Some((id.obj_number, id.gen_number))
    }

    /// Поток, который показывает оператор `Do`.
    fn stream(&self, operator: usize) -> Option<Stream<'a>> {
        let place = self.operators.get(operator)?;
        if place.name(&self.data) != b"Do" {
            return None;
        }
        let name = plain_name(place.operands(&self.data).first()?);
        self.resources.x_objects.get::<Stream<'a>>(name)
    }
}

/// Изображение любого размера и его место на странице.
pub(super) struct Drawn {
    pub layer: usize,
    pub operator: usize,
    pub place: Affine,
    pub shape: Rect,
}

/// Буква и её место в потоке.
pub(super) struct Shown {
    pub layer: usize,
    pub operator: usize,
    /// Номер кода внутри оператора.
    pub item: usize,
    pub code: u32,
    pub letter: Letter,
    pub is_vertical: bool,
}

pub(super) struct Trace<'a> {
    pub xref: &'a XRef,
    pub cache: InterpreterCache<'a>,
    pub area: Rect,
    pub layers: Vec<Layer<'a>>,
    pub letters: Vec<Shown>,
    /// Слой и оператор каждого изображения страницы.
    pub images: Vec<(usize, usize)>,
    /// Все изображения, в том числе мелкие.
    pub pictures: Vec<Drawn>,
    /// Разбирать и то, что страница сейчас не показывает: выключенные слои и
    /// рисунки без букв.
    is_whole: bool,
    /// Вложенность превысила предел, часть страницы осталась неизвестной.
    pub is_cut: bool,
    pub lines: Vec<TextFragment>,
    pub parts: Vec<Vec<Part>>,
    pub areas: Vec<ro_pdf::Rect>,
}

/// Что нарисовал один оператор.
enum Event {
    Letter {
        code: u32,
        letter: Letter,
        is_vertical: bool,
    },
    Image(Affine, Rect),
}

/// То же вместе с местом в потоках.
struct Placed {
    layer: usize,
    operator: usize,
    event: Event,
}

#[derive(Default)]
struct Recorder {
    marks: Vec<Option<usize>>,
    repeats: Repeats,
    events: Vec<(usize, Event)>,
}

impl Recorder {
    fn push(&mut self, event: Event) {
        if let Some(Some(operator)) = self.marks.last() {
            self.events.push((*operator, event));
        }
    }
}

impl<'a> Device<'a> for Recorder {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        if self.repeats.is_repeat(run, props.transform, mode) {
            return;
        }
        for glyph in run.glyphs() {
            self.push(Event::Letter {
                code: glyph.char_code(),
                letter: Letter::new(glyph, props.transform * glyph.transform()),
                is_vertical: matches!(run.writing_mode(), WritingMode::Vertical),
            });
        }
    }
    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        let (width, height) = (f64::from(image.width()), f64::from(image.height()));
        let shape = Rect::new(0.0, 0.0, width, height);
        self.push(Event::Image(props.transform, shape));
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
    fn begin_marked_content(&mut self, tag: &[u8], _: Option<&Dict<'_>>) {
        let number = tag.strip_prefix(MARK).and_then(|digits| {
            let digits = std::str::from_utf8(digits).ok()?;
            digits.parse().ok()
        });
        let outer = self.marks.last().copied().flatten();
        self.marks.push(number.or(outer));
    }
    fn end_marked_content(&mut self) {
        self.marks.pop();
    }
}

fn is_text(name: &[u8]) -> bool {
    matches!(name, b"Tj" | b"TJ" | b"'" | b"\"")
}

impl<'a> Trace<'a> {
    pub fn new(page: &Page<'a>, known: Dict<'a>) -> Self {
        Self::read(page, known, false)
    }

    /// Вместе с содержимым выключенных слоёв.
    pub fn whole(page: &Page<'a>, known: Dict<'a>) -> Self {
        Self::read(page, known, true)
    }

    fn read(page: &Page<'a>, known: Dict<'a>, is_whole: bool) -> Self {
        let area = page_area(page);
        let mut trace = Self {
            xref: page.xref(),
            cache: InterpreterCache::new(),
            area,
            layers: Vec::new(),
            letters: Vec::new(),
            images: Vec::new(),
            pictures: Vec::new(),
            is_whole,
            is_cut: false,
            lines: Vec::new(),
            parts: Vec::new(),
            areas: Vec::new(),
        };
        let data = page.page_stream().unwrap_or_default().to_vec();
        let state = State::new(to_page(page), area);
        let own = (page.resources().clone(), known);
        let events = trace.layer(data, own, None, state, 0);
        trace.collect(events);
        trace
    }

    /// Собирает строки тем же способом, каким их прочитало открытие файла.
    fn collect(&mut self, events: Vec<Placed>) {
        let mut collector = Collector::new(self.area);
        let mut items: HashMap<(usize, usize), usize> = HashMap::new();
        for placed in events {
            let (layer, operator) = (placed.layer, placed.operator);
            match placed.event {
                Event::Letter {
                    code,
                    letter,
                    is_vertical,
                } => {
                    let item = items.entry((layer, operator)).or_default();
                    collector.letter(&letter, Some(self.letters.len()));
                    self.letters.push(Shown {
                        layer,
                        operator,
                        item: *item,
                        code,
                        letter,
                        is_vertical,
                    });
                    *item += 1;
                }
                Event::Image(place, shape) => {
                    self.pictures.push(Drawn {
                        layer,
                        operator,
                        place,
                        shape,
                    });
                    if collector.image(place, shape) {
                        self.images.push((layer, operator));
                    }
                }
            }
        }
        let collector = collector.finish();
        self.lines = collector.fragments;
        self.parts = collector.parts;
        self.areas = collector.images;
    }

    fn layer(
        &mut self,
        data: Vec<u8>,
        (resources, known): (Resources<'a>, Dict<'a>),
        form: Option<(Stream<'a>, usize, usize)>,
        start: State,
        depth: usize,
    ) -> Vec<Placed> {
        let number = self.layers.len();
        let operators = operators(&data);
        let mut walker = Walker::new(start.clone());
        let (mut states, mut marks) = (HashMap::new(), HashMap::new());
        let mut marked: Vec<u8> = Vec::with_capacity(data.len() + data.len() / 2);
        let mut copied = 0;
        for (index, operator) in operators.iter().enumerate() {
            walker.step(&data, index, operator, &resources);
            let name = operator.name(&data);
            let is_hiding = self.is_whole && name == b"BDC";
            if is_hiding && operator.operands(&data).first() == Some(&&b"/OC"[..]) {
                // Выключенный слой разбирается как обычное содержимое.
                marked.extend_from_slice(&data[copied..operator.start]);
                marked.extend_from_slice(b" /RoLayer BMC ");
                copied = operator.end;
                continue;
            }
            if !is_text(name) && !matches!(name, b"Do" | b"BI") {
                continue;
            }
            states.insert(index, walker.state.clone());
            if !walker.marks.is_empty() {
                marks.insert(index, walker.marks.clone());
            }
            marked.extend_from_slice(&data[copied..operator.start]);
            marked.extend_from_slice(b" /");
            marked.extend_from_slice(MARK);
            marked.extend_from_slice(format!("{index} BMC ").as_bytes());
            marked.extend_from_slice(&data[operator.range()]);
            marked.extend_from_slice(b" EMC ");
            copied = operator.end;
        }
        marked.extend_from_slice(&data[copied..]);

        let settings = InterpreterSettings::default();
        let mut context = Context::new(start.place, self.area, &self.cache, self.xref, settings);
        let mut recorder = Recorder::default();
        interpret(
            TypedIter::new(&marked),
            &resources,
            &mut context,
            &mut recorder,
        );
        drop(marked);
        self.layers.push(Layer {
            data,
            operators,
            resources,
            known,
            form,
            start,
            states,
            marks,
        });

        let mut found: BTreeMap<usize, Vec<Event>> = BTreeMap::new();
        for (operator, event) in recorder.events {
            found.entry(operator).or_default().push(event);
        }
        if self.is_whole {
            let own = &self.layers[number];
            for (index, operator) in own.operators.iter().enumerate() {
                if operator.name(&own.data) == b"Do" {
                    found.entry(index).or_default();
                }
            }
        }
        let mut output = Vec::new();
        for (operator, mut events) in found {
            // Внутри рисунка место каждой буквы ищется заново. Если число букв
            // не совпало, правка внутри него остаётся закрытой.
            let inner = self.nested(number, operator, depth);
            if let Some(inner) = inner
                && (self.is_whole || inner.len() == events.len())
            {
                output.extend(inner);
                continue;
            }
            if events.is_empty() {
                events.extend(self.hidden(number, operator));
            }
            output.extend(events.into_iter().map(|event| Placed {
                layer: number,
                operator,
                event,
            }));
        }
        output
    }

    /// Изображение, которое разборщик не показал: оно лежит в выключенном
    /// слое.
    fn hidden(&self, layer: usize, operator: usize) -> Option<Event> {
        let own = &self.layers[layer];
        let stream = own.stream(operator)?;
        let side = |key: &str| stream.dict().get::<f64>(key).filter(|side| *side >= 1.0);
        let (width, height) = (side("Width")?, side("Height")?);
        // Изображение занимает единичный квадрат, его первая строка — вверху.
        let unit = Affine::new([1.0 / width, 0.0, 0.0, -1.0 / height, 0.0, 1.0]);
        let place = own.states.get(&operator)?.place * unit;
        Some(Event::Image(place, Rect::new(0.0, 0.0, width, height)))
    }

    fn nested(&mut self, layer: usize, operator: usize, depth: usize) -> Option<Vec<Placed>> {
        let own = &self.layers[layer];
        let stream = own.stream(operator)?;
        let dict = stream.dict();
        let matrix = dict.get::<[f64; 6]>("Matrix");
        let [x0, y0, x1, y1] = dict.get::<[f64; 4]>("BBox")?;
        let is_deep = depth >= MAX_DEPTH || self.layers.len() >= MAX_LAYERS;
        let Some(data) = stream.decoded_data().ok().filter(|_| !is_deep) else {
            self.is_cut = true;
            return None;
        };
        let data = data.into_owned();
        let matrix = Affine::new(matrix.unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
        let bounds = Rect::from_points((x0, y0), (x1, y1));
        let state = own.states.get(&operator)?.nested(matrix, bounds);
        let resources = match dict.get::<Dict<'a>>("Resources") {
            Some(known) => (Resources::new(known.clone()), known),
            None => (own.resources.clone(), own.known.clone()),
        };
        let form = Some((stream, layer, operator));
        Some(self.layer(data, resources, form, state, depth + 1))
    }

    pub fn is_text(&self, layer: usize, operator: usize) -> bool {
        let own = &self.layers[layer];
        is_text(own.operators[operator].name(&own.data))
    }

    /// Показывает ли оператор само изображение, а не рисунок с ним.
    pub fn is_picture(&self, layer: usize, operator: usize) -> bool {
        let own = &self.layers[layer];
        let is_inline = own.operators[operator].name(&own.data) == b"BI";
        let stream = own.stream(operator);
        is_inline || stream.is_some_and(|stream| !stream.dict().contains_key("BBox"))
    }

    pub fn stream(&self, layer: usize, operator: usize) -> Option<Stream<'a>> {
        self.layers[layer].stream(operator)
    }

    /// Все буквы оператора по порядку.
    pub fn letters_of(&self, layer: usize, operator: usize) -> Vec<&Shown> {
        let own = self.letters.iter();
        own.filter(|shown| shown.layer == layer && shown.operator == operator)
            .collect()
    }
}
