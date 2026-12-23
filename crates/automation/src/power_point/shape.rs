//! Одна фигура: место, вид, слой, ссылка по щелчку.

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_slides::shapes::Geometry;
use ro_slides::{Frame, HolderKey, Link, Order, Selection, Shape, ShapeKind, SlideId};

use super::thing::{At, Clicked, Home, Painted, Stroke, Thing};
use super::{PowerPoint, emu, points, state};
use crate::given::{arranged, given as present, needed, nothing, whole};

/// Шестидесятитысячные доли градуса.
const DEGREE: f64 = 60_000.0;
const TURN: f64 = 360.0;

/// Номера `msoShape…` и имена фигур DrawingML.
const FIGURES: [(i64, &str); 136] = [
    (1, "rect"),
    (2, "parallelogram"),
    (3, "trapezoid"),
    (4, "diamond"),
    (5, "roundRect"),
    (6, "octagon"),
    (7, "triangle"),
    (8, "rtTriangle"),
    (9, "ellipse"),
    (10, "hexagon"),
    (11, "plus"),
    (12, "pentagon"),
    (13, "can"),
    (14, "cube"),
    (15, "bevel"),
    (16, "foldedCorner"),
    (17, "smileyFace"),
    (18, "donut"),
    (19, "noSmoking"),
    (20, "blockArc"),
    (21, "heart"),
    (22, "lightningBolt"),
    (23, "sun"),
    (24, "moon"),
    (25, "arc"),
    (26, "bracketPair"),
    (27, "bracePair"),
    (28, "plaque"),
    (29, "leftBracket"),
    (30, "rightBracket"),
    (31, "leftBrace"),
    (32, "rightBrace"),
    (33, "rightArrow"),
    (34, "leftArrow"),
    (35, "upArrow"),
    (36, "downArrow"),
    (37, "leftRightArrow"),
    (38, "upDownArrow"),
    (39, "quadArrow"),
    (40, "leftRightUpArrow"),
    (41, "bentArrow"),
    (42, "uturnArrow"),
    (43, "leftUpArrow"),
    (44, "bentUpArrow"),
    (45, "curvedRightArrow"),
    (46, "curvedLeftArrow"),
    (47, "curvedUpArrow"),
    (48, "curvedDownArrow"),
    (49, "stripedRightArrow"),
    (50, "notchedRightArrow"),
    (51, "homePlate"),
    (52, "chevron"),
    (53, "rightArrowCallout"),
    (54, "leftArrowCallout"),
    (55, "upArrowCallout"),
    (56, "downArrowCallout"),
    (57, "leftRightArrowCallout"),
    (58, "upDownArrowCallout"),
    (59, "quadArrowCallout"),
    (60, "circularArrow"),
    (61, "flowChartProcess"),
    (62, "flowChartAlternateProcess"),
    (63, "flowChartDecision"),
    (64, "flowChartInputOutput"),
    (65, "flowChartPredefinedProcess"),
    (66, "flowChartInternalStorage"),
    (67, "flowChartDocument"),
    (68, "flowChartMultidocument"),
    (69, "flowChartTerminator"),
    (70, "flowChartPreparation"),
    (71, "flowChartManualInput"),
    (72, "flowChartManualOperation"),
    (73, "flowChartConnector"),
    (74, "flowChartOffpageConnector"),
    (75, "flowChartPunchedCard"),
    (76, "flowChartPunchedTape"),
    (77, "flowChartSummingJunction"),
    (78, "flowChartOr"),
    (79, "flowChartCollate"),
    (80, "flowChartSort"),
    (81, "flowChartExtract"),
    (82, "flowChartMerge"),
    (83, "flowChartOnlineStorage"),
    (84, "flowChartDelay"),
    (85, "flowChartMagneticTape"),
    (86, "flowChartMagneticDisk"),
    (87, "flowChartMagneticDrum"),
    (88, "flowChartDisplay"),
    (89, "irregularSeal1"),
    (90, "irregularSeal2"),
    (91, "star4"),
    (92, "star5"),
    (93, "star8"),
    (94, "star16"),
    (95, "star24"),
    (96, "star32"),
    (97, "ribbon2"),
    (98, "ribbon"),
    (99, "ellipseRibbon2"),
    (100, "ellipseRibbon"),
    (101, "verticalScroll"),
    (102, "horizontalScroll"),
    (103, "wave"),
    (104, "doubleWave"),
    (105, "wedgeRectCallout"),
    (106, "wedgeRoundRectCallout"),
    (107, "wedgeEllipseCallout"),
    (108, "cloudCallout"),
    (140, "leftRightRibbon"),
    (141, "diagStripe"),
    (142, "pie"),
    (144, "decagon"),
    (145, "heptagon"),
    (146, "dodecagon"),
    (147, "star6"),
    (148, "star7"),
    (149, "star10"),
    (150, "star12"),
    (151, "round1Rect"),
    (152, "round2SameRect"),
    (153, "round2DiagRect"),
    (154, "snipRoundRect"),
    (155, "snip1Rect"),
    (156, "snip2SameRect"),
    (157, "snip2DiagRect"),
    (158, "frame"),
    (159, "halfFrame"),
    (160, "teardrop"),
    (161, "chord"),
    (162, "corner"),
    (163, "mathPlus"),
    (164, "mathMinus"),
    (165, "mathMultiply"),
    (166, "mathDivide"),
    (167, "mathEqual"),
    (168, "mathNotEqual"),
];

