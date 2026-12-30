//! Общее для всех окон программы: настройки, шрифты, списки файлов и буфер
//! обмена. На время кадра хранится у того окна, которое рисуется.

use std::path::{Path, PathBuf};

use egui::Context;
use ro_i18n::Language;
use ro_spelling::Own;
use ro_storage::Draft;
use ro_view_kit::Kit;

use crate::agents::Link;
use crate::clipboard::Board;
use crate::jobs::Jobs;
use crate::library::Library;
use crate::recording::Extracted;
use crate::settings::Settings;

pub(crate) struct Shared {
    pub updates: crate::updates::Updates,
    pub kit: Kit,
    pub settings: Settings,
    /// Настройки, которые уже записаны или записываются. `None` — последняя
    /// запись не удалась, текущие настройки нужно записать снова.
    pub stored: Option<Settings>,
    /// Настройки пишет один поток: две записи сразу помешали бы друг другу.
    pub is_storing: bool,
    /// Время кадра, после которого повторить неудавшуюся запись настроек.
    pub store_again_at: Option<f64>,
    /// Недавние и избранные файлы, их последняя запись и идёт ли она сейчас.
    pub library: Library,
    pub stored_files: Library,
    pub is_storing_files: bool,
    pub file_writes: crate::library::Writes,
    /// Последняя запись личного словаря и идёт ли она сейчас.
    pub stored_words: Own,
    pub is_storing_words: bool,
    /// Свои шаблоны из папки данных программы.
    pub templates: Vec<PathBuf>,
    /// Черновики прошлых запусков.
    pub drafts: Vec<Draft>,
    pub restoring: std::sync::Weak<()>,
    pub board: Board,
    /// Рисунки пользователя доступны во всех окнах, но не попадают в настройки.
    pub stamps: crate::stamps::Stamps,
    /// Записи, вынутые для проигрывателя. Он может пережить окно, из которого
    /// его открыли.
    pub extracted: Extracted,
    /// Канал для внешних агентов и судьба их предложений.
    pub link: Link,
    /// Запись настроек и списка файлов. Окно, которое её начало, может
    /// закрыться раньше, чем она закончится.
    pub jobs: Jobs,
}

impl Shared {
    pub fn load(ctx: &Context, folder: Option<&Path>, system: Language) -> Self {
        let settings = folder.map(Settings::load).unwrap_or_default();
        let library = folder.map(Library::load).unwrap_or_default();
        let language = settings.language().unwrap_or(system);
        let words = folder.map(crate::words::load).unwrap_or_default();
        let mut kit = Kit::new(language);
        kit.proof.set_own(words.clone());
        Self {
            stored_words: words,
            stored: Some(settings.clone()),
            settings,
            stored_files: library.clone(),
            library,
            templates: folder.map(crate::templates::own).unwrap_or_default(),
            ..Self::empty(ctx, kit)
        }
    }

    /// Занимает место у окна, которое сейчас не рисуется.
    pub fn absent(ctx: &Context, language: Language) -> Self {
        Self::empty(ctx, Kit::without_fonts(language))
    }

    fn empty(ctx: &Context, kit: Kit) -> Self {
        Self {
            kit,
            updates: Default::default(),
            settings: Settings::default(),
            stored: None,
            is_storing: false,
            store_again_at: None,
            library: Library::default(),
            stored_files: Library::default(),
            is_storing_files: false,
            file_writes: Default::default(),
            stored_words: Own::default(),
            is_storing_words: false,
            templates: Vec::new(),
            drafts: Vec::new(),
            restoring: Default::default(),
            board: Board::default(),
            stamps: Default::default(),
            extracted: Extracted::default(),
            link: Link::default(),
            jobs: Jobs::new(ctx.clone()),
        }
    }
}
