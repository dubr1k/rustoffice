//! Печать в Windows: страницы PDF рисует RustOffice, принтер получает точки.

use std::mem::size_of;

use ro_i18n::{Language, Localize};
use ro_render_pdf::{Image, Renderer, Sheet};
use ro_tasks::Cancel;
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateDCW, DEVMODEW, DIB_RGB_COLORS, DM_COLLATE, DM_COPIES,
    DM_DUPLEX, DM_IN_BUFFER, DM_ORIENTATION, DM_OUT_BUFFER, DM_PAPERSIZE, DMCOLLATE_TRUE,
    DMDUP_HORIZONTAL, DMDUP_SIMPLEX, DMDUP_VERTICAL, DMORIENT_LANDSCAPE, DMORIENT_PORTRAIT,
    DeleteDC, GET_DEVICE_CAPS_INDEX, GetDeviceCaps, HALFTONE, HDC, HORZRES, LOGPIXELSX, LOGPIXELSY,
    PHYSICALHEIGHT, PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH, SRCCOPY, SetStretchBltMode,
    StretchDIBits, VERTRES,
};
use windows::Win32::Graphics::Printing::{
    ClosePrinter, DocumentPropertiesW, EnumPrintersW, GetDefaultPrinterW, OpenPrinterW,
    PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_HANDLE, PRINTER_INFO_4W,
};
use windows::Win32::Storage::Xps::{
    AbortDoc, DC_COPIES, DOCINFOW, DeviceCapabilitiesW, EndDoc, EndPage, StartDocW, StartPage,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use crate::{Job, Paper, PrintError, Printer, Sides};

/// Плотнее печатать точки незачем, а память растёт квадратично.
const MAX_DPI: f32 = 600.0;
const MAX_PIXELS: f32 = 36.0 * 1024.0 * 1024.0;
const MAX_SIDE: f32 = 16_000.0;

/// Последняя ошибка системы с её пояснением.
fn failure() -> PrintError {
    PrintError::Refused(windows::core::Error::from_thread().message())
}

pub(crate) fn printers() -> Result<Vec<Printer>, PrintError> {
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let (mut needed, mut count) = (0, 0);
    // SAFETY: без буфера функция только сообщает его размер через ссылки на
    // живые переменные. Ошибка «мало места» здесь ожидаема.
    let _ = unsafe { EnumPrintersW(flags, PCWSTR::null(), 4, None, &mut needed, &mut count) };
    if needed == 0 {
        return Ok(Vec::new());
    }
    // Буфер из u64 выровнен для записей с указателями.
    let mut buffer = vec![0u64; (needed as usize).div_ceil(size_of::<u64>())];
    let length = buffer.len() * size_of::<u64>();
    // SAFETY: тот же участок памяти в байтах. Пока срез жив, `buffer` не
    // используется.
    let bytes = unsafe { std::slice::from_raw_parts_mut(buffer.as_mut_ptr().cast(), length) };
    // SAFETY: размер буфера передаёт сам срез.
    let done = unsafe {
        EnumPrintersW(
            flags,
            PCWSTR::null(),
            4,
            Some(bytes),
            &mut needed,
            &mut count,
        )
    };
    done.map_err(|error| PrintError::Refused(error.message()))?;
    let default = default_printer();
    let records = buffer.as_ptr().cast::<PRINTER_INFO_4W>();
    let names = (0..count as usize).map(|index| {
        // SAFETY: функция записала в начало буфера `count` записей этого вида.
        // Строки, на которые они указывают, лежат в том же живом буфере и
        // заканчиваются нулём.
        unsafe { (*records.add(index)).pPrinterName.to_string() }.unwrap_or_default()
    });
    Ok(names
        .filter(|name| !name.is_empty())
        .map(|name| Printer {
            is_default: default.as_ref() == Some(&name),
            name,
        })
        .collect())
}

fn default_printer() -> Option<String> {
    let mut length = 0;
    // SAFETY: без буфера функция сообщает только нужную длину.
    let _ = unsafe { GetDefaultPrinterW(None, &mut length) };
    let mut buffer = vec![0u16; length as usize];
    if buffer.is_empty() {
        return None;
    }
    // SAFETY: в буфере `length` знаков, столько же названо функции.
    let is_known = unsafe { GetDefaultPrinterW(Some(PWSTR(buffer.as_mut_ptr())), &mut length) };
    let end = buffer.iter().position(|symbol| *symbol == 0)?;
    let name = String::from_utf16_lossy(&buffer[..end]);
    is_known.as_bool().then_some(name)
}

/// Открытый принтер. Закрывается сам.
struct Handle(PRINTER_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: значение получено от OpenPrinterW и закрывается один раз.
        let _ = unsafe { ClosePrinter(self.0) };
    }
}

