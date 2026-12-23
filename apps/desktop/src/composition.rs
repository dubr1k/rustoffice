//! Кандидат системного ввода принадлежит одной ревизии одной вкладки.

use egui::{Context, Event, Id, ImeEvent};
use ro_shell::{TabId, Target};

#[derive(Default)]
pub(super) struct Composition {
    owner: Option<(Target, Option<Id>)>,
    interrupted: bool,
}

impl Composition {
    /// Команды смены документа уже выполнены. Не отдаём отложенное
    /// подтверждение IME новому редактору, даже если он получил фокус.
    pub fn route(&mut self, ctx: &Context, target: Option<Target>) -> Option<TabId> {
        let mut cancelled = None;
        let focus = ctx.memory(|memory| memory.focused());
        ctx.input_mut(|input| {
            if let Some((owner, field)) = self.owner
                && (Some(owner) != target || focus != field || !input.focused)
            {
                self.interrupted = true;
                self.owner = None;
                cancelled = Some(owner.tab);
            }
            input.events.retain(|event| {
                match event {
                    Event::Ime(ImeEvent::Preedit { text, .. }) if !text.is_empty() => {
                        self.owner = target.map(|owner| (owner, focus));
                        self.interrupted = false;
                    }
                    // AppKit может разделить очистку кандидата и Commit
                    // границей кадра. До подтверждения помним получателя,
                    // даже если текст кандидата уже исчез с экрана.
                    Event::Ime(ImeEvent::Preedit { .. }) => return !self.interrupted,
                    Event::Ime(ImeEvent::Commit(_)) => {
                        self.owner = None;
                        return !std::mem::take(&mut self.interrupted);
                    }
                    Event::Text(_) => {
                        self.owner = None;
                        self.interrupted = false;
                    }
                    _ => {}
                }
                true
            });
        });
        cancelled
    }
}
