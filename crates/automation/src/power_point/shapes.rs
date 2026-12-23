//! Наборы фигур слайда и создание новых.

use std::rc::Rc;

use ro_basic::value::Value;
use ro_basic::{Fault, Given};
use ro_i18n::Phrase;
use ro_slides::shapes::Geometry;
use ro_slides::{Clip, Edge, EditError, Frame, Selection, Shape, ShapeId, ShapeKind, SlideId};

use super::shape::geometry;
use super::thing::Thing;
use super::{Clipping, PowerPoint, emu, state};
use crate::given::{arranged, given as present, needed, nothing, place, whole};

const FILES: Phrase = Phrase::new(
    "макрос не читает файлы и не создаёт диаграммы. Добавьте объект через окно",
    "a macro does not read files or create charts. Add the object from the window",
);

/// Прямоугольник из четырёх аргументов в пунктах.
fn framed([left, top, width, height]: [f64; 4]) -> Result<Frame, Fault> {
    if width < 0.0 || height < 0.0 {
        return Err(Fault::ARGUMENT);
    }
    Ok(Frame::new(emu(left), emu(top), emu(width), emu(height)))
}

impl PowerPoint {
    /// Имя вида «Rectangle 5»: коду привычны имена PowerPoint.
    fn free_name(&self, slide: SlideId, kind: &str) -> Result<String, Fault> {
        let number = self
            .slide(slide)?
            .free_id(ro_session::Lane::HOST)
            .0
            .saturating_sub(1);
        Ok(format!("{kind} {number}"))
    }

    fn added(&mut self, slide: SlideId, shape: Shape) -> Result<Value, Fault> {
        let edit = self.model().add_shape(slide, shape);
        let own = self.commit(edit)?.shape.ok_or(Fault::OBJECT)?;
        Ok(Thing::Shape((slide, own)).value())
    }

    fn numbers<const N: usize>(&self, given: [&Value; N]) -> Result<[f64; N], Fault> {
        let mut output = [0.0; N];
        for (slot, own) in output.iter_mut().zip(given) {
            *slot = self.number(needed(present(own))?)?;
        }
        Ok(output)
    }

    /// Фигура из набора по номеру с единицы или имени.
    fn shape_at(&self, slide: SlideId, all: &[ShapeId], index: &Value) -> Result<ShapeId, Fault> {
        if let Value::Text(name) = index {
            let shapes = self.slide(slide)?.shapes.iter();
            let mut shapes = shapes.filter(|own| all.contains(&own.id));
            let own = shapes.find(|own| own.name.to_lowercase() == name.to_lowercase());
            let own = own.ok_or_else(|| {
                self.unsupported(Phrase::new(
                    "на слайде нет фигуры с таким именем",
                    "the slide has no shape with this name",
                ))
            })?;
            return Ok(own.id);
        }
        Ok(all[place(index, all.len())?])
    }

    /// Заполнители в порядке PowerPoint: заголовок первым.
    fn holders(&self, slide: SlideId) -> Result<Vec<ShapeId>, Fault> {
        let own = self.slide(slide)?;
        let title = own.title_shape().map(|own| own.id);
        let rest = own.shapes.iter().filter(|own| own.holder.is_some());
        let rest = rest.map(|own| own.id).filter(|own| Some(*own) != title);
        Ok(title.into_iter().chain(rest).collect())
    }

