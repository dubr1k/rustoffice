//! Фигуры страницы.

use ro_codecs::{raster, xml::escape_text};
use ro_i18n::Phrase;
use ro_odf::attribute;
use ro_slides::shapes::{Outline, Segment};
use ro_slides::{Frame, Link, Shape, ShapeKind, TextParagraph};

use super::Writer;
use super::look::body;
use crate::geometry::written;
use crate::recording;
use crate::units::{DEGREE, length};

/// Глубже настоящие группы не вкладывают.
const MAX_DEPTH: usize = 16;
/// EMU в единице поля контура: сотая доля пункта.
const UNIT: f64 = 127.0;
const EMBED: &str = " xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"";

/// Как фигура записывается на страницу.
#[derive(Clone, Copy)]
pub(super) struct Role<'r> {
    /// Слой: у образца свой.
    pub layer: &'r str,
    /// Вид заполнителя и стиль образца, от которого он зависит.
    pub class: Option<(&'r str, &'r str)>,
    /// Поле вместо текста: колонтитул образца.
    pub field: Option<&'r str>,
}

impl Writer<'_> {
    pub(super) fn shape(&mut self, shape: &Shape, role: Role<'_>, depth: usize) -> String {
        if depth > MAX_DEPTH {
            return String::new();
        }
        if shape.look.solid.is_some() {
            self.notice(Phrase::new(
                "Объём фигур не записан",
                "3D shape effects were not written",
            ));
        }
        match shape.kind {
            ShapeKind::Figure => self.figure(shape, role),
            ShapeKind::Line => self.connector(shape, role),
            ShapeKind::Picture => self.image(shape, role),
            ShapeKind::Table => {
                let Some(table) = &shape.table else {
                    return String::new();
                };
                let inner = self.table(table);
                let start = self.start(shape, role, "");
                let end = self.end(shape);
                format!(
                    "<draw:frame{start}{}>{inner}{end}</draw:frame>",
                    place(&shape.frame)
                )
            }
            ShapeKind::Chart => self.chart(shape, role),
            ShapeKind::Group => self.group(shape, shape.group.as_ref(), role, depth),
            ShapeKind::Diagram | ShapeKind::Unknown => {
                self.notice(Phrase::new(
                    "Схемы SmartArt и вложенные объекты записаны фигурами или картинками",
                    "SmartArt diagrams and embedded objects were written as shapes or pictures",
                ));
                match &shape.preview {
                    Some(preview) => self.group(shape, Some(preview), role, depth),
                    None => self.image(shape, role),
                }
            }
        }
    }

    fn group(
        &mut self,
        shape: &Shape,
        group: Option<&ro_slides::Group>,
        role: Role<'_>,
        depth: usize,
    ) -> String {
        let Some(group) = group else {
            return String::new();
        };
        let mut inner = String::new();
        for own in &group.shapes {
            let own = own.lifted(&group.space, &shape.frame);
            inner += &self.shape(&own, role, depth + 1);
        }
        if inner.is_empty() {
            return inner;
        }
        let end = self.end(shape);
        format!(
            "<draw:g{}{}>{end}{inner}</draw:g>",
            attribute("draw:name", &shape.name),
            attribute("draw:layer", role.layer)
        )
    }

    /// Атрибуты стиля, слоя и имени. `extra` — свойства сверх вида фигуры.
    fn start(&mut self, shape: &Shape, role: Role<'_>, extra: &str) -> String {
        let has_look = !matches!(shape.kind, ShapeKind::Table | ShapeKind::Chart);
        let mut look = String::new();
        if has_look {
            look += &self.fill(&shape.look.fill);
            look += &self.line(&shape.look.line);
            look += &self.shadow(&shape.look.effects);
        }
        let mut flow = "lr-tb";
        if shape.text.is_some() {
            let (own, direction) = body(shape);
            look += &own;
            flow = direction;
        }
        let properties = format!(
            "<style:graphic-properties{look}{extra}/><style:paragraph-properties style:writing-mode=\"{flow}\"/>"
        );
        let style = match role.class {
            Some((_, parent)) => {
                let body = format!(
                    "{}>{properties}",
                    attribute("style:parent-style-name", parent)
                );
                let name = self.style("pr", "presentation", &body);
                attribute("presentation:style-name", &name)
            }
            None => {
                let body = format!(" style:parent-style-name=\"standard\">{properties}");
                let name = self.style("gr", "graphic", &body);
                attribute("draw:style-name", &name)
            }
        };
        format!(
            "{style}{}{}",
            attribute("draw:layer", role.layer),
            attribute("draw:name", &shape.name)
        )
    }

    /// Описание и действие по щелчку.
    fn end(&mut self, shape: &Shape) -> String {
        let mut output = String::new();
        if !shape.description.is_empty() {
            output += &format!("<svg:desc>{}</svg:desc>", escape_text(&shape.description));
        }
        let Some(link) = &shape.link else {
            return output;
        };
        let action = match link {
            Link::Next => " presentation:action=\"next-page\"".to_owned(),
            Link::Previous => " presentation:action=\"previous-page\"".to_owned(),
            Link::First => " presentation:action=\"first-page\"".to_owned(),
            Link::Last => " presentation:action=\"last-page\"".to_owned(),
            Link::End => " presentation:action=\"stop\"".to_owned(),
            Link::Address(_) | Link::Slide(_) => match self.address(link) {
                Some(address) => format!(
                    " presentation:action=\"show\"{} xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onRequest\"",
                    attribute("xlink:href", &address)
                ),
                None => return output,
            },
            Link::Show(..) | Link::Blocked => {
                self.notice(Phrase::new(
                    "Часть действий по щелчку не записана",
                    "Some click actions were not written",
                ));
                return output;
            }
        };
        output
            + &format!(
                "<office:event-listeners><presentation:event-listener script:event-name=\"dom:click\"{action}/></office:event-listeners>"
            )
    }

    fn text(&mut self, shape: &Shape) -> String {
        let text: &[TextParagraph] = shape.text.as_deref().unwrap_or_default();
        self.paragraphs(text, &shape.levels)
    }

    fn figure(&mut self, shape: &Shape, role: Role<'_>) -> String {
        let is_box = role.class.is_some() || shape.is_text_box || shape.holder.is_some();
        let start = self.start(shape, role, "");
        let end = self.end(shape);
        if is_box && shape.geometry.is_rectangle() {
            let is_empty = shape.text.iter().flatten().all(TextParagraph::is_empty);
            let text = match (role.field, is_empty && role.class.is_some()) {
                (Some(field), _) => self.field(shape, field),
                (None, true) => String::new(),
                (None, false) => self.text(shape),
            };
            let class = role.class.map_or_else(String::new, |(class, _)| {
                let stub = match is_empty && role.field.is_none() {
                    true => " presentation:placeholder=\"true\"",
                    false => "",
                };
                format!("{}{stub}", attribute("presentation:class", class))
            });
            return format!(
                "<draw:frame{start}{class}{}><draw:text-box>{text}</draw:text-box>{end}</draw:frame>",
                place(&shape.frame)
            );
        }
        let text = self.text(shape);
        let size = (shape.frame.width, shape.frame.height);
        format!(
            "<draw:custom-shape{start}{}>{end}{text}{}</draw:custom-shape>",
            place(&shape.frame),
            written(&shape.geometry, size, shape.frame.flips)
        )
    }

    /// Прямая остаётся линией, остальные соединители — контуром.
    fn connector(&mut self, shape: &Shape, role: Role<'_>) -> String {
        let start = self.start(shape, role, "");
        let end = self.end(shape);
        let frame = &shape.frame;
        let is_straight = matches!(shape.geometry.name(), Some("line" | "straightConnector1"));
        let (width, height) = (frame.width as f64, frame.height as f64);
        if !is_straight {
            let side = |emu: f64| (emu / UNIT).max(1.0);
            let (wide, high) = (side(width), side(height));
            let outline = shape.geometry.outline_in((wide, high), UNIT);
            return format!(
                "<draw:path{start}{} svg:viewBox=\"0 0 {} {}\"{}>{end}</draw:path>",
                place(frame),
                wide.round(),
                high.round(),
                attribute("svg:d", &route(&outline, (wide, high), frame.flips))
            );
        }
        let center = (frame.x as f64 + width / 2.0, frame.y as f64 + height / 2.0);
        let (sin, cos) = (frame.rotation as f64 / DEGREE).to_radians().sin_cos();
        let half = (
            if frame.flips.0 { -width } else { width } / 2.0,
            if frame.flips.1 { -height } else { height } / 2.0,
        );
        let point = |x: f64, y: f64| {
            let own = (center.0 + x * cos - y * sin, center.1 + x * sin + y * cos);
            (length(own.0.round() as i64), length(own.1.round() as i64))
        };
        let (from, to) = (point(-half.0, -half.1), point(half.0, half.1));
        format!(
            "<draw:line{start} svg:x1=\"{}\" svg:y1=\"{}\" svg:x2=\"{}\" svg:y2=\"{}\">{end}</draw:line>",
            from.0, from.1, to.0, to.1
        )
    }

    fn image(&mut self, shape: &Shape, role: Role<'_>) -> String {
        let record = self.recording(shape);
        let mut target = String::new();
        if !record.is_empty() && !self.in_master {
            let id = self.records;
            self.tracks.insert(shape.id, id);
            target = format!(r#" xml:id="media{id}" draw:id="media{id}""#);
        }
        let Some((address, data)) = shape.resource.as_ref().and_then(|name| self.picture(name))
        else {
            if !record.is_empty() {
                self.notice(Phrase::new(
                    "Запись сохранена без исходной заставки",
                    "The recording was saved without the original poster",
                ));
                let start = self.start(shape, role, "");
                let end = self.end(shape);
                return format!(
                    "<draw:frame{start}{target}{}>{record}{end}</draw:frame>",
                    place(&shape.frame)
                );
            }
            self.notice(Phrase::new(
                "Часть рисунков не записана: такой вид OpenDocument не хранит",
                "Some pictures were not written: OpenDocument does not store this kind",
            ));
            return String::new();
        };
        if !shape.geometry.is_rectangle() {
            self.notice(Phrase::new(
                "Рисунки, обрезанные по фигуре, записаны прямоугольными",
                "Pictures cropped to a shape were written as rectangles",
            ));
        }
        let mut extra = format!(" draw:image-opacity=\"{}%\"", shape.tone.opacity / 1000);
        if !shape.crop.is_empty()
            && let Some((width, height)) = raster::pixels(&data)
        {
            let share = |share: i32, whole: u32| {
                // Точка — три четверти пункта.
                format!(
                    "{}pt",
                    f64::from(share) / 100_000.0 * f64::from(whole) * 0.75
                )
            };
            extra += &format!(
                " fo:clip=\"rect({}, {}, {}, {})\"",
                share(shape.crop.top, height),
                share(shape.crop.right, width),
                share(shape.crop.bottom, height),
                share(shape.crop.left, width)
            );
        }
        let mirror = match shape.frame.flips {
            (true, true) => "horizontal vertical",
            (true, false) => "horizontal",
            (false, true) => "vertical",
            (false, false) => "none",
        };
        extra += &format!(" style:mirror=\"{mirror}\"");
        let start = self.start(shape, role, &extra);
        let end = self.end(shape);
        format!(
            "<draw:frame{start}{target}{}>{record}<draw:image{}{EMBED}/>{end}</draw:frame>",
            place(&shape.frame),
            attribute("xlink:href", &address)
        )
    }

    /// Звук или видео, которое показывает рисунок.
    fn recording(&mut self, shape: &Shape) -> String {
        let Some(track) = &shape.track else {
            return String::new();
        };
        let name = track.resource.as_str();
        let format = recording::format(name)
            .filter(|(_, mime)| mime.starts_with("video/") == track.is_video);
        let Some((extension, kind)) = format.filter(|_| !track.is_external) else {
            self.notice(Phrase::new(
                "Внешние записи и записи неизвестного формата не перенесены в ODP",
                "External recordings and unsupported formats were not carried over to ODP",
            ));
            return String::new();
        };
        let added = self.deck.media.get(name).map(|media| media.bytes.to_vec());
        let Some(data) = added.or_else(|| (self.resource)(name)) else {
            self.notice(Phrase::new(
                "Не удалось получить данные записи для ODP",
                "Recording data could not be retrieved for ODP",
            ));
            return String::new();
        };
        let (parameters, rounded) = recording::write(track.playback);
        if rounded {
            self.notice(Phrase::new(
                "Громкость записи округлена до целых децибел в пределах системного уровня",
                "Playback volume was rounded to whole decibels up to the system level",
            ));
        }
        if track.playback.trim != (0, 0) || track.playback.hides || track.is_narration {
            self.notice(Phrase::new(
                "ODP сохраняет запись целиком, без обрезки, скрытия и признака закадрового голоса",
                "ODP keeps the entire recording without trimming, hiding or the narration flag",
            ));
        }
        self.records += 1;
        let place = format!("Media/record{}.{extension}", self.records);
        self.bundle.add(&place, kind, data);
        format!(
            "<draw:plugin{}{EMBED} draw:mime-type=\"{kind}\">{parameters}</draw:plugin>",
            attribute("xlink:href", &place)
        )
    }

    fn chart(&mut self, shape: &Shape, role: Role<'_>) -> String {
        let Some(chart) = &shape.chart else {
            return self.image(shape, role);
        };
        let points = |emu: i64| emu as f64 / ro_slides::EMU_PER_POINT as f64;
        let size = (points(shape.frame.width), points(shape.frame.height));
        // Ячеек, на которые можно сослаться, у слайда нет.
        let content = ro_odf_chart::write(chart, size, &|_| None);
        let address = self.bundle.chart(&content);
        let start = self.start(shape, role, "");
        let end = self.end(shape);
        format!(
            "<draw:frame{start}{}><draw:object{}{EMBED}/>{end}</draw:frame>",
            place(&shape.frame),
            attribute("xlink:href", &address)
        )
    }
}