/// Настройки задания. За известными полями драйвер хранит свои, поэтому размер
/// называет он сам.
struct Settings(Vec<u64>);

impl Settings {
    fn of(job: &Job, name: &HSTRING, copies: i16) -> Result<Self, PrintError> {
        let mut handle = PRINTER_HANDLE::default();
        // SAFETY: имя заканчивается нулём, ссылка на `handle` жива.
        unsafe { OpenPrinterW(name, &mut handle, None) }
            .map_err(|error| PrintError::Refused(error.message()))?;
        let handle = Handle(handle);
        // SAFETY: при нулевом режиме функция возвращает размер настроек.
        let size = unsafe { DocumentPropertiesW(None, handle.0, name, None, None, 0) };
        let size = usize::try_from(size).map_err(|_| failure())?;
        let size = size.max(size_of::<DEVMODEW>());
        let mut own = Self(vec![0; size.div_ceil(size_of::<u64>())]);
        let mode = own.0.as_mut_ptr().cast::<DEVMODEW>();
        // SAFETY: буфер не меньше размера, который назвал драйвер, и выровнен.
        let done =
            unsafe { DocumentPropertiesW(None, handle.0, name, Some(mode), None, DM_OUT_BUFFER.0) };
        if done < 0 {
            return Err(failure());
        }
        // SAFETY: драйвер заполнил запись, других ссылок на буфер нет. Поля
        // объединения — обычные числа, любое их значение допустимо.
        unsafe {
            let mode = &mut *mode;
            let paper = &mut mode.Anonymous1.Anonymous1;
            let is_wide = job.size.0 > job.size.1;
            paper.dmOrientation = match is_wide {
                true => DMORIENT_LANDSCAPE as i16,
                false => DMORIENT_PORTRAIT as i16,
            };
            mode.dmFields |= DM_ORIENTATION;
            if let Some(known) = Paper::of(job.size) {
                paper.dmPaperSize = known.code;
                mode.dmFields |= DM_PAPERSIZE;
            }
            paper.dmCopies = copies;
            mode.dmCollate = DMCOLLATE_TRUE;
            mode.dmDuplex = match job.sides {
                Sides::One => DMDUP_SIMPLEX,
                Sides::LongEdge => DMDUP_VERTICAL,
                Sides::ShortEdge => DMDUP_HORIZONTAL,
            };
            mode.dmFields |= DM_COPIES | DM_COLLATE | DM_DUPLEX;
        }
        // Драйвер исправляет сочетания, которых принтер не умеет.
        // SAFETY: читать и писать одну и ту же запись функция разрешает.
        let done = unsafe {
            let both = (DM_IN_BUFFER | DM_OUT_BUFFER).0;
            DocumentPropertiesW(None, handle.0, name, Some(mode), Some(mode), both)
        };
        if done < 0 {
            return Err(failure());
        }
        Ok(own)
    }

    fn as_ptr(&self) -> *const DEVMODEW {
        self.0.as_ptr().cast()
    }
}

/// Поверхность принтера. Удаляется сама.
struct Canvas(HDC);

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: значение получено от CreateDCW и удаляется один раз.
        let _ = unsafe { DeleteDC(self.0) };
    }
}

/// Место страницы в точках принтера от угла печатаемой области.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

/// Лист принтера в его точках.
#[derive(Debug, Clone, Copy)]
struct Surface {
    dpi: (f32, f32),
    /// Лист целиком.
    paper: (f32, f32),
    /// Отступ печатаемой области и её размер.
    offset: (f32, f32),
    room: (f32, f32),
}

impl Surface {
    fn is_wide(self) -> bool {
        self.paper.0 / self.dpi.0 > self.paper.1 / self.dpi.1
    }

