//! Шрифты, названные в документе. Поиск идёт среди установленных в системе.
//! Пока шрифт не найден, текст показывается запасным.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};

use egui::epaint::text::{FontData, FontInsert, FontPriority, InsertFontFamily, VariationCoords};
use egui::{Context, FontFamily};
use fontique::{
    Attributes, Collection, CollectionOptions, FontStyle, FontWeight, FontWidth, GenericFamily,
    QueryFamily, QueryFont, QueryStatus, SourceCache, SourceCacheOptions,
};

use crate::control_font::{centered, controls};
use crate::outlines::without_bitmaps;

/// Шрифты с такими же размерами знаков или близкие по рисунку.
const SUBSTITUTES: [(&str, &[&str]); 18] = [
    (
        "lucida sans unicode",
        &["Lucida Grande", "DejaVu Sans", "Verdana"],
    ),
    ("trebuchet ms", &["Fira Sans", "Noto Sans", "Verdana"]),
    ("times new roman", &["Liberation Serif", "Tinos", "Times"]),
    ("times", &["Times New Roman", "Liberation Serif"]),
    ("arial", &["Liberation Sans", "Arimo", "Helvetica"]),
    ("helvetica", &["Arial", "Liberation Sans"]),
    ("courier new", &["Liberation Mono", "Cousine", "Courier"]),
    ("calibri", &["Carlito", "Liberation Sans", "Arial"]),
    (
        "cambria",
        &["Caladea", "Liberation Serif", "Times New Roman"],
    ),
    ("aptos", &["Carlito", "Liberation Sans", "Arial"]),
    ("segoe ui", &["Noto Sans", "DejaVu Sans", "Arial"]),
    ("tahoma", &["Verdana", "DejaVu Sans", "Arial"]),
    ("verdana", &["DejaVu Sans", "Arial"]),
    (
        "georgia",
        &["Gelasio", "Liberation Serif", "Times New Roman"],
    ),
    (
        "garamond",
        &["EB Garamond", "Liberation Serif", "Times New Roman"],
    ),
    ("consolas", &["Inconsolata", "Liberation Mono", "Menlo"]),
    ("liberation serif", &["Times New Roman"]),
    ("liberation sans", &["Arial"]),
];

/// Где искать знаки, которых нет в шрифте документа: образец и семейства.
const SPARES: [(&str, &[&str]); 5] = [
    (
        "₽₸₴",
        &[
            "Segoe UI",
            "Arial",
            "Helvetica Neue",
            "Noto Sans",
            "DejaVu Sans",
            "Arial Unicode MS",
        ],
    ),
    (
        "ℝ∘⊗",
        &[
            "Cambria Math",
            "STIX Two Math",
            "Noto Sans Math",
            "DejaVu Math TeX Gyre",
            "DejaVu Sans",
            "Arial Unicode MS",
        ],
    ),
    (
        "✓★☐",
        &[
            "Segoe UI Symbol",
            "Noto Sans Symbols2",
            "Noto Sans Symbols 2",
            "DejaVu Sans",
            "Apple Symbols",
            "Arial Unicode MS",
        ],
    ),
    (
        "漢あ",
        &[
            "Noto Sans CJK JP",
            "Noto Sans CJK SC",
            "Yu Gothic",
            "MS Gothic",
            "Hiragino Sans",
            "Microsoft YaHei",
            "Arial Unicode MS",
        ],
    ),
    (
        "한",
        &[
            "Noto Sans CJK KR",
            "Malgun Gothic",
            "Apple SD Gothic Neo",
            "Arial Unicode MS",
        ],
    ),
];

struct Found {
    collection: Collection,
    sources: SourceCache,
}

/// Поиск шрифта без окна: для рисунков, которые распаковывает отдельный поток.
pub(crate) struct SystemFonts(Found);

impl SystemFonts {
    pub fn new() -> Self {
        Self(Found {
            collection: system_fonts(),
            sources: SourceCache::new(SourceCacheOptions::default()),
        })
    }

    /// Семейство установлено.
    pub fn has(&mut self, family: &str) -> bool {
        self.0.collection.family_id(family).is_some()
    }