/// Фигура по номеру `msoShape…`.
pub(super) fn geometry(number: i64) -> Option<Geometry> {
    // «Облако» стоит в перечне отдельно от остальных.
    let name = match number {
        179 => "cloud",
        _ => {
            let mut all = FIGURES.iter();
            all.find(|(known, _)| *known == number)?.1
        }
    };
    Some(Geometry::preset(name))
}

/// Номер `msoShape…`. Меньше единицы — в перечне такой нет.
pub(crate) fn figure_number(own: &Shape) -> i32 {
    let Geometry::Preset { name, .. } = &own.geometry else {
        return 138;
    };
    if name == "cloud" {
        return 179;
    }
    let mut all = FIGURES.iter();
    all.find(|(_, known)| known == name)
        .map_or(-2, |(number, _)| *number as i32)
}

/// Номер вида заполнителя `ppPlaceholder…`.
fn holder_number(own: &HolderKey) -> i32 {
    match own.kind.as_deref() {
        Some("title") => 1,
        Some("body") => 2,
        Some("ctrTitle") => 3,
        Some("subTitle") => 4,
        Some("chart") => 8,
        Some("clipArt") => 9,
        Some("dgm") => 11,
        Some("tbl") => 12,
        Some("sldNum") => 13,
        Some("hdr") => 14,
        Some("ftr") => 15,
        Some("dt") => 16,
        Some("pic") => 18,
        _ => 7,
    }
}

fn shape_type(own: &Shape) -> i32 {
    match own.kind {
        _ if own.holder.is_some() => 14,
        _ if own.track.is_some() => 16,
        ShapeKind::Picture => 13,
        ShapeKind::Chart => 3,
        ShapeKind::Table => 19,
        ShapeKind::Group => 6,
        ShapeKind::Diagram => 24,
        ShapeKind::Line => 9,
        ShapeKind::Figure if own.is_text_box => 17,
        ShapeKind::Figure if matches!(own.geometry, Geometry::Custom(_)) => 5,
        ShapeKind::Figure => 1,
        ShapeKind::Unknown => -2,
    }
}

