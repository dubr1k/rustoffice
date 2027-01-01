//! Чтение презентации PowerPoint 97–2003.

mod actions;
mod comments;
mod footers;
mod holders;
mod levels;
mod macros;
mod numbering;
mod outline;
mod paint;
mod passage;
mod shapes;
mod sheets;
mod shows;
mod slides;
mod table;
mod transition;
mod words;

use std::collections::HashMap;
use std::sync::Arc;

use ro_codecs::bytes::Bytes;
use ro_compound::Storage;
use ro_encryption::Password;
use ro_i18n::Phrase;
use ro_odraw::{Properties, Record, Store};
use ro_slides::{Media, Presentation, SlideId};

use crate::file::File;
use crate::lost::{Loss, Lost};
use crate::{PptError, ids};
use actions::Target;
use footers::Footer;
use outline::Entry;
use sheets::Sheet;

const STREAM: &str = "PowerPoint Document";
/// Поток PowerPoint 95 и 4.
const OLD: &str = "PP40";
/// Здесь лежит новая презентация, если рядом сохранена копия для PowerPoint 95.
const DUAL: &str = "PP97_DUALSTORAGE";
/// Номер первого слайда в файле PPTX.
const FIRST: u32 = 256;
/// Больше слайдов настоящие презентации не содержат.
const MAX_SLIDES: usize = 5000;

/// Списки слайдов документа.
const SLIDES: u16 = 0;
const MASTERS: u16 = 1;
const NOTES: u16 = 2;

pub fn is_ppt(root: &Storage) -> bool {
    root.stream(STREAM).is_some() || root.stream(OLD).is_some() || root.storage(DUAL).is_some()
}

/// Прочитанная презентация.
#[derive(Debug)]
pub struct Reading {
    pub deck: Presentation,
    /// Что не перенесено.
    pub notices: Vec<Phrase>,
    /// Обнаружены объекты, которые не переносятся в рабочую модель.
    pub has_active_content: bool,
    /// Пароль, которым презентация была защищена.
    pub password: Option<Password>,
    /// Проект VBA, если он есть.
    pub macros: Option<Arc<ro_macros::Project>>,
}

/// Величина в единицах файла, их 576 в дюйме, — в EMU.
fn emu(own: i32) -> i64 {
    i64::from(own) * 3175 / 2
}

struct Reader<'a> {
    file: &'a File,
    store: Store,
    document: Record<'a>,
    /// Умолчания текста всего документа.
    environment: Option<Record<'a>>,
    fonts: Vec<String>,
    targets: HashMap<u32, Target>,
    /// Образцы по номеру, на который ссылаются слайды.
    masters: Vec<Entry<'a>>,
    /// Готовые макеты.
    sheets: Vec<Arc<Sheet<'a>>>,
    /// Новые номера слайдов по прежним.
    slides: HashMap<u32, SlideId>,
    footer: Footer,
    stamp: String,
    deck: Presentation,
    lost: Lost,
}

/// Читает презентацию. Для защищённой пробует пароли по очереди.
pub fn read(root: &Storage, passwords: &[Password]) -> Result<Reading, PptError> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    read_at(root, passwords, ro_codecs::Moment(seconds as i64))
}

/// Локальное время передаёт вызывающая сторона, один снимок на все слайды.
pub fn read_at(
    root: &Storage,
    passwords: &[Password],
    now: ro_codecs::Moment,
) -> Result<Reading, PptError> {
    let inner = root.storage(DUAL).unwrap_or(root);
    let own = |name: &str| inner.stream(name).map(|own| own.to_vec());
    let stream = own(STREAM).ok_or(PptError::Old)?;
    let user = own("Current User").unwrap_or_default();
    let pictures = own("Pictures").unwrap_or_default();
    let (file, password) = File::open(stream, pictures, &user, passwords)?;
    let document = file.document().ok_or(PptError::Damaged)?;
    let mut reader = Reader::new(&file, document);
    reader.stamp = now.to_iso();
    reader.size().ok_or(PptError::Damaged)?;
    let macros = reader.surroundings();
    reader.read_masters();
    reader.read_slides();
    let mut deck = reader.deck;
    deck.layouts = Arc::new(reader.sheets.iter().map(|own| own.layout.clone()).collect());
    if deck.layouts.is_empty() {
        deck.layouts = Presentation::default().layouts;
    }
    deck.properties = ro_compound::properties(root);
    Ok(Reading {
        deck,
        has_active_content: reader.lost.contains(Loss::Object),
        notices: reader.lost.phrases(),
        password,
        macros,
    })
}