    /// Страница своего размера ложится на лист точно, другая вписывается в
    /// печатаемую область.
    fn place(self, size: (f32, f32)) -> Place {
        let own = (size.0 / 72.0 * self.dpi.0, size.1 / 72.0 * self.dpi.1);
        let is_near = |one: f32, other: f32, dpi: f32| (one - other).abs() <= dpi / 24.0;
        if is_near(own.0, self.paper.0, self.dpi.0) && is_near(own.1, self.paper.1, self.dpi.1) {
            return Place {
                left: -self.offset.0.round() as i32,
                top: -self.offset.1.round() as i32,
                width: self.paper.0.round() as i32,
                height: self.paper.1.round() as i32,
            };
        }
        let scale = (self.room.0 / own.0.max(1.0)).min(self.room.1 / own.1.max(1.0));
        let (width, height) = (own.0 * scale, own.1 * scale);
        Place {
            left: ((self.room.0 - width) / 2.0).round() as i32,
            top: ((self.room.1 - height) / 2.0).round() as i32,
            width: width.round() as i32,
            height: height.round() as i32,
        }
    }
}

impl Canvas {
    fn open(name: &HSTRING, settings: &Settings) -> Result<Self, PrintError> {
        // SAFETY: имя и настройки живы до конца вызова, настройки заполнил
        // драйвер этого же принтера.
        let canvas = unsafe {
            CreateDCW(
                windows::core::w!("WINSPOOL"),
                name,
                PCWSTR::null(),
                Some(settings.as_ptr()),
            )
        };
        match canvas.is_invalid() {
            true => Err(failure()),
            false => Ok(Self(canvas)),
        }
    }

    fn surface(&self) -> Surface {
        let get = |index: GET_DEVICE_CAPS_INDEX| {
            // SAFETY: поверхность открыта, функция только читает её свойства.
            (unsafe { GetDeviceCaps(Some(self.0), index) }).max(0) as f32
        };
        Surface {
            dpi: (get(LOGPIXELSX).max(1.0), get(LOGPIXELSY).max(1.0)),
            paper: (get(PHYSICALWIDTH), get(PHYSICALHEIGHT)),
            offset: (get(PHYSICALOFFSETX), get(PHYSICALOFFSETY)),
            room: (get(HORZRES), get(VERTRES)),
        }
    }

    fn draw(&self, image: &Image, place: Place) -> Result<(), PrintError> {
        let (width, height) = (image.width as i32, image.height as i32);
        let bits = rows(image);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: height,
                biPlanes: 1,
                biBitCount: 24,
                biSizeImage: bits.len() as u32,
                ..BITMAPINFOHEADER::default()
            },
            ..BITMAPINFO::default()
        };
        // SAFETY: `bits` содержит `height` строк по `width` точек, как описано
        // в `info`, и живёт до конца вызова.
        let done = unsafe {
            SetStretchBltMode(self.0, HALFTONE);
            StretchDIBits(
                self.0,
                place.left,
                place.top,
                place.width,
                place.height,
                0,
                0,
                width,
                height,
                Some(bits.as_ptr().cast()),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            )
        };
        if done <= 0 { Err(failure()) } else { Ok(()) }
    }
}

/// Точки в порядке Windows: строки снизу вверх, синий первым, длина строки
/// кратна четырём байтам.
fn rows(image: &Image) -> Vec<u8> {
    let stride = (image.width * 3).next_multiple_of(4);
    let mut output = Vec::with_capacity(stride * image.height);
    for row in image.pixels.chunks_exact((image.width * 4).max(1)).rev() {
        let start = output.len();
        for [red, green, blue, _] in row.as_chunks::<4>().0 {
            output.extend([*blue, *green, *red]);
        }
        output.resize(start + stride, 0);
    }
    output
}

