//! Окно отладки: код, вызовы и значения остановленного макроса.

use std::sync::Arc;

use egui::{
    CollapsingHeader, Color32, Context, Id, Key, Label, Modal, Modifiers, Panel as Side, RichText,
    ScrollArea, Ui, vec2,
};
use ro_automation::{Call, Paused, Watched};
use ro_code_view::{CodeView, Marks};
use ro_i18n::{Language, Localize, tr};
use ro_macros::Project;
use ro_view_kit::Kit;

use super::desk::{Go, Reply};
use super::grammar::{GRAMMAR, spelling};
use super::windows::Choice;

/// Что показывает окно между кадрами.
#[derive(Default)]
pub(super) struct Debugger {
    view: CodeView,
    /// Остановка, которую уже показали: новая сама прокручивает код.
    seen: Option<Arc<Paused>>,
    /// Выбранный вызов, ноль — последний.
    call: usize,
    /// Имена в том виде, в каком они стоят в коде.
    names: std::collections::HashMap<String, String>,
}

/// Что нужно окну кроме самой остановки.
pub(super) struct Scene<'a> {
    pub name: &'a str,
    pub project: &'a Project,
    /// Точки останова выбранного модуля.
    pub stops: &'a dyn Fn(&str) -> Vec<usize>,
    pub printed: &'a [String],
}

/// Что решил пользователь.
pub(super) enum Deed {
    Choose(Choice),
    /// Поставить или убрать точку: модуль и строка.
    Mark(String, usize),
}

const BUTTONS: [(Go, &str, &str, &str); 4] = [
    (Go::Run, "Продолжить", "Continue", "F5"),
    (Go::Into, "Шаг внутрь", "Step into", "F8"),
    (Go::Over, "Шаг через", "Step over", "Shift+F8"),
    (Go::Out, "Шаг наружу", "Step out", "Ctrl+Shift+F8"),
];

fn keys(ui: &Ui) -> Option<Go> {
    ui.input_mut(|input| {
        // Сочетание длиннее проверяется раньше: короткое подошло бы и к нему.
        if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::F8) {
            return Some(Go::Out);
        }
        if input.consume_key(Modifiers::SHIFT, Key::F8) {
            return Some(Go::Over);
        }
        if input.consume_key(Modifiers::NONE, Key::F8) {
            return Some(Go::Into);
        }
        let is_run = input.consume_key(Modifiers::NONE, Key::F5);
        is_run.then_some(Go::Run)
    })
}