impl<'a> Reader<'a> {
    fn new(file: &'a File, document: Record<'a>) -> Self {
        let group = document.child(ids::DRAWING_GROUP);
        let group = group.map(|own| own.data).unwrap_or_default();
        let environment = document.child(ids::ENVIRONMENT);
        Self {
            file,
            store: Store::read(group, &file.pictures),
            document,
            environment,
            fonts: environment.map(fonts).unwrap_or_default(),
            targets: actions::targets(&document),
            masters: outline::entries(&document, MASTERS),
            sheets: Vec::new(),
            slides: HashMap::new(),
            footer: footers::of_document(&document),
            stamp: String::new(),
            deck: Presentation::default(),
            lost: Lost::default(),
        }
    }

    fn size(&mut self) -> Option<()> {
        let atom = self.document.child(ids::DOCUMENT_ATOM)?;
        let mut input = atom.input();
        let (width, height) = (input.i32()?, input.i32()?);
        // Те же пределы, что и у нового формата.
        self.deck.width = emu(width).clamp(914_400, 51_206_400);
        self.deck.height = emu(height).clamp(914_400, 51_206_400);
        Some(())
    }

    /// Проект VBA в списке дополнительных данных.
    fn surroundings(&mut self) -> Option<Arc<ro_macros::Project>> {
        let mut project = None;
        for list in self.document.children() {
            if list.kind == ids::LIST {
                let atom = list
                    .child(ids::VBA)
                    .and_then(|own| own.child(ids::VBA_ATOM));
                let mut input = atom.map(|own| own.input()).unwrap_or(Bytes::new(&[]));
                let (Some(place), Some(1..)) = (input.u32(), input.u32()) else {
                    continue;
                };
                let own = self.file.object(place);
                // Ссылка на проект без самого объекта означает повреждение,
                // а не отсутствие макросов.
                project = Some(Arc::new(own.map_or_else(
                    || ro_macros::Project::damaged(Arc::from([])),
                    |record| macros::read(&record),
                )));
            }
        }
        project
    }

    /// Имя рисунка в презентации. Сам рисунок добавляется при первом
    /// обращении.
    /// Рисунок из свойства фигуры: номер в хранилище или сами данные.
    fn resource(&mut self, own: &Properties, id: u16) -> Option<String> {
        let Some(data) = own.data(id) else {
            return self.picture(own.number(id)?);
        };
        let store = Store::loose(data);
        let blip = store.get(1)?;
        let mut known = self.deck.media.iter();
        let same = known.find(|(_, media)| *media.bytes == *blip.data);
        if let Some((name, _)) = same {
            return Some(name.clone());
        }
        let name = format!("?own{}.{}", self.deck.media.len() + 1, blip.extension);
        let media = Media {
            extension: blip.extension,
            bytes: Arc::from(blip.data.as_slice()),
        };
        self.deck.media.insert(name.clone(), media);
        Some(name)
    }

    fn picture(&mut self, number: u32) -> Option<String> {
        let blip = self.store.get(number)?;
        let name = format!("?{number}.{}", blip.extension);
        if !self.deck.media.contains_key(&name) {
            let media = Media {
                extension: blip.extension,
                bytes: Arc::from(blip.data.as_slice()),
            };
            self.deck.media.insert(name.clone(), media);
        }
        Some(name)
    }
}

fn fonts(environment: Record) -> Vec<String> {
    let Some(list) = environment.child(ids::FONTS) else {
        return Vec::new();
    };
    let own = list.children().filter(|record| record.kind == ids::FONT);
    let mut output: Vec<String> = Vec::new();
    for record in own {
        let index = usize::from(record.instance);
        if index >= output.len() {
            output.resize(index + 1, String::new());
        }
        let mut name = record.input().utf16(32).unwrap_or_default();
        name.truncate(name.find('\0').unwrap_or(name.len()));
        output[index] = name;
    }
    output
}

/// Строка из записи без завершающего нуля.
fn string(record: &Record) -> String {
    let text = record.input().utf16(record.data.len() / 2);
    let mut text = text.unwrap_or_default();
    text.truncate(text.find('\0').unwrap_or(text.len()));
    text
}

/// Первая строка с этим номером внутри записи.
fn named(record: &Record, instance: u16) -> Option<String> {
    let mut own = record.children();
    let own = own.find(|own| own.kind == ids::STRING && own.instance == instance)?;
    Some(string(&own)).filter(|text| !text.is_empty())
}

/// Дополнительные данные с меткой: их добавляли новые версии PowerPoint.
fn tagged<'a>(record: &Record<'a>, name: &str) -> Option<Record<'a>> {
    let lists = record.children().filter(|own| own.kind == ids::TAGS);
    let mut tags = lists.flat_map(|own| own.children());
    let own = tags.find(|own| own.kind == ids::TAG && named(own, 0).as_deref() == Some(name))?;
    own.child(ids::TAG_DATA)
}