pub(crate) fn print(job: &Job, cancel: &Cancel) -> Result<(), PrintError> {
    let page = |error: ro_render_pdf::RenderError| {
        // Язык окна здесь неизвестен: пояснение показывается как есть.
        PrintError::Page(error.localize(Language::English))
    };
    let renderer = Renderer::open(job.pdf.clone()).map_err(page)?;
    let name = HSTRING::from(&job.printer);
    // SAFETY: имя заканчивается нулём, без буфера функция возвращает число.
    let limit = unsafe { DeviceCapabilitiesW(&name, PCWSTR::null(), DC_COPIES, None, None) };
    // Копии, которых принтер не делает сам, отправляются отдельными
    // документами: иначе вторая копия начиналась бы на обороте первой.
    let own = match limit >= i32::from(job.copies) {
        true => job.copies as i16,
        false => 1,
    };
    let settings = Settings::of(job, &name, own)?;
    let canvas = Canvas::open(&name, &settings)?;
    for _ in 0..job.copies / own as u16 {
        document(job, &canvas, &renderer, cancel)?;
    }
    Ok(())
}

/// Начатый документ. Без `finish` он снимается с печати.
struct Document<'a> {
    canvas: &'a Canvas,
    is_done: bool,
}

impl Drop for Document<'_> {
    fn drop(&mut self) {
        if !self.is_done {
            // SAFETY: документ на этой поверхности начат и не закончен.
            unsafe { AbortDoc(self.canvas.0) };
        }
    }
}

fn document(
    job: &Job,
    canvas: &Canvas,
    renderer: &Renderer,
    cancel: &Cancel,
) -> Result<(), PrintError> {
    let title = HSTRING::from(&job.title);
    let info = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: PCWSTR(title.as_ptr()),
        ..DOCINFOW::default()
    };
    // SAFETY: запись и строка в ней живут до конца вызова.
    if unsafe { StartDocW(canvas.0, &info) } <= 0 {
        return Err(failure());
    }
    let mut document = Document {
        canvas,
        is_done: false,
    };
    let surface = canvas.surface();
    for index in 0..renderer.page_count() {
        cancel.check()?;
        let (image, size) = page(renderer, index, surface)?;
        // SAFETY: документ начат, страницы открываются и закрываются по одной.
        if unsafe { StartPage(canvas.0) } <= 0 {
            return Err(failure());
        }
        canvas.draw(&image, surface.place(size))?;
        // SAFETY: страница начата выше.
        if unsafe { EndPage(canvas.0) } <= 0 {
            return Err(failure());
        }
    }
    // SAFETY: документ начат, все страницы закрыты.
    if unsafe { EndDoc(canvas.0) } <= 0 {
        return Err(failure());
    }
    document.is_done = true;
    Ok(())
}

/// Рисует страницу и поворачивает её, если лист лежит иначе. Размер — в
/// пунктах после поворота.
fn page(
    renderer: &Renderer,
    index: usize,
    surface: Surface,
) -> Result<(Image, (f32, f32)), PrintError> {
    let failed =
        |error: ro_render_pdf::RenderError| PrintError::Page(error.localize(Language::English));
    let (mut width, mut height) = renderer.size(index).map_err(failed)?;
    let mut sheet = Sheet::from(index);
    if (width > height) != surface.is_wide() && width != height {
        sheet.turns = 1;
        (width, height) = (height, width);
    }
    let density = (surface.dpi.0.min(MAX_DPI) / 72.0)
        .min((MAX_PIXELS / (width * height).max(1.0)).sqrt())
        .min(MAX_SIDE / width.max(height).max(1.0));
    let image = renderer.page(sheet, density).map_err(failed)?;
    Ok((image, (width, height)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const A4: Surface = Surface {
        dpi: (300.0, 300.0),
        paper: (2480.0, 3508.0),
        offset: (50.0, 60.0),
        room: (2380.0, 3388.0),
    };

    #[test]
    fn own_paper_keeps_the_size() {
        let place = A4.place((595.28, 841.89));
        assert_eq!((place.left, place.top, place.width), (-50, -60, 2480));
        let slide = A4.place((540.0, 960.0));
        assert_eq!(slide.top, 0);
        assert!(slide.left > 0 && slide.height == 3388);
    }

    #[test]
    fn rows_are_flipped_and_padded() {
        let image = Image {
            width: 1,
            height: 2,
            pixels: vec![1, 2, 3, 255, 4, 5, 6, 255],
        };
        assert_eq!(rows(&image), [6, 5, 4, 0, 3, 2, 1, 0]);
    }
}
