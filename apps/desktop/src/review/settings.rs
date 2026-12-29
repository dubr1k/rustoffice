//! Один автор новых исправлений, примечаний и пометок в профиле.
use egui::{Context, Frame, Id, Key, Modal};
use ro_comments::Signature;

pub(crate) struct Settings {
    name: String,
    focus: bool,
}

impl Settings {
    pub fn new(author: &str) -> Self {
        Self {
            name: author.to_owned(),
            focus: true,
        }
    }
}

impl crate::App {
    pub(crate) fn show_review_settings(&mut self, ctx: &Context) {
        let Some(settings) = &mut self.review_settings else {
            return;
        };
        let l = self.window.language;
        let mut save = false;
        let description = l.pick(
                    "Имя будет видно получателям в новых исправлениях, примечаниях и пометках PDF. Если оставить поле пустым, подписью будет RustOffice.",
                    "Recipients will see this name on new tracked changes, comments and PDF annotations. Leave it blank to sign as RustOffice.");
        let modal = Modal::new(Id::unique("review-settings"))
            .frame(Frame::popup(&ctx.global_style()).inner_margin(18.))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 60.).clamp(170., 380.));
                ui.spacing_mut().item_spacing.y = 9.;
                ui.heading(l.pick("Настройки рецензирования", "Review settings"));
                let author = l.pick("Имя автора", "Author name");
                ui.label(author);
                let field = ui
                    .add(
                        ro_view_kit::singleline(&mut settings.name)
                            .desired_width(f32::INFINITY)
                            .hint_text("RustOffice")
                            .char_limit(128),
                    )
                    .accessible_name(author);
                if std::mem::take(&mut settings.focus) {
                    field.request_focus();
                }
                save = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.weak(description);
                ui.horizontal(|ui| {
                    save |= ui.button(l.pick("Сохранить", "Save")).clicked();
                    ui.button(l.pick("Отмена", "Cancel")).clicked()
                })
                .inner
            });
        if save {
            let name = settings.name.trim();
            self.shared.settings.author = if name.is_empty() {
                String::new()
            } else {
                Signature::new(name, String::new()).author
            };
        }
        if save || modal.inner || modal.should_close() {
            self.review_settings = None;
            self.wants_focus = true;
            ctx.request_repaint();
        }
    }
}