    pub(super) fn of_placeholders(
        &mut self,
        slide: SlideId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let all = self.holders(slide)?;
        match member {
            "count" => Ok(Value::count(all.len())),
            "" | "item" | "findbyname" => {
                let name = if member == "findbyname" {
                    "name"
                } else {
                    "index"
                };
                let [index] = arranged(given, [name])?;
                let own = self.shape_at(slide, &all, needed(present(&index))?)?;
                Ok(Thing::Shape((slide, own)).value())
            }
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    pub(super) fn of_shapes(
        &mut self,
        slide: SlideId,
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        let own = self.slide(slide)?;
        let all: Vec<ShapeId> = own.shapes.iter().map(|own| own.id).collect();
        match member {
            "count" => Ok(Value::count(all.len())),
            "" | "item" => {
                let [index] = arranged(given, ["index"])?;
                let own = self.shape_at(slide, &all, needed(present(&index))?)?;
                Ok(Thing::Shape((slide, own)).value())
            }
            "parent" => Ok(Thing::Slide(slide).value()),
            "hastitle" => Ok(state(Some(own.title_shape().is_some()))),
            "title" => {
                let title = own.title_shape().map(|own| own.id);
                let title = title.ok_or_else(|| {
                    self.unsupported(Phrase::new(
                        "на слайде нет заголовка. Проверьте HasTitle",
                        "the slide has no title. Check HasTitle first",
                    ))
                })?;
                Ok(Thing::Shape((slide, title)).value())
            }
            "placeholders" => match given.is_empty() {
                true => Ok(Thing::Placeholders(slide).value()),
                false => self.of_placeholders(slide, "item", given),
            },
            "range" => {
                let [index] = arranged(given, ["index"])?;
                let chosen: Rc<[ShapeId]> = match present(&index) {
                    None => all.into(),
                    Some(Value::Array(own)) => {
                        let own = own.items().iter();
                        own.map(|own| self.shape_at(slide, &all, own))
                            .collect::<Result<_, _>>()?
                    }
                    Some(own) => [self.shape_at(slide, &all, own)?].into(),
                };
                Ok(Thing::ShapeRange(slide, chosen).value())
            }
            "selectall" => {
                nothing(given)?;
                self.chosen = Selection::many(slide, all);
                Ok(Value::Empty)
            }
            "paste" => {
                nothing(given)?;
                self.paste_shapes(slide)
            }
            "addshape" => {
                let [kind, left, top, width, height] =
                    arranged(given, ["type", "left", "top", "width", "height"])?;
                let kind = needed(whole(&kind)?)?;
                let own = geometry(kind).ok_or_else(|| {
                    self.unsupported(Phrase::new("такой фигуры нет", "there is no such shape"))
                })?;
                let frame = framed(self.numbers([&left, &top, &width, &height])?)?;
                let name = match kind {
                    1 => "Rectangle",
                    5 => "Rounded Rectangle",
                    9 => "Oval",
                    _ => "Shape",
                };
                let name = self.free_name(slide, name)?;
                self.added(slide, Shape::figure(own, &name, frame))
            }
            "addtextbox" | "addlabel" => {
                let [flow, left, top, width, height] =
                    arranged(given, ["orientation", "left", "top", "width", "height"])?;
                let frame = framed(self.numbers([&left, &top, &width, &height])?)?;
                let name = self.free_name(slide, "TextBox")?;
                let mut shape = Shape::text_box(&name, frame, "");
                shape.body.flow = match needed(whole(&flow)?)? {
                    1 => None,
                    2 => Some(ro_slides::Flow::Up),
                    3 | 5 => Some(ro_slides::Flow::Down),
                    _ => return Err(Fault::ARGUMENT),
                };
                self.added(slide, shape)
            }
            "addline" => {
                let own = arranged(given, ["beginx", "beginy", "endx", "endy"])?;
                self.line_between(slide, own, "straightConnector1")
            }
            "addconnector" => {
                let [kind, own @ ..] =
                    arranged(given, ["type", "beginx", "beginy", "endx", "endy"])?;
                let kind = match needed(whole(&kind)?)? {
                    1 => "straightConnector1",
                    2 => "bentConnector3",
                    3 => "curvedConnector3",
                    _ => return Err(Fault::ARGUMENT),
                };
                self.line_between(slide, own, kind)
            }
            "addtable" => {
                let [rows, columns, left, top, width, height] = arranged(
                    given,
                    ["numrows", "numcolumns", "left", "top", "width", "height"],
                )?;
                let count = |value: &Value| {
                    let own = usize::try_from(needed(whole(value)?)?).ok();
                    own.filter(|own| (1..=75).contains(own))
                        .ok_or(Fault::ARGUMENT)
                };
                let (rows, columns) = (count(&rows)?, count(&columns)?);
                let model = self.model();
                let mut frame = model.middle(model.width * 8 / 10, rows as i64 * emu(29.2));
                for (slot, own) in [
                    (&mut frame.x, &left),
                    (&mut frame.y, &top),
                    (&mut frame.width, &width),
                    (&mut frame.height, &height),
                ] {
                    if let Some(own) = present(own) {
                        *slot = emu(self.number(own)?);
                    }
                }
                if frame.width <= 0 || frame.height <= 0 {
                    return Err(Fault::ARGUMENT);
                }
                let style = model.table_style.clone();
                let name = self.free_name(slide, "Table")?;
                self.added(slide, Shape::new_table(&name, rows, columns, frame, &style))
            }
            "addtitle" => Err(self.unsupported(Phrase::new(
                "удалённый заголовок возвращает повторный выбор макета",
                "choose the layout again to restore a deleted title",
            ))),
            "addpicture" | "addpicture2" | "addmediaobject" | "addmediaobject2"
            | "addoleobject" | "addchart" | "addchart2" | "addsmartart" | "addtexteffect"
            | "addcallout" | "addcurve" | "addpolyline" | "buildfreeform" | "addplaceholder"
            | "pastespecial" => Err(self.unsupported(FILES)),
            _ => Err(Fault::MEMBER.about(member)),
        }
    }

    /// Линия между двумя точками. Направление хранится отражением рамки.
    fn line_between(
        &mut self,
        slide: SlideId,
        given: [Value; 4],
        kind: &str,
    ) -> Result<Value, Fault> {
        let [x, y, to_x, to_y] = self.numbers(given.each_ref())?.map(emu);
        let mut frame = Frame::new(x.min(to_x), y.min(to_y), (x - to_x).abs(), (y - to_y).abs());
        frame.flips = (x > to_x, y > to_y);
        let name = self.free_name(slide, "Straight Connector")?;
        self.added(slide, Shape::figure(Geometry::preset(kind), &name, frame))
    }

    fn clip_of(&self, slide: SlideId, all: &[ShapeId]) -> Option<Clip> {
        let chosen = Selection::many(slide, all.to_vec());
        // Части своего файла копия найдёт сама.
        self.model().clip(&chosen, &|_| None)
    }

    fn paste_shapes(&mut self, slide: SlideId) -> Result<Value, Fault> {
        let edit = match &self.clip {
            Some(Clipping::Objects(own)) if !own.is_slides() => {
                self.model().paste_clip(Some(slide), own, true)
            }
            Some(Clipping::Text(own)) => {
                let model = self.model();
                let frame = model.middle(model.width / 2, emu(29.0));
                let name = self.free_name(slide, "TextBox")?;
                let own = own.replace('\r', "\n");
                model.add_shape(slide, Shape::text_box(&name, frame, &own))
            }
            _ => {
                return Err(self.unsupported(Phrase::new(
                    "макрос ещё не скопировал фигуры. Общий буфер обмена ему недоступен",
                    "the macro has not copied any shapes yet. The system clipboard is not available to it",
                )));
            }
        };
        let own = self.commit(edit)?.all();
        Ok(Thing::ShapeRange(slide, own.into()).value())
    }

    pub(super) fn of_shape_range(
        &mut self,
        (slide, all): (SlideId, &Rc<[ShapeId]>),
        member: &str,
        given: &[Given],
    ) -> Result<Value, Fault> {
        match member {
            "count" => Ok(Value::count(all.len())),
            "item" => {
                let [index] = arranged(given, ["index"])?;
                let own = self.shape_at(slide, all, needed(present(&index))?)?;
                Ok(Thing::Shape((slide, own)).value())
            }
            "" if !given.is_empty() => self.of_shape_range((slide, all), "item", given),
            "delete" => {
                nothing(given)?;
                let edit = self.model().remove_shapes(slide, all);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            "copy" | "cut" => {
                nothing(given)?;
                let clip = self.clip_of(slide, all).ok_or(Fault::OBJECT)?;
                self.clip = Some(Clipping::Objects(Box::new(clip)));
                match member {
                    "cut" => self.of_shape_range((slide, all), "delete", &[]),
                    _ => Ok(Value::Empty),
                }
            }
            "duplicate" => {
                nothing(given)?;
                let own = self.slide(slide)?.shapes.iter();
                let own: Vec<Shape> = own.filter(|own| all.contains(&own.id)).cloned().collect();
                let edit = self.model().paste_shapes(slide, &own);
                let own = self.commit(edit)?.all();
                Ok(Thing::ShapeRange(slide, own.into()).value())
            }
            "select" => {
                self.chosen = Selection::many(slide, all.to_vec());
                Ok(Value::Empty)
            }
            "group" => {
                nothing(given)?;
                if all.len() < 2 {
                    return Err(self.unsupported(Phrase::new(
                        "в группе должно быть не меньше двух фигур",
                        "a group needs at least two shapes",
                    )));
                }
                let name = self.free_name(slide, "Group")?;
                let edit = self.model().group_shapes(slide, all, &name);
                let own = self.commit(edit)?.shape.ok_or(Fault::OBJECT)?;
                Ok(Thing::Shape((slide, own)).value())
            }
            "ungroup" => {
                nothing(given)?;
                let mut output = Vec::new();
                for own in all.iter() {
                    if self.shape((slide, *own))?.kind != ShapeKind::Group {
                        let error = EditError::NoLook(self.shape((slide, *own))?.name.clone());
                        return Err(self.wrong(&error));
                    }
                    let edit = self.model().ungroup_shape(slide, *own);
                    output.extend(self.commit(edit)?.all());
                }
                Ok(Thing::ShapeRange(slide, output.into()).value())
            }
            "align" => {
                let [side, relative] = arranged(given, ["aligncmd", "relativeto"])?;
                let edge = match needed(whole(&side)?)? {
                    0 => Edge::Left,
                    1 => Edge::Center,
                    2 => Edge::Right,
                    3 => Edge::Top,
                    4 => Edge::Middle,
                    5 => Edge::Bottom,
                    _ => return Err(Fault::ARGUMENT),
                };
                // Относительно слайда каждая фигура встаёт сама по себе.
                let by_slide = self.truth(needed(present(&relative))?)?;
                let groups: Vec<&[ShapeId]> = match by_slide {
                    true => all.chunks(1).collect(),
                    false => vec![all],
                };
                for own in groups {
                    if !by_slide && own.len() < 2 {
                        continue;
                    }
                    let edit = self.model().align_shapes(slide, own, edge);
                    self.commit(edit)?;
                }
                Ok(Value::Empty)
            }
            "distribute" => {
                let [side, relative] = arranged(given, ["distributecmd", "relativeto"])?;
                if self.truth(needed(present(&relative))?)? {
                    return Err(self.unsupported(Phrase::new(
                        "распределение по слайду недоступно, только между крайними фигурами",
                        "shapes are distributed between the outer ones, not across the slide",
                    )));
                }
                let is_horizontal = match needed(whole(&side)?)? {
                    0 => true,
                    1 => false,
                    _ => return Err(Fault::ARGUMENT),
                };
                let edit = self.model().distribute_shapes(slide, all, is_horizontal);
                self.commit(edit)?;
                Ok(Value::Empty)
            }
            // Методы без ответа выполняются для каждой фигуры набора.
            "incrementleft" | "incrementtop" | "incrementrotation" | "scalewidth"
            | "scaleheight" | "flip" | "zorder" => {
                for own in all.iter() {
                    self.of_shape((slide, *own), member, given)?;
                }
                Ok(Value::Empty)
            }
            _ => match **all {
                [own] => self.of_shape((slide, own), member, given),
                _ => Err(self.unsupported(Phrase::new(
                    "это свойство есть только у одной фигуры",
                    "only a single shape has this property",
                ))),
            },
        }
    }
}
