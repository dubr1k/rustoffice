//! Запись книги Excel 97–2003. Листы собираются первыми: по ходу копятся
//! шрифты, цвета, строки и ссылки, которые стоят в начале файла.

mod cells;
mod chart;
mod checks;
mod colors;
mod draw;
mod filter;
mod fonts;
mod format;
pub(crate) mod looks;
mod loss;
mod names;
mod page;
mod prepare;
mod ranges;
mod rules;
mod scenarios;
mod sheet;
pub(crate) mod stream;
mod strings;
mod text;

use std::collections::HashSet;
use std::sync::Arc;

use ro_codecs::Limits;
use ro_codecs::bytes::Put;
use ro_compound::{Class, Node, Storage};
use ro_i18n::{Language, Phrase};
use ro_ledger::{Font, Ledger};
use ro_macros::Project;
use ro_odraw::write::{Blips, Numbers, picture_group};
use ro_sheets::SheetVisibility;

use crate::read::MACROS;
use crate::{XlsError, ids, read};
use colors::Colors;
use fonts::Fonts;
use looks::Codes;
use loss::Losses;
use names::Links;
use prepare::{Place, Prepared};
use stream::Stream;
use strings::Strings;

/// Книга Excel среди объектов Windows.
const CLASS: Class = [
    0x20, 0x08, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46,
];
/// Поток короче этого лежал бы среди мелких, а Excel ждёт его отдельно.
const MIN_STREAM: usize = 4096;
/// Кодировка строк.
const UNICODE: u16 = 1200;
const MAX_SHEETS: usize = 4000;

/// Всё, что листы добавляют к общим сведениям книги.
struct Book<'a> {
    prepared: &'a Prepared,
    links: Links,
    colors: Colors,
    fonts: Fonts,
    strings: Strings,
    losses: Losses,
    numbers: Numbers,
    blips: Blips,
}

impl Book<'_> {
    fn usual_font(&self) -> Font {
        let look = self.prepared.ledger.looks.first();
        look.map(|look| look.font.clone()).unwrap_or_default()
    }
}

/// Записывает книгу, читает её обратно и сверяет листы, значения и формулы.
/// Формулы, которые прочитались иначе, заменяются значениями.
pub fn write(
    source: &Ledger,
    macros: Option<&Arc<Project>>,
    addin_language: Language,
    limits: &Limits,
) -> Result<(Vec<u8>, Vec<Phrase>), XlsError> {
    let mut skipped = HashSet::new();
    for _ in 0..2 {
        let (bytes, ledger, losses) = attempt((source, macros), &skipped, addin_language, limits)?;
        let root = ro_compound::open(&bytes, limits).map_err(|_| XlsError::Unverified)?;
        let again = read(&root, &[]).map_err(|_| XlsError::Unverified)?;
        if !ledger.has_same_protection(&again.ledger) {
            return Err(XlsError::Protection);
        }
        if !ro_macros::says_same(macros, again.macros.as_ref()) {
            return Err(XlsError::Macros);
        }
        if ledger.has_same_content(&again.ledger)
            && ledger
                .sheets
                .iter()
                .zip(&again.ledger.sheets)
                .all(|(a, b)| a.extras.scenarios == b.extras.scenarios)
        {
            return Ok((bytes, losses.phrases()));
        }
        let different = prepare::different(&ledger, &again.ledger);
        if different.is_empty() {
            break;
        }
        skipped.extend(different);
    }
    Err(XlsError::Unverified)
}

fn attempt(
    (source, macros): (&Ledger, Option<&Arc<Project>>),
    skipped: &HashSet<Place>,
    addin_language: Language,
    limits: &Limits,
) -> Result<(Vec<u8>, Ledger, Losses), XlsError> {
    if source.sheets.is_empty() || source.sheets.len() > MAX_SHEETS {
        return Err(XlsError::TooLarge);
    }
    let mut links = Links::default();
    let mut losses = Losses::default();
    let prepared = prepare::prepare(source, skipped, &mut links, &mut losses)?;
    let usual = prepared.ledger.looks.first();
    let usual = usual.map(|look| look.font.clone()).unwrap_or_default();
    let mut book = Book {
        prepared: &prepared,
        links,
        colors: Colors::default(),
        fonts: Fonts::new(&usual),
        strings: Strings::default(),
        losses,
        numbers: Numbers::default(),
        blips: Blips::default(),
    };
    let sheets = prepared.ledger.sheets.iter().enumerate();
    let sheets: Vec<Stream> = sheets
        .map(|(index, own)| sheet::write(index, own, &mut book))
        .collect::<Result<_, _>>()?;
    let stream = book.whole(&sheets, macros, addin_language)?;
    let losses = book.losses;
    let mut root = Storage::new(CLASS);
    root.set_stream("Workbook", stream);
    if let Some(project) = macros {
        let own = ro_vba::to_storage(project, limits).map_err(|_| XlsError::Macros)?;
        root.set(MACROS, Node::Storage(own));
    }
    ro_compound::set_properties(&mut root, &prepared.ledger.properties);
    let bytes = ro_compound::write(&root, limits).map_err(|_| XlsError::TooLarge)?;
    Ok((bytes, prepared.ledger, losses))
}

/// Имя модуля книги или листа в проекте VBA.
fn code_name(name: &str, output: &mut Stream) {
    let mut data = Vec::new();
    text::long(name, 31, &mut data);
    output.put(ids::CODE_NAME, &data);
}