    /// Шрифт или его замена, где есть все символы `sample`.
    pub fn find(&mut self, wanted: &Wanted, sample: &str) -> Option<QueryFont> {
        find(&mut self.0, wanted, sample)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Wanted {
    /// Имя в нижнем регистре. Пустое — шрифт интерфейса.
    family: String,
    bold: bool,
    italic: bool,
}

impl Wanted {
    pub fn new(family: &str, bold: bool, italic: bool) -> Self {
        Self {
            family: family.trim().to_lowercase(),
            bold,
            italic,
        }
    }
}

enum Entry {
    /// Передан в egui, станет доступен в следующем кадре.
    Added(Face),
    Ready(Face),
    Missing,
}

/// Чем рисовать текст.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Face {
    pub family: FontFamily,
    /// Своего курсива нет, символы нужно наклонить.
    pub slant: bool,
    /// Насыщенность для шрифта с переменными осями.
    pub coords: VariationCoords,
}

pub struct Fonts {
    loading: Option<Receiver<Found>>,
    found: Option<Found>,
    entries: HashMap<Wanted, Entry>,
    /// Шрифты из [`SPARES`]. Их получает каждое семейство документа.
    spares: Option<Vec<(String, FontData)>>,
    generation: u64,
    /// Имена семейств. Список собирается один раз.
    names: Option<Arc<[String]>>,
}

impl Fonts {
    /// Начинает поиск системных шрифтов, не задерживая окно.
    pub fn load() -> Self {
        let (sender, receiver) = channel();
        let search = move || {
            let collection = system_fonts();
            let sources = SourceCache::new(SourceCacheOptions::default());
            // Окно могли закрыть раньше, тогда список никому не нужен.
            let _ = sender.send(Found {
                collection,
                sources,
            });
        };
        let thread = std::thread::Builder::new().name("fonts".to_owned());
        Self {
            loading: thread.spawn(search).is_ok().then_some(receiver),
            ..Self::none()
        }
    }

    /// Только встроенный шрифт интерфейса.
    pub fn none() -> Self {
        Self {
            loading: None,
            found: None,
            entries: HashMap::new(),
            spares: None,
            generation: 0,
            names: None,
        }
    }

    /// Меняется, когда прежние размеры строк больше не верны.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Принимает найденные шрифты. Вызывается один раз за кадр.
    pub fn update(&mut self, ctx: &Context) {
        if let Some(receiver) = &self.loading {
            match receiver.try_recv() {
                Ok(found) => {
                    self.found = Some(found);
                    self.loading = None;
                    self.generation += 1;
                    self.install_interface(ctx);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(30));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.loading = None,
            }
        }
        let is_waiting = |entry: &Entry| matches!(entry, Entry::Added(_));
        if !self.entries.values().any(is_waiting) {
            return;
        }
        let known = ctx.fonts(|fonts| fonts.definitions().families.clone());
        for entry in self.entries.values_mut() {
            if let Entry::Added(face) = entry
                && known.contains_key(&face.family)
            {
                *entry = Entry::Ready(std::mem::take(face));
                self.generation += 1;
            }
        }
        ctx.request_repaint();
    }

    /// Шрифт системы вместо встроенного, чтобы окно выглядело привычно.
    fn install_interface(&mut self, ctx: &Context) {
        let Some(found) = &mut self.found else { return };
        let generic = [GenericFamily::SystemUi, GenericFamily::SansSerif];
        let attributes = Attributes::default();
        if let Some(font) = query(found, &[], &generic, attributes, "Жg") {
            let face = insert("interface".to_owned(), &font, FontFamily::Proportional);
            if ctx.fonts(|fonts| fonts.definitions().families.contains_key(&controls())) {
                ctx.add_font(FontInsert::new(
                    "controls:interface",
                    centered(face.data.clone()),
                    vec![InsertFontFamily {
                        family: controls(),
                        priority: FontPriority::Highest,
                    }],
                ));
            }
            ctx.add_font(face);
        }
    }

    /// Начертание для шрифта из документа. `None` — шрифт интерфейса.
    pub fn face(&mut self, ctx: &Context, family: Option<&str>, bold: bool, italic: bool) -> Face {
        let name = family.unwrap_or_default().trim().to_lowercase();
        if name.is_empty() && !bold && !italic {
            return Face::default();
        }
        let wanted = Wanted {
            family: name,
            bold,
            italic,
        };
        let spare = || Face {
            slant: italic,
            ..Face::default()
        };
        match self.entries.get(&wanted) {
            Some(Entry::Ready(face)) => return face.clone(),
            Some(Entry::Added(_) | Entry::Missing) => return spare(),
            None => {}
        }
        let Some(found) = &mut self.found else {
            return spare();
        };
        let spares = self.spares.get_or_insert_with(|| spares(found));
        let entry = match find(found, &wanted, "g") {
            Some(font) => {
                let label = format!("{}|{bold}|{italic}", wanted.family);
                let family = FontFamily::Name(label.as_str().into());
                let mut document = insert(label.clone(), &font, family.clone());
                // Привязка контуров к целым пикселям меняла толщину штрихов
                // скачками при плавном масштабе. Метрики и шаг букв не меняем.
                document.data.tweak.hinting = Some(false);
                ctx.add_font(document);
                for (name, data) in spares.iter() {
                    // Шрифт с занятым именем egui не добавляет и в другое
                    // семейство. Сами данные у копий общие.
                    ctx.add_font(FontInsert {
                        name: format!("{label}|{name}"),
                        data: data.clone(),
                        families: vec![InsertFontFamily {
                            family: family.clone(),
                            priority: FontPriority::Lowest,
                        }],
                    });
                }
                ctx.request_repaint();
                let axes = font.synthesis.variation_settings().iter();
                Entry::Added(Face {
                    family,
                    slant: font.synthesis.skew().is_some(),
                    coords: VariationCoords::new(
                        axes.map(|(tag, value)| (u32::from_be_bytes(tag.to_be_bytes()), *value)),
                    ),
                })
            }
            None => Entry::Missing,
        };
        self.entries.insert(wanted, entry);
        spare()
    }