impl PowerPoint {
    pub(super) fn of_shape(
        &mut self,
        at: At,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let own = self.shape(at)?;
        let (slide, id) = at;
        match member {
            "" | "name" => Ok(Value::from(own.name.as_str())),
            "id" => Ok(Value::Long(
                i32::try_from(id.0).map_err(|_| Fault::OVERFLOW)?,
            )),
            "left" => Ok(points(own.frame.x)),
            "top" => Ok(points(own.frame.y)),
            "width" => Ok(points(own.frame.width)),
            "height" => Ok(points(own.frame.height)),
            "rotation" => {
                let own = (own.frame.rotation as f64 / DEGREE).rem_euclid(TURN);
                Ok(Value::Single(own as f32))
            }
            "horizontalflip" => Ok(state(Some(own.frame.flips.0))),
            "verticalflip" => Ok(state(Some(own.frame.flips.1))),
            "type" => Ok(Value::Long(shape_type(own))),
            "autoshapetype" => Ok(Value::Long(figure_number(own))),
            "connector" => Ok(state(Some(own.kind == ShapeKind::Line))),
            // Скрытых фигур модель не знает: все фигуры слайда видны.
            "visible" => Ok(state(Some(true))),
            "alternativetext" => Ok(Value::from(own.description.as_str())),
            "title" => Ok(Value::from("")),
            "zorderposition" => {
                let mut all = self.slide(slide)?.shapes.iter();
                let at = all.position(|own| own.id == id);
                Ok(Value::count(at.map_or(0, |at| at + 1)))
            }
            "hastextframe" => Ok(state(Some(own.text.is_some()))),
            "hastable" => Ok(state(Some(own.table.is_some()))),
            "haschart" => Ok(state(Some(own.chart.is_some()))),
            "hassmartart" => Ok(state(Some(own.diagram.is_some()))),
            "lockaspectratio" => Ok(state(Some(self.is_locked(at)?))),
            "textframe" | "textframe2" => {
                nothing(given)?;
                if own.text.is_none() {
                    return Err(self.unsupported(Phrase::new(
                        "у этого объекта нет текста. Проверьте HasTextFrame",
                        "this object has no text. Check HasTextFrame first",
                    )));
                }
                Ok(Thing::TextFrame(Home::from(at), member == "textframe2").value())
            }
            "fill" => Ok(Thing::Fill(Painted::Shape(at)).value()),
            "line" => Ok(Thing::Line(Stroke::Shape(at)).value()),
            "shadow" => Ok(Thing::Shadow(at).value()),
            "table" => match own.table.is_some() {
                true => Ok(Thing::Table(at).value()),
                false => Err(self.unsupported(Phrase::new(
                    "этот объект — не таблица",
                    "this object is not a table",
                ))),
            },
            "parent" => Ok(match slide.is_page() {
                true => Thing::Shapes(slide),
                false => Thing::Slide(slide),
            }
            .value()),
            "placeholderformat" => match own.holder.is_some() {
                true => Ok(Thing::Placeholder(at).value()),
                false => Err(self.unsupported(Phrase::new(
                    "эта фигура — не заполнитель",
                    "this shape is not a placeholder",
                ))),
            },
            "actionsettings" => match given.is_empty() {
                true => Ok(Thing::Actions(Clicked::Shape(at)).value()),
                false => self.of_actions(&Clicked::Shape(at), "item", given),
            },
            "delete" | "duplicate" | "copy" | "cut" | "ungroup" => {
                self.of_shape_range((slide, &[id].into()), member, given)
            }
            "select" => {
                let [replace] = arranged(given, ["replace"])?;
                let is_new = match present(&replace) {
                    Some(own) => self.truth(own)?,
                    None => true,
                };
                self.chosen = match is_new || self.chosen.slide != slide {
                    true => Selection::shape(slide, id),
                    false if self.chosen.contains(id) => return Ok(Value::Empty),
                    false => self.chosen.toggle(id),
                };
                Ok(Value::Empty)
            }
            "zorder" => {
                let [order] = arranged(given, ["zordercmd"])?;
                let order = match needed(whole(&order)?)? {
                    0 => Order::Front,
                    1 => Order::Back,
                    2 => Order::Forward,
                    3 => Order::Backward,
                    _ => return Err(Fault::ARGUMENT),
                };
                let edit = self.model().reorder_shape(slide, id, order);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "incrementleft" | "incrementtop" | "incrementrotation" => {
                let [step] = arranged(given, ["increment"])?;
                let step = self.number(needed(present(&step))?)?;
                let mut frame = own.frame;
                match member {
                    "incrementleft" => frame.x += emu(step),
                    "incrementtop" => frame.y += emu(step),
                    _ => {
                        let turned = frame.rotation as f64 / DEGREE + step;
                        frame.rotation = (turned.rem_euclid(TURN) * DEGREE).round() as i64;
                    }
                }
                self.place(at, frame)?;
                Ok(Value::Empty)
            }
            "scalewidth" | "scaleheight" => {
                let [factor, relative, anchor] =
                    arranged(given, ["factor", "relativetooriginalsize", "fscale"])?;
                let factor = self.number(needed(present(&factor))?)?;
                if present(&relative).is_some_and(|own| self.truth(own).unwrap_or(false)) {
                    return Err(self.unsupported(Phrase::new(
                        "исходный размер объекта не хранится. Используйте msoFalse",
                        "the original size of the object is not stored. Use msoFalse",
                    )));
                }
                if !(0.0..=1000.0).contains(&factor) {
                    return Err(Fault::ARGUMENT);
                }
                let mut frame = own.frame;
                let anchor = whole(&anchor)?.unwrap_or(0);
                let is_wide = member == "scalewidth";
                let size = if is_wide {
                    &mut frame.width
                } else {
                    &mut frame.height
                };
                let old = *size;
                *size = (old as f64 * factor).round() as i64;
                let grown = *size - old;
                let shift = match anchor {
                    0 => 0,
                    1 => grown / 2,
                    2 => grown,
                    _ => return Err(Fault::ARGUMENT),
                };
                match is_wide {
                    true => frame.x -= shift,
                    false => frame.y -= shift,
                }
                self.place(at, frame)?;
                Ok(Value::Empty)
            }
            "flip" => {
                let [side] = arranged(given, ["flipcmd"])?;
                let mut frame = own.frame;
                match needed(whole(&side)?)? {
                    0 => frame.flips.0 = !frame.flips.0,
                    1 => frame.flips.1 = !frame.flips.1,
                    _ => return Err(Fault::ARGUMENT),
                }
                self.place(at, frame)?;
                Ok(Value::Empty)
            }
            "groupitems" => Err(self.unsupported(Phrase::new(
                "фигуры внутри группы макросу недоступны. Сначала вызовите Ungroup",
                "shapes inside a group are not available to macros. Call Ungroup first",
            ))),
            "chart" | "smartart" | "oleformat" | "pictureformat" | "mediaformat"
            | "animationsettings" | "threed" | "glow" | "softedge" | "reflection"
            | "texteffect" | "adjustments" | "nodes" | "callout" | "tags" | "linkformat"
            | "connectorformat" | "export" | "pickup" | "apply" => {
                Err(self.unsupported(Phrase::new(
                    "это свойство фигуры макросу пока недоступно",
                    "this shape property is not available to macros yet",
                )))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn is_locked(&self, at: At) -> Result<bool, Fault> {
        let mut all = self.locks.iter();
        let own = all.find(|(known, _)| *known == at).map(|(_, own)| *own);
        // Пропорции рисунков PowerPoint сохраняет сам.
        Ok(own.unwrap_or(self.shape(at)?.kind == ShapeKind::Picture))
    }

    /// Ставит фигуру на место. Таблица меняет вместе с рамкой столбцы и строки.
    pub(super) fn place(&mut self, at: At, frame: Frame) -> Result<(), Fault> {
        let own = self.shape(at)?;
        let is_same = (frame.width, frame.height) == (own.frame.width, own.frame.height);
        let edit = match &own.table {
            Some(table) if !is_same => {
                let mut table = table.clone();
                table.stretch(frame.width, frame.height);
                self.model().resize_table(at.0, at.1, frame, &table)
            }
            _ => self.model().set_frame(at.0, at.1, frame),
        };
        self.commit(edit).map(|_| ())
    }

    pub(super) fn set_shape(&mut self, at: At, member: &str, value: &Value) -> Result<(), Fault> {
        let (slide, id) = at;
        let mut frame = self.shape(at)?.frame;
        let label = Phrase::new("Свойства фигуры", "Shape properties");
        match member {
            "left" => frame.x = emu(self.number(value)?),
            "top" => frame.y = emu(self.number(value)?),
            "width" | "height" => {
                let own = emu(self.number(value)?);
                if own < 0 {
                    return Err(Fault::ARGUMENT);
                }
                let is_wide = member == "width";
                let old = if is_wide { frame.width } else { frame.height };
                if self.is_locked(at)? && old > 0 {
                    let scale = own as f64 / old as f64;
                    let other = if is_wide {
                        &mut frame.height
                    } else {
                        &mut frame.width
                    };
                    *other = (*other as f64 * scale).round() as i64;
                }
                match is_wide {
                    true => frame.width = own,
                    false => frame.height = own,
                }
            }
            "rotation" => {
                let own = self.number(value)?.rem_euclid(TURN);
                frame.rotation = (own * DEGREE).round() as i64;
            }
            "lockaspectratio" => {
                let own = self.truth(value)?;
                self.locks.retain(|(known, _)| *known != at);
                self.locks.push((at, own));
                return Ok(());
            }
            "name" => {
                let own = self.text_of(value)?;
                let mut all = self.slide(slide)?.shapes.iter();
                if own.is_empty() || all.any(|known| known.id != id && known.name == own) {
                    return Err(self.unsupported(Phrase::new(
                        "имя фигуры пустое или уже занято",
                        "the shape name is empty or already taken",
                    )));
                }
                let edit = self
                    .model()
                    .change_shape(slide, id, label, |shape| shape.name = own);
                return self.commit(edit).map(|_| ());
            }
            "alternativetext" => {
                let own = self.text_of(value)?;
                let edit = self
                    .model()
                    .change_shape(slide, id, label, |shape| shape.description = own);
                return self.commit(edit).map(|_| ());
            }
            "autoshapetype" => {
                let own = geometry(value.whole()?).ok_or(Fault::ARGUMENT)?;
                if self.shape(at)?.kind != ShapeKind::Figure {
                    return Err(self.unsupported(Phrase::new(
                        "форму меняют только у фигуры",
                        "only a figure can change its shape",
                    )));
                }
                let edit = self
                    .model()
                    .change_shape(slide, id, label, |shape| shape.geometry = own);
                return self.commit(edit).map(|_| ());
            }
            "visible" => {
                return match self.truth(value)? {
                    true => Ok(()),
                    false => Err(self.unsupported(Phrase::new(
                        "фигуру нельзя скрыть, её можно удалить",
                        "a shape cannot be hidden, it can be deleted",
                    ))),
                };
            }
            _ => return Err(Fault::MEMBER.about(member)),
        }
        self.place(at, frame)
    }

    pub(super) fn of_placeholder(
        &mut self,
        at: At,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let own = self.shape(at)?;
        let holder = own.holder.as_ref().ok_or(Fault::OBJECT)?;
        match member {
            "" | "type" => Ok(Value::Long(holder_number(holder))),
            "name" => Ok(Value::from(own.name.as_str())),
            // Чем заполнен: для пустого и текстового — фигура.
            "containedtype" => {
                let own = Shape {
                    holder: None,
                    ..own.clone()
                };
                Ok(Value::Long(shape_type(&own)))
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_actions(
        &mut self,
        own: &Clicked,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::Long(2)),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                match needed(whole(&index)?)? {
                    1 => Ok(Thing::Action(own.clone()).value()),
                    2 => Err(self.unsupported(Phrase::new(
                        "действие при наведении макросу недоступно",
                        "mouse-over actions are not available to macros",
                    ))),
                    _ => Err(Fault::SUBSCRIPT),
                }
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    fn link(&self, own: &Clicked) -> Result<Option<Link>, Fault> {
        match own {
            Clicked::Shape(at) => Ok(self.shape(*at)?.link.clone()),
            Clicked::Text(home, extent) => {
                let (_, span) = self.span((*home, extent))?;
                let start = span.start();
                let line = &self.paragraphs(*home)?[start.paragraph];
                let mut at = 0;
                let run = line.runs.iter().find(|run| {
                    at += run.text.len();
                    start.offset < at
                });
                Ok(run.and_then(|run| run.link.clone()))
            }
        }
    }

    fn set_target(&mut self, own: &Clicked, link: Option<Link>) -> Result<(), Fault> {
        let edit = match (own, link) {
            (Clicked::Shape((slide, shape)), link) => {
                let label = Phrase::new("Гиперссылка", "Hyperlink");
                let change = |own: &mut Shape| own.link = link;
                self.model().change_shape(*slide, *shape, label, change)
            }
            (Clicked::Text(home, extent), Some(link)) => {
                let (place, span) = self.span((*home, extent))?;
                self.model().set_text_link(place, &span, &link)
            }
            (Clicked::Text(..), None) => {
                return Err(self.unsupported(Phrase::new(
                    "ссылку с текста снимают в окне программы",
                    "a text link is removed in the program window",
                )));
            }
        };
        self.commit(edit).map(|_| ())
    }

    pub(super) fn of_action(
        &mut self,
        own: &Clicked,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        match member {
            "hyperlink" => Ok(Thing::Link(own.clone()).value()),
            "" | "action" => Ok(Value::Long(match self.link(own)? {
                None => 0,
                Some(Link::Next) => 1,
                Some(Link::Previous) => 2,
                Some(Link::First) => 3,
                Some(Link::Last) => 4,
                Some(Link::End) => 6,
                Some(Link::Address(_) | Link::Slide(_)) => 7,
                Some(Link::Show(..)) => 10,
                Some(Link::Blocked) => -2,
            })),
            "run" | "actionverb" | "soundeffect" => Err(self.unsupported(Phrase::new(
                "запуск макросов и звуков по щелчку недоступен",
                "running macros and sounds on a click is not available",
            ))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_action(
        &mut self,
        own: &Clicked,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        if member != "action" {
            return self.of_action(own, member, &[]).map(|_| ());
        }
        let link = match value.whole()? {
            0 => None,
            1 => Some(Link::Next),
            2 => Some(Link::Previous),
            3 => Some(Link::First),
            4 => Some(Link::Last),
            6 => Some(Link::End),
            // Адрес зададут следующей строкой.
            7 => return Ok(()),
            _ => {
                return Err(self.unsupported(Phrase::new(
                    "запуск программ и макросов по щелчку недоступен",
                    "running programs and macros on a click is not available",
                )));
            }
        };
        self.set_target(own, link)
    }

    pub(super) fn of_link(
        &mut self,
        own: &Clicked,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        nothing(given)?;
        let link = self.link(own)?;
        match member {
            "" | "address" => Ok(Value::from(match &link {
                Some(Link::Address(own)) => own.as_str(),
                _ => "",
            })),
            // `номер,место,заголовок`, как пишет PowerPoint.
            "subaddress" => Ok(match link {
                Some(Link::Slide(id)) => {
                    let title = self.slide(id)?.title();
                    let at = self.model().index_of(id).map_or(0, |at| at + 1);
                    Value::from(format!("{},{at},{title}", id.0).as_str())
                }
                _ => Value::from(""),
            }),
            "type" => Ok(Value::Long(match own {
                Clicked::Shape(_) => 1,
                Clicked::Text(..) => 0,
            })),
            "delete" => {
                self.set_target(own, None)?;
                Ok(Value::Empty)
            }
            "follow" => Err(self.unsupported(Phrase::new(
                "макрос не открывает ссылки",
                "a macro does not open links",
            ))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn set_link(
        &mut self,
        own: &Clicked,
        member: &str,
        value: &Value,
    ) -> Result<(), Fault> {
        let text = self.text_of(value)?;
        match member {
            "" | "address" => {
                // Пустой адрес пишут перед `SubAddress`.
                let link = match (text.is_empty(), self.link(own)?) {
                    (true, Some(Link::Address(_))) => None,
                    (true, _) => return Ok(()),
                    (false, _) => Some(Link::Address(text)),
                };
                self.set_target(own, link)
            }
            "subaddress" => {
                let first = text.split(',').next().unwrap_or_default().trim();
                let id = first.parse().map(SlideId).map_err(|_| Fault::ARGUMENT)?;
                let known = self.model().index_of(id);
                known.map_err(|error| self.wrong(&error))?;
                self.set_target(own, Some(Link::Slide(id)))
            }
            "screentip" | "texttodisplay" => Err(self.unsupported(Phrase::new(
                "у ссылки меняется только адрес",
                "only the address of a link can be changed",
            ))),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figure_numbers_name_known_shapes() {
        let known = ro_slides::shapes::preset_names();
        for (number, name) in FIGURES {
            assert!(known.contains(&name), "{number} {name}");
        }
        assert!(geometry(5).is_some());
        assert!(geometry(9_999).is_none());
    }
}
