//! Один экран с фиксированными строками навигации. Полное значение
//! адреса показывается перед сохранением даже в узком терминале.
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};

use super::{Action, Dashboard, Item, Language, Page, REVEAL, State};

pub(super) const ACCENT: Color = Color::Cyan;
pub(super) const WARNING: Color = Color::Yellow;
const TITLE: Style = Style::new()
    .fg(Color::Black)
    .bg(ACCENT)
    .add_modifier(Modifier::BOLD);
const SELECTED: Style = Style::new()
    .fg(Color::White)
    .bg(Color::Blue)
    .add_modifier(Modifier::BOLD);

pub(super) fn fits(area: Rect) -> bool {
    area.width >= 48 && area.height >= 16
}

pub(super) struct Panel {
    pub(super) area: Rect,
    pub(super) lang: Language,
}

impl Panel {
    pub(super) fn row(&self, y: u16, height: u16) -> Rect {
        Rect::new(
            self.area.x + 2,
            self.area.y + y,
            self.area.width - 4,
            height,
        )
    }

    pub(super) fn text(&self, f: &mut Frame, y: u16, text: impl Into<String>, color: Color) {
        f.render_widget(
            Paragraph::new(text.into()).style(Style::new().fg(color)),
            self.row(y, 1),
        );
    }

    pub(super) fn wrap(&self, f: &mut Frame, y: u16, height: u16, text: &str, color: Color) {
        f.render_widget(
            Paragraph::new(text)
                .wrap(Wrap { trim: true })
                .style(Style::new().fg(color)),
            self.row(y, height),
        );
    }

    fn banner(&self, f: &mut Frame, reveal: bool) {
        let a = self.area;
        let version = concat!("  RustOffice Relay   ", env!("CARGO_PKG_VERSION"));
        let hint = if reveal {
            self.lang.pick("СЕКРЕТ", "PRIVATE")
        } else {
            self.lang.pick("RU  F2 → EN", "EN  F2 → RU")
        };
        let row = Rect::new(a.x, a.y, a.width, 1);
        f.render_widget(Paragraph::new(version).style(TITLE), row);
        f.render_widget(
            Paragraph::new(format!("{hint}  "))
                .right_aligned()
                .style(TITLE),
            row,
        );
    }

    pub(super) fn footer(&self, f: &mut Frame, keys: &str) {
        let a = self.area;
        let line = Rect::new(a.x, a.bottom() - 1, a.width, 1);
        f.render_widget(
            Paragraph::new(format!("  {keys}"))
                .style(Style::new().add_modifier(Modifier::REVERSED)),
            line,
        );
    }

