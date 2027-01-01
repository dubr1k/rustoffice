//! Ввод, подсказки и предварительный просмотр несохранённых адресов.
use super::{
    Form, form,
    view::{ACCENT, Panel, WARNING},
};
use ratatui::{
    Frame,
    style::{Color, Style},
    widgets::{Block, Borders, Paragraph},
};

impl Panel {
    pub(super) fn addresses(&self, f: &mut Frame, form: &Form, editing: bool) {
        let l = self.lang;
        let h = self.area.height;
        if let Some(config) = &form.preview {
            self.text(
                f,
                1,
                l.pick(
                    "3 / 3   Проверка перед сохранением",
                    "3 / 3   Review settings",
                ),
                ACCENT,
            );
            let public = config.profile.endpoint();
            let listen = config.listen.to_string();
            let mut y = 2;
            for (label, value) in [
                (l.pick("Публичный адрес", "Public address"), public),
                (l.pick("Локальный адрес", "Listen address"), listen.as_str()),
            ] {
                self.text(f, y, label, ACCENT);
                y += 1;
                // Оба адреса проверены как ASCII. Длинное имя может
                // занять до шести строк, IPv6 с портом — до двух.
                for chunk in value.as_bytes().chunks(self.row(0, 1).width.into()) {
                    self.text(f, y, String::from_utf8_lossy(chunk), Color::Reset);
                    y += 1;
                }
            }
            self.wrap(f, y, 2, form::exposure(config.listen, l), WARNING);
            if h >= 20 {
                self.text(
                    f,
                    h - 6,
                    if editing {
                        l.pick(
                            "Ключ сохранится. Служба не перезапустится.",
                            "Key unchanged. No automatic restart.",
                        )
                    } else {
                        l.pick(
                            "Будет создан закрытый профиль ведущего.",
                            "A private host profile will be created.",
                        )
                    },
                    Color::Reset,
                );
            }
            self.footer(
                f,
                l.pick("Y/Д сохранить    Esc назад", "Y save    Esc back"),
            );
            return;
        }
        let (step, title, help, field, example) = if form.second {
            (
                "2 / 3",
                l.pick("Локальный адрес", "Listen address"),
                l.pick(
                    "IP и порт на VPS. Оставьте поле пустым для приёма на всех интерфейсах.",
                    "IP and port on the VPS. Leave blank to listen on all interfaces.",
                ),
                &form.listen,
                form.default_listen(),
            )
        } else {
            (
                "1 / 3",
                l.pick("Публичный адрес", "Public address"),
                l.pick(
                    "Имя или IP сервера для участников. Если порт не указан, используется 7443.",
                    "Server name or IP for participants. If omitted, the port defaults to 7443.",
                ),
                &form.public,
                "relay.example.org:7443".to_owned(),
            )
        };
        let start = if h >= 20 { 3 } else { 2 };
        self.text(f, start, format!("{step}   {title}"), ACCENT);
        self.wrap(f, start + 2, 3, help, Color::Reset);
        let box_area = self.row(start + 5, 3);
        let offset = field.cursor.saturating_sub((box_area.width - 3) as usize);
        let (input, color) = if field.text.is_empty() {
            (example.as_str(), Color::DarkGray)
        } else {
            (&field.text[offset..], Color::Reset)
        };
        let border = Block::new()
            .borders(Borders::ALL)
            .border_style(Style::new().fg(ACCENT));
        f.render_widget(
            Paragraph::new(input)
                .style(Style::new().fg(color))
                .block(border),
            box_area,
        );
        f.set_cursor_position((
            box_area.x + 1 + (field.cursor - offset) as u16,
            box_area.y + 1,
        ));
        if h >= 19 {
            let tip = if form.second {
                l.pick(
                    "Только для этой машины — 127.0.0.1:7443",
                    "Local access only — 127.0.0.1:7443",
                )
            } else {
                l.pick(
                    "IPv6 укажите в скобках, например [::1]:7443",
                    "Use brackets for IPv6, e.g. [::1]:7443",
                )
            };
            self.text(f, start + 9, tip, Color::Reset);
        }
        self.footer(
            f,
            l.pick(
                "Enter далее   Ctrl+U очистить   Esc назад",
                "Enter next   Ctrl+U clear   Esc back",
            ),
        );
    }
}