/// Размер и место. Повёрнутая фигура задаётся преобразованием вокруг угла.
fn place(frame: &Frame) -> String {
    let size = format!(
        " svg:width=\"{}\" svg:height=\"{}\"",
        length(frame.width),
        length(frame.height)
    );
    if frame.rotation == 0 {
        return format!(
            "{size} svg:x=\"{}\" svg:y=\"{}\"",
            length(frame.x),
            length(frame.y)
        );
    }
    let angle = (frame.rotation as f64 / DEGREE).to_radians();
    let (sin, cos) = angle.sin_cos();
    let half = (frame.width as f64 / 2.0, frame.height as f64 / 2.0);
    let x = frame.x as f64 + half.0 - (half.0 * cos - half.1 * sin);
    let y = frame.y as f64 + half.1 - (half.0 * sin + half.1 * cos);
    format!(
        "{size} draw:transform=\"rotate ({}) translate ({} {})\"",
        -angle,
        length(x.round() as i64),
        length(y.round() as i64)
    )
}

/// Путь SVG по контуру. Отражение входит прямо в точки.
fn route(outline: &Outline, (width, height): (f64, f64), flips: (bool, bool)) -> String {
    let x = |own: f64| if flips.0 { width - own } else { own }.round() as i64;
    let y = |own: f64| if flips.1 { height - own } else { own }.round() as i64;
    let mut output = String::new();
    for segment in outline.figures.iter().flat_map(|figure| &figure.segments) {
        output += &match segment {
            Segment::Move(a, b) => format!("M{} {}", x(*a), y(*b)),
            Segment::Line(a, b) => format!("L{} {}", x(*a), y(*b)),
            Segment::Cubic([a, b, c, d, e, f]) => format!(
                "C{} {} {} {} {} {}",
                x(*a),
                y(*b),
                x(*c),
                y(*d),
                x(*e),
                y(*f)
            ),
            Segment::Close => "Z".to_owned(),
        };
    }
    output
}
