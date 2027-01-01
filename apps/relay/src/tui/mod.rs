//! Интерактивная настройка для локального терминала и SSH.
mod address_view;
mod form;
mod input;
mod view;

use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ratatui::crossterm::{
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyModifiers,
    },
    execute,
};

use crate::config::Config;
use crate::language::Language;
use crate::service::{self, Action, State};
use crate::{command, probe};
use form::Form;

const REVEAL: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Edit,
    Probe,
    Profile,
    Rotate,
    Service(Action),
}

const MENU: [Item; 7] = [
    Item::Edit,
    Item::Probe,
    Item::Profile,
    Item::Rotate,
    Item::Service(Action::Start),
    Item::Service(Action::Restart),
    Item::Service(Action::Stop),
];

enum Page {
    Home,
    Addresses(Box<Form>),
    Confirm(Item),
    Secret(Instant),
    Rotate(String),
    Pending(Item, JoinHandle<io::Result<()>>),
}

struct Dashboard<'a> {
    path: &'a Path,
    config: Option<Config>,
    lang: Language,
    service: State,
    page: Page,
    selection: usize,
    notice: Option<(bool, &'static str)>,
    needs_restart: bool,
    setup: bool,
}

impl<'a> Dashboard<'a> {
    fn open(path: &'a Path, lang: Language, setup: bool) -> io::Result<Self> {
        let config = match Config::load(path) {
            Ok(_) if setup => {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    lang.pick(
                        "Настройки уже есть. Используйте tui.",
                        "Configuration exists. Use tui.",
                    ),
                ));
            }
            Ok(c) => Some(c),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(io::Error::new(e.kind(), lang.file_error(e.kind()))),
        };
        let page = if config.is_some() {
            Page::Home
        } else {
            Page::Addresses(Box::new(Form::new(None)))
        };
        Ok(Self {
            path,
            config,
            lang,
            page,
            service: if setup {
                State::Missing
            } else {
                service::state(path)
            },
            selection: 0,
            notice: None,
            needs_restart: false,
            setup,
        })
    }

    fn items(&self) -> &'static [Item] {
        match self.service {
            State::Running
            | State::Stopped
            | State::Failed
            | State::Starting
            | State::Restarting
            | State::Stopping => &MENU,
            _ => &MENU[..4],
        }
    }

    fn home(&mut self, ok: bool, message: &'static str) {
        self.page = Page::Home;
        self.notice = Some((ok, message));
        self.selection = self.selection.min(self.items().len() - 1);
    }

    fn refresh(&mut self) {
        self.service = service::state(self.path);
        match Config::load(self.path) {
            Ok(config) => {
                self.config = Some(config);
                self.home(
                    true,
                    self.lang
                        .pick("Настройки перечитаны.", "Settings reloaded."),
                );
            }
            Err(error) => self.home(false, self.lang.file_error(error.kind())),
        }
    }

    fn save(&mut self, next: &Config) -> bool {
        let l = self.lang;
        let old = self.config.as_ref();
        if old == Some(next) {
            self.home(true, l.pick("Изменений нет.", "No changes."));
            return false;
        }
        let profile_changed = old.is_some_and(|c| c.profile != next.profile);
        let restart =
            old.is_some_and(|c| c.listen != next.listen || c.profile.key() != next.profile.key());
        if let Err(error) = next.save(self.path, old) {
            self.notice = Some((false, l.file_error(error.kind())));
            return false;
        }
        self.needs_restart |= restart;
        self.config = Some(next.clone());
        self.home(
            true,
            if profile_changed {
                l.pick(
                    "Сохранено. Передайте ведущим новый профиль.",
                    "Saved. Give hosts the new profile.",
                )
            } else {
                l.pick("Настройки сохранены.", "Settings saved.")
            },
        );
        self.setup
    }

    fn begin(&mut self, choice: Item) {
        let Some(config) = self.config.as_ref() else {
            return;
        };
        self.notice = None;
        if choice == Item::Service(Action::Start) && self.service == State::Running {
            self.home(
                false,
                self.lang.pick(
                    "Служба уже запущена. R обновит статус.",
                    "Already running. Press R to refresh.",
                ),
            );
            return;
        }
        self.page = match choice {
            Item::Edit => Page::Addresses(Box::new(Form::new(Some(config)))),
            Item::Rotate => Page::Rotate(String::new()),
            Item::Probe => {
                let sample = config.clone();
                return self.job(choice, move || probe::check(&sample));
            }
            _ => Page::Confirm(choice),
        };
    }

    fn job(&mut self, item: Item, work: impl FnOnce() -> io::Result<()> + Send + 'static) {
        match thread::Builder::new()
            .name("relay-admin".into())
            .spawn(work)
        {
            Ok(worker) => self.page = Page::Pending(item, worker),
            Err(_) => self.home(
                false,
                self.lang
                    .pick("Не удалось начать операцию.", "Could not start operation."),
            ),
        }
    }

    fn confirm(&mut self, choice: Item) {
        let Some(config) = self.config.as_ref() else {
            return;
        };
        let l = self.lang;
        if !matches!(choice, Item::Service(Action::Stop))
            && Config::load(self.path).as_ref().ok() != Some(config)
        {
            self.home(
                false,
                l.pick(
                    "Файл изменился. Обновите данные клавишей R.",
                    "File changed. Press R to reload.",
                ),
            );
            return;
        }
        match choice {
            Item::Profile => self.page = Page::Secret(Instant::now()),
            Item::Rotate => match config.rotated() {
                Ok(new) => {
                    self.save(&new);
                }
                Err(_) => self.home(
                    false,
                    l.pick("Не удалось создать ключ.", "Key generation failed."),
                ),
            },
            Item::Service(action) => {
                if action != Action::Stop && command::validate_listener(self.path, config).is_err()
                {
                    return self.home(
                        false,
                        l.pick(
                            "Нужен локальный порт от 1024.",
                            "Local port must be at least 1024.",
                        ),
                    );
                }
                let path = self.path.to_owned();
                self.job(choice, move || service::apply(&path, action));
            }
            _ => (),
        }
    }

    fn tick(&mut self) {
        if let Page::Secret(start) = self.page
            && start.elapsed() >= REVEAL
        {
            self.page = Page::Home;
        }
        if !matches!(&self.page, Page::Pending(_, job) if job.is_finished()) {
            return;
        }
        let Page::Pending(choice, job) = std::mem::replace(&mut self.page, Page::Home) else {
            return;
        };
        let result = job
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("worker stopped")));
        let l = self.lang;
        if choice == Item::Probe {
            return match result {
                Ok(()) => self.home(
                    true,
                    l.pick(
                        "Локальная проверка прошла в обе стороны.",
                        "Local two-way test passed.",
                    ),
                ),
                Err(error) => self.home(false, l.probe_error(error.kind())),
            };
        }
        let was_stopped = self.service == State::Stopped;
        self.service = service::state(self.path);
        match result {
            Ok(()) => {
                if self.service == State::Running
                    && (choice == Item::Service(Action::Restart)
                        || (choice == Item::Service(Action::Start) && was_stopped))
                {
                    self.needs_restart = false;
                }
                self.home(
                    true,
                    l.pick(
                        "Команда выполнена. Проверьте статус службы.",
                        "Command completed. Check service status.",
                    ),
                );
            }
            Err(_) => self.home(
                false,
                l.pick(
                    "Проверьте права и журнал rustoffice-relay.",
                    "Check permissions and journalctl -u rustoffice-relay.",
                ),
            ),
        }
    }
}