/// Начало потока: версия записей и что в нём лежит.
fn start(kind: u16, output: &mut Stream) {
    let mut data = Vec::new();
    for value in [0x0600, kind, 0x1FD2, 0x07CC] {
        data.put_u16(value);
    }
    data.put_u32(0xC1);
    data.put_u32(0x0306);
    output.put(ids::BOF, &data);
}

impl Book<'_> {
    /// Общие сведения и листы одним потоком.
    fn whole(
        &mut self,
        sheets: &[Stream],
        macros: Option<&Arc<Project>>,
        addin_language: Language,
    ) -> Result<Vec<u8>, XlsError> {
        let ledger = &self.prepared.ledger;
        for (index, sheet) in ledger.sheets.iter().enumerate() {
            page::names(&sheet.extras.print, index, &mut self.links);
            let filter = sheet.extras.filter.as_ref().and_then(filter::range);
            if let Some(range) = filter {
                self.links.service(names::FILTER, index, &[range]);
            }
        }
        let mut codes = Codes::default();
        let looks = looks::put(
            &ledger.looks,
            &mut self.fonts,
            &mut codes,
            &mut self.colors,
            &mut self.losses,
        );
        let mut output = Stream::default();
        start(0x05, &mut output);
        self.settings(macros, &mut output)?;
        self.fonts.put(&mut self.colors, &mut output);
        codes.put(&mut output);
        output.bytes.put(&looks.bytes);
        // Обычный стиль стоит на первом оформлении.
        output.put(ids::STYLE, &[0x00, 0x80, 0, 0xFF]);
        self.colors.put(&mut output);
        output.word(ids::NATURAL_LANGUAGE, 0);
        let mut places = Vec::new();
        for sheet in &ledger.sheets {
            // Место листа станет известно позже.
            places.push(output.bytes.len() + 4);
            let state = match sheet.visibility {
                SheetVisibility::Visible => 0,
                SheetVisibility::Hidden => 1,
                SheetVisibility::VeryHidden => 2,
            };
            let mut data = vec![0, 0, 0, 0, state, 0];
            text::short(&sheet.name, &mut data);
            output.put(ids::BOUND_SHEET, &data);
        }
        output.put(ids::COUNTRY, &[1, 0, 1, 0]);
        self.links
            .put(&mut output, addin_language, &mut self.losses);
        if !self.numbers.is_empty() {
            let list = self.blips.list();
            let data = picture_group(&self.numbers, &self.blips, &list);
            output.put(ids::DRAWING_GROUP, &data);
        }
        self.strings.put(&mut output);
        output.put(ids::EOF, &[]);
        let mut bytes = output.bytes;
        for (place, sheet) in places.into_iter().zip(sheets) {
            let start = u32::try_from(bytes.len()).map_err(|_| XlsError::TooLarge)?;
            bytes[place..place + 4].copy_from_slice(&start.to_le_bytes());
            bytes.put(&sheet.bytes);
        }
        if bytes.len() < MIN_STREAM {
            bytes.resize(MIN_STREAM, 0);
        }
        Ok(bytes)
    }

    /// Сведения до шрифтов: кодировка, окно и способ пересчёта.
    fn settings(&self, macros: Option<&Arc<Project>>, output: &mut Stream) -> Result<(), XlsError> {
        let ledger = &self.prepared.ledger;
        output.word(ids::INTERFACE, UNICODE);
        output.word(ids::MENUS, 0);
        output.put(ids::INTERFACE_END, &[]);
        // Вместо имени пользователя стоит имя программы.
        let mut writer = Vec::new();
        text::long("RustOffice", 109, &mut writer);
        writer.resize(112, b' ');
        output.put(ids::WRITE_ACCESS, &writer);
        output.word(ids::CODE_PAGE, UNICODE);
        output.word(ids::DOUBLE_STREAM, 0);
        let mut numbers = Vec::new();
        for number in 1..=ledger.sheets.len() {
            numbers.put_u16(number as u16);
        }
        output.put(ids::SHEET_NUMBERS, &numbers);
        if let Some(project) = macros {
            output.put(ids::PROJECT, &[]);
            let sheets = ledger.sheets.iter();
            let sheets: Vec<&str> = sheets.filter_map(|own| own.code_name.as_deref()).collect();
            if let Some(name) = ro_vba::own_module(project, &sheets) {
                code_name(name, output);
            }
        }
        output.word(ids::WINDOW_PROTECT, 0);
        crate::protection::book(ledger.protection.as_ref(), output)?;
        output.word(ids::SHARED_PROTECT, 0);
        output.word(ids::SHARED_PASSWORD, 0);
        let active = ledger.active.min(ledger.sheets.len() - 1) as u16;
        let mut window = Vec::new();
        // Место и размер окна, полосы прокрутки и вкладки листов.
        for value in [0, 0, 0x4000, 0x2800, 0x38, active, 0, 1, 600] {
            window.put_u16(value);
        }
        output.put(ids::WINDOW1, &window);
        output.word(ids::BACKUP, 0);
        output.word(ids::HIDE_OBJECTS, 0);
        output.word(ids::DATE_MODE, u16::from(ledger.is_1904));
        output.word(ids::PRECISION, 1);
        output.word(ids::REFRESH_ALL, 0);
        output.word(ids::BOOK_FLAGS, 0);
        Ok(())
    }
}
