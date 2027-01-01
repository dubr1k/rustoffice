//! Клавиши панели и пошаговой формы. Вставка не выполняет команды.
use super::{Dashboard, Item, Page};
use ratatui::crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};

impl Dashboard<'_> {
    fn menu_key(&mut self, code: KeyCode) -> bool {
        let len = self.items().len();
        if matches!(
            code,
            KeyCode::Up
                | KeyCode::Down
                | KeyCode::Tab
                | KeyCode::BackTab
                | KeyCode::Char('j' | 'k')
        ) {
            self.notice = None;
        }
        match code {
            KeyCode::Esc | KeyCode::Char('q' | 'Q') => return true,
            KeyCode::Up | KeyCode::BackTab | KeyCode::Char('k') => {
                self.selection = (self.selection + len - 1) % len
            }
            KeyCode::Down | KeyCode::Tab | KeyCode::Char('j') => {
                self.selection = (self.selection + 1) % len
            }
            KeyCode::Enter => self.begin(self.items()[self.selection]),
            KeyCode::Char('r' | 'R') => self.refresh(),
            KeyCode::Char('l' | 'L') => {
                self.lang.toggle();
                self.notice = None;
            }
            KeyCode::Char(n @ '1'..='7') => {
                let index = n as usize - '1' as usize;
                if let Some(item) = self.items().get(index) {
                    self.selection = index;
                    self.begin(*item);
                }
            }
            _ => (),
        }
        false
    }

    /// true завершает диалог. Клавиши подтверждения не наследуются из вставки.
    pub(super) fn event(&mut self, event: Event) -> bool {
        let l = self.lang;
        let bad_input = l.pick(
            "Введите только адрес. Не вставляйте ключ.",
            "Enter an address only. Do not paste a key.",
        );
        if let Event::Paste(value) = event {
            if let Page::Addresses(form) = &mut self.page
                && form.preview.is_none()
            {
                self.notice = (!form.active().insert(value.trim())).then_some((false, bad_input));
            }
            return false;
        }
        let Event::Key(key) = event else { return false };
        if key.kind == KeyEventKind::Release {
            return false;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c' | 'd'))
        {
            return true;
        }
        if matches!(self.page, Page::Secret(_)) {
            self.page = Page::Home;
            return false;
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            && !matches!(self.page, Page::Addresses(_))
        {
            return false;
        }
        if key.code == KeyCode::F(2) {
            self.lang.toggle();
            self.notice = None;
            return false;
        }
        match &mut self.page {
            Page::Home => return self.menu_key(key.code),
            Page::Secret(_) => self.page = Page::Home,
            Page::Confirm(item) => {
                let choice = *item;
                match key.code {
                    KeyCode::Char('y' | 'Y' | 'д' | 'Д') => self.confirm(choice),
                    KeyCode::Esc | KeyCode::Char('n' | 'N' | 'н' | 'Н') => self.page = Page::Home,
                    _ => (),
                }
            }
            Page::Rotate(input) => match key.code {
                KeyCode::Esc => {
                    self.page = Page::Home;
                    self.notice = None;
                }
                KeyCode::Char(c) if c.is_ascii_alphabetic() && input.len() < 10 => input.push(c),
                KeyCode::Backspace => {
                    input.pop();
                }
                KeyCode::Enter if input == "ROTATE" => self.confirm(Item::Rotate),
                KeyCode::Enter => {
                    input.clear();
                    self.notice = Some((
                        false,
                        l.pick(
                            "Введите ROTATE заглавными буквами.",
                            "Type ROTATE in uppercase.",
                        ),
                    ));
                }
                _ => (),
            },
            Page::Addresses(form) => {
                self.notice = None;
                if matches!(key.code, KeyCode::Esc | KeyCode::BackTab) {
                    if !form.back() {
                        if self.config.is_none() {
                            return true;
                        }
                        self.page = Page::Home;
                    }
                } else if let Some(next) = &form.preview {
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                        && matches!(key.code, KeyCode::Char('y' | 'Y' | 'д' | 'Д'))
                    {
                        let next = next.clone();
                        return self.save(&next);
                    }
                } else if matches!(key.code, KeyCode::Enter | KeyCode::Tab) {
                    if let Err(msg) = form.advance(self.config.as_ref(), self.path, l) {
                        self.notice = Some((false, msg));
                    }
                } else if !form.active().key(key) {
                    self.notice = Some((false, bad_input));
                }
            }
            Page::Pending(..) => (),
        }
        false
    }
}