pub fn run(path: &Path, lang: Language, setup: bool) -> io::Result<()> {
    if !io::stdin().is_terminal()
        || !io::stdout().is_terminal()
        || std::env::var("TERM").as_deref() == Ok("dumb")
    {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            lang.pick(
                "Нужен интерактивный терминал. Используйте ssh -t или команды из --help.",
                "Interactive terminal required. Use ssh -t or the commands in --help.",
            ),
        ));
    }
    let mut panel = Dashboard::open(path, lang, setup)?;
    let result = interactive(&mut panel);
    let paste = execute!(io::stdout(), DisableBracketedPaste);
    let restore = ratatui::try_restore();
    result.and(paste).and(restore)?;
    if setup {
        let lang = panel.lang;
        if panel.config.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                lang.pick("Настройка отменена.", "Setup cancelled."),
            ));
        }
        writeln!(
            io::stdout(),
            "{}",
            lang.pick("Настройки сохранены.", "Configuration saved.")
        )?;
    }
    Ok(())
}

fn interactive(panel: &mut Dashboard<'_>) -> io::Result<()> {
    let mut terminal = ratatui::try_init()?;
    execute!(io::stdout(), EnableBracketedPaste)?;
    loop {
        panel.tick();
        let size = terminal.draw(|frame| view::draw(panel, frame))?.area;
        if event::poll(Duration::from_millis(200))? {
            let input = event::read()?;
            if !view::fits(size) {
                if let Event::Key(KeyEvent {
                    code, modifiers, ..
                }) = input
                    && (matches!(code, KeyCode::Esc | KeyCode::Char('q' | 'Q'))
                        || (modifiers.contains(KeyModifiers::CONTROL)
                            && matches!(code, KeyCode::Char('c' | 'd'))))
                {
                    break;
                }
                continue;
            }
            if panel.event(input) {
                break;
            }
        }
    }
    // Terminal::clear запрашивает координаты курсора. Некоторые SSH-терминалы
    // не отвечают на этот запрос, поэтому очищаем альтернативный экран напрямую.
    use ratatui::crossterm::terminal::{Clear, ClearType};
    execute!(io::stdout(), Clear(ClearType::All))
}

#[cfg(test)]
mod tests;