impl Debugger {
    pub fn show(
        &mut self,
        ctx: &Context,
        kit: &Kit,
        paused: &Arc<Paused>,
        scene: &Scene<'_>,
    ) -> Option<Deed> {
        if !self
            .seen
            .as_ref()
            .is_some_and(|own| Arc::ptr_eq(own, paused))
        {
            self.names = spelling(scene.project);
            self.seen = Some(Arc::clone(paused));
            self.open(paused, 0);
        }
        let size = ctx.content_rect().size() * vec2(0.86, 0.84);
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(14.0);
        let modal = Modal::new(Id::unique("macro-debug"))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(60));
        let shown = modal.show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_height(size.y);
            self.body(ui, kit, paused, scene)
        });
        shown.inner
    }

    fn open(&mut self, paused: &Paused, call: usize) {
        self.call = call;
        if let Some(own) = paused.calls.get(call) {
            self.view.reveal(own.place.line);
        }
    }

    fn body(&mut self, ui: &mut Ui, kit: &Kit, paused: &Paused, scene: &Scene<'_>) -> Option<Deed> {
        let language = kit.language;
        let name = scene.name;
        ui.label(RichText::new(tr!(language, "Макрос {name}", "Macro {name}")).weak());
        ui.horizontal_wrapped(|ui| {
            let title = match &paused.fault {
                Some(own) => RichText::new(own.localize(language)).color(kit.colors.error),
                None => RichText::new(place(paused.calls.first(), language)),
            };
            ui.label(title.size(16.0).strong());
        });
        let mut go = keys(ui);
        let mut is_stopped = false;
        ui.horizontal(|ui| {
            for (own, russian, english, keys) in BUTTONS {
                let button = ui.button(language.pick(russian, english));
                if button.on_hover_text(keys).clicked() {
                    go = Some(own);
                }
            }
            ui.separator();
            is_stopped = ui.button(language.pick("Остановить", "Stop")).clicked();
        });
        ui.separator();
        self.values(ui, language, paused);
        if !scene.printed.is_empty() {
            printed(ui, scene.printed);
        }
        let mark = egui::CentralPanel::no_frame()
            .show(ui, |ui| self.code(ui, kit, paused, scene))
            .inner;
        if is_stopped {
            return Some(Deed::Choose(Choice::Stop));
        }
        let go = go.map(|own| Deed::Choose(Choice::Reply(Reply::Go(own))));
        go.or(mark)
    }

    /// Код выбранного вызова. Менять его во время работы нельзя.
    fn code(&mut self, ui: &mut Ui, kit: &Kit, paused: &Paused, scene: &Scene<'_>) -> Option<Deed> {
        let call = paused.calls.get(self.call)?;
        let module = scene.project.module(&call.place.module)?;
        let stops = (scene.stops)(&module.name);
        let marks = Marks {
            wrong: None,
            stops: &stops,
            current: Some(call.place.line),
        };
        let id = Id::unique(("macro-debug-code", &module.name));
        let shown = self.view.show(ui, kit, id, &module.code, &GRAMMAR, &marks);
        let is_marked = shown.response.has_focus()
            && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::F9));
        let line = shown.margin.or(self.view.line().filter(|_| is_marked));
        line.map(|line| Deed::Mark(module.name.clone(), line))
    }

    fn values(&mut self, ui: &mut Ui, language: Language, paused: &Paused) {
        let side = Side::right("macro-debug-values")
            .resizable(true)
            .default_size(ui.available_width() * 0.36)
            .size_range(180.0..=ui.available_width() * 0.6)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                left: 10,
                ..Default::default()
            }));
        side.show(ui, |ui| {
            let area = ScrollArea::both().auto_shrink([false, false]);
            area.show(ui, |ui| {
                ui.label(RichText::new(language.pick("Вызовы", "Calls")).strong());
                let mut wanted = None;
                for (number, call) in paused.calls.iter().enumerate() {
                    let text = place(Some(call), language);
                    if ui.selectable_label(number == self.call, text).clicked() {
                        wanted = Some(number);
                    }
                }
                if let Some(number) = wanted {
                    self.open(paused, number);
                }
                let Some(call) = paused.calls.get(self.call) else {
                    return;
                };
                let module = &call.place.module;
                let own = language.pick("Переменные процедуры", "Procedure variables");
                let shared = tr!(
                    language,
                    "Переменные модуля {module}",
                    "Variables of module {module}"
                );
                for (title, list) in [(own, &call.variables), (&*shared, &call.shared)] {
                    if list.is_empty() {
                        continue;
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new(title).strong());
                    for (number, own) in list.iter().enumerate() {
                        self.value(ui, Id::unique((title, number)), own);
                    }
                }
            });
        });
    }

    /// Значение одной строкой, а если у него есть части — деревом.
    fn value(&self, ui: &mut Ui, id: Id, own: &Watched) {
        let name = self.names.get(&own.name).unwrap_or(&own.name);
        let kind = match own.kind.rsplit_once('/') {
            Some((start, end)) => format!("{start}/{}", self.names.get(end).map_or(end, |own| own)),
            None => self.names.get(&own.kind).unwrap_or(&own.kind).clone(),
        };
        let value = match own.value.is_empty() {
            true => String::new(),
            false => format!(" = {}", own.value.replace('\n', "↵")),
        };
        let text = RichText::new(format!("{name}{value}")).monospace();
        if own.parts.is_empty() {
            ui.add(Label::new(text).extend()).on_hover_text(kind);
            return;
        }
        let header = CollapsingHeader::new(text).id_salt(id);
        let shown = header.show(ui, |ui| {
            for (number, part) in own.parts.iter().enumerate() {
                self.value(ui, id.with(number), part);
            }
        });
        shown.header_response.on_hover_text(kind);
    }
}

fn place(call: Option<&Call>, language: Language) -> String {
    let Some(call) = call else {
        return language.pick("Остановлен", "Paused").to_owned();
    };
    let own = &call.place;
    let (module, procedure, line) = (&own.module, &own.procedure, own.line);
    tr!(
        language,
        "{module}.{procedure}, строка {line}",
        "{module}.{procedure}, line {line}"
    )
}

/// Последние строки `Debug.Print`.
fn printed(ui: &mut Ui, lines: &[String]) {
    let below = Side::bottom("macro-debug-output")
        .resizable(true)
        .default_size(90.0)
        .frame(egui::Frame::NONE);
    below.show(ui, |ui| {
        let area = ScrollArea::both()
            .auto_shrink([false, false])
            .stick_to_bottom(true);
        let row = ui.text_style_height(&egui::TextStyle::Monospace);
        area.show_rows(ui, row, lines.len(), |ui, range| {
            for line in &lines[range] {
                ui.add(Label::new(RichText::new(line).monospace()).extend());
            }
        });
    });
}
