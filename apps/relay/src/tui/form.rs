//! Два поля мастера. Конфигурация появляется только после проверки
//! введённых адресов и сохраняется только с экрана подтверждения.
use std::net::SocketAddr;
use std::path::Path;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ro_relay::Endpoint;

use super::Language;
use crate::{command, config::Config};

#[derive(Default)]
pub(super) struct Field {
    pub text: String,
    pub cursor: usize,
}

impl Field {
    fn new(text: String) -> Self {
        Self {
            cursor: text.len(),
            text,
        }
    }

    // Допустимы только символы DNS, IP и порта. Профиль, многострочный
    // текст и управляющие последовательности из вставки не отображаем.
    pub fn insert(&mut self, value: &str) -> bool {
        if self.text.len() + value.len() > 260
            || !value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-.:[]".contains(&c))
        {
            return false;
        }
        self.text.insert_str(self.cursor, value);
        self.cursor += value.len();
        true
    }

    pub fn key(&mut self, input: KeyEvent) -> bool {
        let control = input.modifiers.contains(KeyModifiers::CONTROL);
        match input.code {
            KeyCode::Char('u') if control => *self = Self::default(),
            KeyCode::Char(c) if !control => return self.insert(&c.to_string()),
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.text.remove(self.cursor);
            }
            KeyCode::Delete if self.cursor < self.text.len() => {
                self.text.remove(self.cursor);
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.text.len()),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            _ => (),
        }
        true
    }
}

pub(super) struct Form {
    pub public: Field,
    pub listen: Field,
    pub second: bool,
    pub preview: Option<Config>,
}

impl Form {
    pub fn new(old: Option<&Config>) -> Self {
        Self {
            public: Field::new(
                old.map(|c| c.profile.endpoint().to_owned())
                    .unwrap_or_default(),
            ),
            listen: Field::new(old.map(|c| c.listen.to_string()).unwrap_or_default()),
            second: false,
            preview: None,
        }
    }

    pub fn active(&mut self) -> &mut Field {
        if self.second {
            &mut self.listen
        } else {
            &mut self.public
        }
    }

    pub fn back(&mut self) -> bool {
        if self.preview.take().is_some() {
            return true;
        }
        std::mem::take(&mut self.second)
    }

    pub fn default_listen(&self) -> String {
        let public = &self.public.text;
        let ip = if public.starts_with('[') {
            "[::]"
        } else {
            "0.0.0.0"
        };
        let port = public.rsplit_once(':').map_or("7443", |(_, p)| p);
        format!("{ip}:{port}")
    }

    pub fn advance(
        &mut self,
        old: Option<&Config>,
        path: &Path,
        l: Language,
    ) -> Result<(), &'static str> {
        if !self.second {
            let mut address = self.public.text.clone();
            if !address.contains(':') || address.ends_with(']') {
                address.push_str(":7443");
            }
            if Endpoint::new(&address).is_none() {
                return Err(l.pick(
                    "Укажите домен или IP и порт 1–65535.",
                    "Enter a domain or IP and a port from 1 to 65535.",
                ));
            }
            self.public = Field::new(address);
            self.second = true;
            return Ok(());
        }
        let public = &self.public.text;
        let listen = if self.listen.text.is_empty() {
            self.default_listen()
        } else {
            self.listen.text.clone()
        };
        let candidate = match old {
            Some(cfg) => cfg.edited(Some(public), Some(&listen)),
            None => Config::new(public, Some(&listen)),
        }
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::InvalidInput {
                l.pick(
                    "Нужен локальный IP и порт, например 0.0.0.0:7443.",
                    "Use an IP and port, e.g. 0.0.0.0:7443.",
                )
            } else {
                l.pick("Не удалось создать ключ.", "Could not generate the key.")
            }
        })?;
        command::validate_listener(path, &candidate).map_err(|_| {
            l.pick(
                "Для службы нужен локальный порт от 1024.",
                "The service needs a local port of at least 1024.",
            )
        })?;
        self.preview = Some(candidate);
        Ok(())
    }
}

pub(super) fn exposure(addr: SocketAddr, l: Language) -> &'static str {
    if addr.ip().is_loopback() {
        l.pick(
            "Доступ только с этого компьютера.",
            "Only local connections will work.",
        )
    } else if addr.ip().is_unspecified() {
        l.pick(
            "Все интерфейсы. Проверьте правила TCP на VPS.",
            "All interfaces. Check the VPS firewall for this TCP port.",
        )
    } else {
        l.pick(
            "Приём только на выбранном IP.",
            "Only the selected IP will accept connections.",
        )
    }
}