    fn home(&self, f: &mut Frame, d: &Dashboard<'_>) {
        let Some(config) = &d.config else { return };
        let l = self.lang;
        let h = self.area.height;
        let offset = u16::from(h >= 19);
        let state_color = match d.service {
            State::Running => Color::Green,
            State::Failed | State::Restarting => Color::Red,
            State::Stopped => WARNING,
            _ => ACCENT,
        };
        let state = l.state(d.service);
        self.text(f, 1 + offset, format!("●  {state}"), state_color);
        let label = l.pick("Публичный", "Public");
        let public = format!("{label:<11}{}", config.profile.endpoint());
        let limit = self.row(0, 1).width as usize;
        let public = if public.chars().count() > limit {
            format!("{}…", public.chars().take(limit - 1).collect::<String>())
        } else {
            public
        };
        self.text(f, 2 + offset, public, Color::Reset);
        self.text(
            f,
            3 + offset,
            format!("{:<11}{}", l.pick("Локальный", "Listen"), config.listen),
            Color::Reset,
        );
        let top = 4 + 2 * offset;
        for (i, &item) in d.items().iter().enumerate() {
            let active = i == d.selection;
            let arrow = if active { "›" } else { " " };
            let line = Line::from(vec![
                Span::styled(
                    format!("{arrow} {}   ", i + 1),
                    if active {
                        SELECTED
                    } else {
                        Style::new().fg(ACCENT)
                    },
                ),
                Span::raw(item.name(l)),
            ]);
            let row = top + i as u16 + u16::from(i >= 4 && h >= 21);
            f.render_widget(
                Paragraph::new(line).style(if active { SELECTED } else { Style::new() }),
                self.row(row, 1),
            );
        }
        if h >= 19 && d.items().len() == 4 {
            let help = match d.service {
                State::Custom => l.pick(
                    "Для своего файла запустите serve --config в отдельном терминале.",
                    "For a custom file, run serve --config in a separate terminal.",
                ),
                State::Missing => l.pick(
                    "Установите службу через packaging/relay/install.sh.",
                    "Install the service with packaging/relay/install.sh.",
                ),
                _ => l.pick(
                    "Для управления службой нужен доступ к systemd.",
                    "Service controls require access to systemd.",
                ),
            };
            self.wrap(f, 11, 2, help, Color::Reset);
        }
        if d.needs_restart {
            self.text(
                f,
                h - 5,
                l.pick(
                    "! Перезапустите Relay для применения.",
                    "! Restart Relay to apply changes.",
                ),
                WARNING,
            );
        }
        if d.notice.is_none() {
            self.wrap(f, h - 4, 2, d.items()[d.selection].hint(l), ACCENT);
        }
        if h >= 19 {
            let path = d.path.to_string_lossy().replace(char::is_control, "?");
            self.text(
                f,
                h - 2,
                format!("{}  {path}", l.pick("Файл", "File")),
                Color::Reset,
            );
        }
        self.footer(
            f,
            l.pick(
                "↑↓ Enter   R обновить   L язык   Q выход",
                "↑↓ Enter   R reload   L language   Q quit",
            ),
        );
    }

    fn action(&self, f: &mut Frame, page: &Page, config: Option<&super::Config>) {
        let l = self.lang;
        match page {
            Page::Confirm(item) => {
                self.text(f, 2, item.name(l), ACCENT);
                let message = match item {
                    Item::Profile => l.pick(
                        "В профиле есть ключ для создания комнат. Передавайте его только ведущим. Экран видите только вы?",
                        "The profile includes the key to create rooms. Share it only with hosts. Are you the only person viewing this screen?",
                    ),
                    Item::Service(Action::Start) => l.pick(
                        "Запустить службу с сохранёнными настройками?",
                        "Start the service with the saved settings?",
                    ),
                    _ => l.pick(
                        "Все активные соединения будут прерваны. Убедитесь, что ведущие сохранили документы. Продолжить?",
                        "All active connections will close. Make sure hosts have saved their documents. Continue?",
                    ),
                };
                self.wrap(f, 4, 6, message, WARNING);
                self.footer(
                    f,
                    l.pick("Y/Д подтвердить    Esc отменить", "Y confirm    Esc cancel"),
                );
            }
            Page::Secret(start) => {
                let seconds = REVEAL.as_secs().saturating_sub(start.elapsed().as_secs());
                self.text(
                    f,
                    1,
                    format!("{}   {seconds} {}", Item::Profile.name(l), l.pick("с", "s")),
                    WARNING,
                );
                if let Some(config) = config {
                    let code = config.profile.code();
                    for (i, line) in code
                        .as_bytes()
                        .chunks(self.row(0, 1).width.into())
                        .enumerate()
                    {
                        self.text(f, 3 + i as u16, String::from_utf8_lossy(line), Color::Reset);
                    }
                }
                self.footer(
                    f,
                    l.pick(
                        "Любая клавиша скроет профиль",
                        "Press any key to hide the profile",
                    ),
                );
            }
            Page::Rotate(input) => {
                self.text(f, 2, Item::Rotate.name(l), WARNING);
                self.wrap(f, 4, 4, l.pick(
                    "После перезапуска старый ключ перестанет работать. Всем ведущим понадобится новый профиль.",
                    "After restart the old key will stop working. All hosts will need a new profile.",
                ), Color::Reset);
                self.text(
                    f,
                    8,
                    l.pick(
                        "Для замены введите ROTATE",
                        "Type ROTATE to replace the key",
                    ),
                    WARNING,
                );
                self.text(f, 10, format!("› {input}"), ACCENT);
                let row = self.row(10, 1);
                f.set_cursor_position((row.x + 2 + input.len() as u16, row.y));
                self.footer(
                    f,
                    l.pick(
                        "Enter заменить    Esc отменить",
                        "Enter replace    Esc cancel",
                    ),
                );
            }
            Page::Pending(item, _) => {
                self.text(f, 2, format!("{}…", item.name(l)), ACCENT);
                self.wrap(f, 4, 4, item.hint(l), Color::Reset);
                self.footer(f, l.pick("Дождитесь результата", "Waiting for a response"));
            }
            _ => (),
        }
    }
}

