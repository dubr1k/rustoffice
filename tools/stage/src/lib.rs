//! Окно без экрана. Тест передаёт клавиши и указатель, вид рисует кадр в
//! память, и проверяется получившийся документ.

use egui::epaint::TextShape;
use egui::{
    Context, Event, FullOutput, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Ui, pos2, vec2,
};

pub struct Stage {
    pub ctx: Context,
    size: egui::Vec2,
    time: f64,
    last: Option<FullOutput>,
    /// Пользователь просит закрыть окно. Действует на один кадр.
    pub is_closing: bool,
    /// Размер монитора и место окна на нём, как их сообщает система.
    pub monitor: Option<(egui::Vec2, Rect)>,
}

impl Stage {
    /// Удаление слова в редакторе использует Option на Mac и Ctrl на других ОС.
    pub fn delete_word(&self) -> Vec<Event> {
        let modifiers = if self.ctx.os().is_mac() {
            Modifiers::ALT
        } else {
            Modifiers::CTRL
        };
        key(Key::Backspace, modifiers)
    }

    pub fn new(width: f32, height: f32) -> Self {
        Self {
            ctx: Context::default(),
            size: vec2(width, height),
            time: 0.0,
            last: None,
            is_closing: false,
            monitor: None,
        }
    }

    /// Один кадр с событиями.
    pub fn frame(&mut self, mut events: Vec<Event>, content: impl FnMut(&mut Ui)) {
        self.time += 0.1;
        let modifiers = events.iter().rev().find_map(|event| match event {
            Event::Key { modifiers, .. } | Event::PointerButton { modifiers, .. } => {
                Some(*modifiers)
            }
            _ => None,
        });
        events.insert(0, Event::ModifiersChanged(modifiers.unwrap_or_default()));
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            focused: true,
            events,
            ..RawInput::default()
        };
        if let Some((size, place)) = self.monitor {
            let window = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            window.monitor_size = Some(size);
            window.outer_rect = Some(place);
        }
        if std::mem::take(&mut self.is_closing) {
            let window = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            window.events.push(egui::ViewportEvent::Close);
        }
        let mut output = self.ctx.run_ui(input, content);
        // Растры никуда не выводятся.
        output.textures_delta.clear();
        self.last = Some(output);
    }

    /// Просьбы к окну из последнего кадра: закрыть, развернуть, переименовать.
    pub fn commands(&self) -> Vec<egui::ViewportCommand> {
        let outputs = self
            .last
            .iter()
            .flat_map(|last| last.viewport_output.values());
        outputs.flat_map(|output| output.commands.clone()).collect()
    }

    /// Дерево и фокус последнего кадра после вызова `ctx.enable_accesskit()`.
    pub fn accessibility(&self) -> Option<&egui::accesskit::TreeUpdate> {
        self.last
            .as_ref()?
            .platform_output
            .accesskit_update
            .as_ref()
    }

    /// Текст, отправленный в буфер обмена в последнем кадре.
    pub fn copied(&self) -> Option<String> {
        let commands = &self.last.as_ref()?.platform_output.commands;
        commands.iter().find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
    }

    /// Весь текст, нарисованный в последнем кадре.
    pub fn text(&self) -> String {
        let mut output = String::new();
        let shapes = self.last.iter().flat_map(|last| &last.shapes);
        for shape in shapes {
            collect(&shape.shape, &mut output);
        }
        output
    }

    /// Изображения, нарисованные сеткой в последнем кадре: текстура и место.
    pub fn pictures(&self) -> Vec<(egui::TextureId, Rect)> {
        let shapes = self.last.iter().flat_map(|last| &last.shapes);
        let meshes = shapes.filter_map(|shape| match &shape.shape {
            egui::Shape::Mesh(mesh) => Some((mesh.texture_id, mesh.calc_bounds())),
            _ => None,
        });
        meshes.collect()
    }

    /// Видимые изображения `egui::Image` без поворота рисуются текстурой прямоугольника.
    pub fn image_rects(&self) -> impl Iterator<Item = (egui::TextureId, Rect)> + '_ {
        self.last
            .iter()
            .flat_map(|last| &last.shapes)
            .filter_map(|shape| {
                let egui::Shape::Rect(rect) = &shape.shape else {
                    return None;
                };
                let texture = rect.brush.as_ref()?.fill_texture_id;
                shape
                    .clip_rect
                    .intersects(rect.rect)
                    .then_some((texture, rect.rect))
            })
    }

    /// Прямоугольник первой надписи с таким текстом.
    pub fn find(&self, text: &str) -> Option<Rect> {
        self.text_shape(text).map(TextShape::visual_bounding_rect)
    }

    /// Разметка первой надписи с таким текстом, включая шрифт и признак сокращения.
    pub fn text_shape(&self, text: &str) -> Option<&TextShape> {
        let shapes = self.last.iter().flat_map(|last| &last.shapes);
        shapes.filter_map(|shape| locate(&shape.shape, text)).next()
    }
}

fn collect(shape: &egui::Shape, output: &mut String) {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, output)),
        egui::Shape::Text(text) => {
            output.push_str(text.galley.text());
            output.push('\n');
        }
        _ => {}
    }
}

fn locate<'a>(shape: &'a egui::Shape, wanted: &str) -> Option<&'a TextShape> {
    match shape {
        egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| locate(shape, wanted)),
        egui::Shape::Text(text) if text.galley.text() == wanted => Some(text),
        _ => None,
    }
}

pub fn text(value: &str) -> Vec<Event> {
    vec![Event::Text(value.to_owned())]
}

pub fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
    vec![Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }]
}

/// Нажатие и отпускание основной кнопки.
pub fn click(x: f32, y: f32) -> Vec<Event> {
    click_with(x, y, Modifiers::NONE)
}

pub fn click_with(x: f32, y: f32, modifiers: Modifiers) -> Vec<Event> {
    let mut events = vec![Event::PointerMoved(pos2(x, y))];
    events.push(button(x, y, true, modifiers));
    events.push(button(x, y, false, modifiers));
    events
}

pub fn press(x: f32, y: f32) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos2(x, y)),
        button(x, y, true, Modifiers::NONE),
    ]
}

pub fn drag(x: f32, y: f32) -> Vec<Event> {
    vec![Event::PointerMoved(pos2(x, y))]
}

pub fn release(x: f32, y: f32) -> Vec<Event> {
    vec![button(x, y, false, Modifiers::NONE)]
}

fn button(x: f32, y: f32, pressed: bool, modifiers: Modifiers) -> Event {
    Event::PointerButton {
        pos: pos2(x, y),
        button: PointerButton::Primary,
        pressed,
        modifiers,
    }
}