    /// Имена установленных семейств для списка шрифтов.
    pub fn families(&mut self) -> Arc<[String]> {
        if let Some(names) = &self.names {
            return Arc::clone(names);
        }
        let Some(found) = &mut self.found else {
            return Arc::default();
        };
        let names = found.collection.family_names();
        let mut names: Vec<String> = names
            .filter(|name| !name.starts_with('.'))
            .map(str::to_owned)
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        let names: Arc<[String]> = names.into();
        self.names = Some(Arc::clone(&names));
        names
    }
}

/// Системная коллекция шрифтов, одна на процесс. Собирать её заново незачем,
/// а одновременное создание и освобождение коллекций роняет dwrite в Wine.
fn system_fonts() -> Collection {
    static KNOWN: Mutex<Option<Collection>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let collection = known.get_or_insert_with(|| {
        Collection::new(CollectionOptions {
            shared: true,
            system_fonts: true,
        })
    });
    collection.clone()
}

/// Чем заменить неустановленный шрифт, судя по словам в его имени. Сравниваются
/// целые слова: в «Lucida Sans Unicode» есть «code», но он не моноширинный.
fn spare_families(name: &str) -> [GenericFamily; 2] {
    let has = |wanted: &[&str]| {
        let mut words = name.split([' ', '-', '_']);
        words.any(|word| wanted.contains(&word))
    };
    let is_mono = [
        "mono",
        "monospace",
        "monospaced",
        "code",
        "courier",
        "console",
    ];
    if name.is_empty() {
        [GenericFamily::SystemUi, GenericFamily::SansSerif]
    } else if has(&is_mono) {
        [GenericFamily::Monospace, GenericFamily::SansSerif]
    } else if has(&["serif", "roman"]) && !has(&["sans"]) {
        [GenericFamily::Serif, GenericFamily::SansSerif]
    } else {
        [GenericFamily::SansSerif, GenericFamily::SystemUi]
    }
}

fn find(found: &mut Found, wanted: &Wanted, sample: &str) -> Option<QueryFont> {
    let attributes = Attributes::new(
        FontWidth::NORMAL,
        match wanted.italic {
            true => FontStyle::Italic,
            false => FontStyle::Normal,
        },
        match wanted.bold {
            true => FontWeight::BOLD,
            false => FontWeight::NORMAL,
        },
    );
    let mut names = vec![wanted.family.as_str()];
    let spare = SUBSTITUTES
        .iter()
        .find(|(name, _)| *name == wanted.family)
        .map_or(&[][..], |(_, names)| names);
    names.extend(spare);
    let generic = spare_families(&wanted.family);
    query(found, &names, &generic, attributes, sample)
}

fn query(
    found: &mut Found,
    names: &[&str],
    generic: &[GenericFamily],
    attributes: Attributes,
    sample: &str,
) -> Option<QueryFont> {
    let mut query = found.collection.query(&mut found.sources);
    let named = names.iter().filter(|name| !name.is_empty());
    let families = named.map(|name| QueryFamily::Named(name));
    query.set_families(families.chain(generic.iter().map(|family| QueryFamily::Generic(*family))));
    query.set_attributes(attributes);
    let mut best = None;
    query.matches_with(|font| {
        let has_glyphs = font.charmap().is_some_and(|map| {
            sample
                .chars()
                .all(|symbol| map.map(u32::from(symbol)).is_some())
        });
        if has_glyphs {
            best = Some(font.clone());
            return QueryStatus::Stop;
        }
        QueryStatus::Continue
    });
    best
}

fn spares(found: &mut Found) -> Vec<(String, FontData)> {
    let fonts = SPARES.iter().filter_map(|(sample, names)| {
        let font = query(found, names, &[], Attributes::default(), sample)?;
        Some(((*sample).to_owned(), data(&font)))
    });
    fonts.collect()
}

fn data(font: &QueryFont) -> FontData {
    let (blob, _) = font.blob.clone().into_raw_parts();
    match without_bitmaps((*blob).as_ref(), font.index) {
        Some(outlines) => FontData {
            index: font.index,
            ..FontData::from_owned(outlines)
        },
        None => FontData::from_blob(blob, font.index),
    }
}

fn insert(name: String, font: &QueryFont, family: FontFamily) -> FontInsert {
    FontInsert {
        name,
        data: data(font),
        families: vec![InsertFontFamily {
            family,
            priority: FontPriority::Highest,
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spare_family_follows_whole_words() {
        let first = |name| spare_families(name)[0];
        assert_eq!(first("lucida sans unicode"), GenericFamily::SansSerif);
        assert_eq!(first("source code pro"), GenericFamily::Monospace);
        assert_eq!(first("noto sans mono"), GenericFamily::Monospace);
        assert_eq!(first("ms sans serif"), GenericFamily::SansSerif);
        assert_eq!(first("noto serif"), GenericFamily::Serif);
        assert_eq!(first(""), GenericFamily::SystemUi);
    }
}