impl Item {
    fn name(self, l: Language) -> &'static str {
        match self {
            Self::Edit => l.pick("Изменить адреса", "Edit addresses"),
            Self::Probe => l.pick("Проверить связь", "Test connection"),
            Self::Profile => l.pick("Профиль ведущего", "Host profile"),
            Self::Rotate => l.pick("Сменить ключ", "Rotate key"),
            Self::Service(Action::Start) => l.pick("Запустить службу", "Start service"),
            Self::Service(Action::Restart) => l.pick("Перезапустить службу", "Restart service"),
            Self::Service(Action::Stop) => l.pick("Остановить службу", "Stop service"),
        }
    }

    fn hint(self, l: Language) -> &'static str {
        match self {
            Self::Edit => l.pick(
                "Адрес для приглашений и локальный порт VPS.",
                "Invitation address and VPS listen port.",
            ),
            Self::Probe => l.pick(
                "Локальный обмен через временную комнату. Доступ извне проверяется отдельно.",
                "Local test with a temporary room. Test external access separately.",
            ),
            Self::Profile => l.pick(
                "Показать секрет только ведущему на 30 секунд.",
                "Reveal the private host profile for 30 seconds.",
            ),
            Self::Rotate => l.pick(
                "Заменить общий ключ всех ведущих.",
                "Replace the key shared by all hosts.",
            ),
            Self::Service(Action::Start) => l.pick(
                "Запустить установленную службу systemd.",
                "Start the installed systemd service.",
            ),
            Self::Service(Action::Restart | Action::Stop) => l.pick(
                "Текущие соединения будут прерваны.",
                "Active connections will close.",
            ),
        }
    }
}

pub(super) fn draw(d: &Dashboard<'_>, f: &mut Frame) {
    let a = f.area();
    let l = d.lang;
    if !fits(a) {
        f.render_widget(
            Paragraph::new(l.pick("Нужно 48×16. Q выход", "Resize to 48×16. Q quit"))
                .wrap(Wrap { trim: true }),
            a,
        );
        return;
    }
    let height = if d.items().len() == 4 { 20 } else { 22 };
    let (w, h) = (a.width.min(86), a.height.min(height));
    let p = Panel {
        area: Rect::new(a.x + (a.width - w) / 2, a.y + (a.height - h) / 2, w, h),
        lang: l,
    };
    p.banner(f, matches!(d.page, Page::Secret(_)));
    match &d.page {
        Page::Home => p.home(f, d),
        Page::Addresses(form) => p.addresses(f, form, d.config.is_some()),
        page => p.action(f, page, d.config.as_ref()),
    }
    if let Some((ok, message)) = d.notice {
        p.wrap(
            f,
            h - 3 - u16::from(matches!(d.page, Page::Home)),
            2,
            message,
            if ok { Color::Green } else { Color::Red },
        );
    }
}
