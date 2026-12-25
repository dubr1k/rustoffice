//! Печать активного документа: подготовка страниц, список принтеров и очередь.

mod dialog;

use std::path::PathBuf;
use std::sync::Arc;

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use rfd::AsyncFileDialog;
use ro_documents::DocumentKind;
use ro_export::{Format, Layout, Order, PageChoice, ReviewView, Source, export};
use ro_i18n::{Language, Localize, Phrase};
#[cfg(not(target_os = "macos"))]
use ro_print::Job;
use ro_print::{Printer, Sides};
use ro_render_pdf::{Image, Renderer};
use ro_tasks::Cancel;

use crate::app::App;
use crate::export::Material;
use crate::jobs::{Report, wait};

const PREPARE: Phrase = Phrase::new("Подготовка страниц", "Preparing pages");
const SEARCH: Phrase = Phrase::new("Поиск принтеров", "Looking for printers");
#[cfg(not(target_os = "macos"))]
const PRINT: Phrase = Phrase::new("Печать", "Printing");
/// Ждать конца набора номеров страниц, чтобы не готовить файл на каждый знак.
const PAUSE: f64 = 0.6;

/// Готовые страницы. Печатаются и показываются одни и те же.
pub struct Proof {
    pdf: Arc<[u8]>,
    renderer: Renderer,
    /// Размеры страниц в пунктах.
    sizes: Vec<(f32, f32)>,
}

/// Итог фоновой работы окна печати.
pub enum Outcome {
    Printers(Result<Vec<Printer>, String>),
    Proof(u64, Result<Arc<Proof>, String>),
    /// Номер подготовки, страница и её изображение.
    Page(u64, usize, Result<Image, String>),
}

/// Что выбрано в окне и меняет сами страницы.
#[derive(Debug, Clone, Default, PartialEq)]
struct Choice {
    pages: String,
    layout: Layout,
}

enum State {
    Waiting,
    Ready(Arc<Proof>),
    Failed(String),
}

/// Открытое окно печати.
pub struct Printing {
    title: String,
    kind: DocumentKind,
    source: Source,
    review: ReviewView,
    origin: Option<PathBuf>,
    printers: Option<Result<Vec<Printer>, String>>,
    panel_failed: bool,
    printer: usize,
    copies: u16,
    sides: Sides,
    choice: Choice,
    /// Для чего готовятся или готовы страницы.
    prepared: Option<Choice>,
    /// Время кадра, после которого готовить новые страницы.
    prepare_at: f64,
    state: State,
    /// Номер подготовки: отчёты прежних больше не нужны.
    number: u64,
    cancel: Cancel,
    shown: usize,
    picture: Option<(usize, TextureHandle)>,
    drawing: Option<usize>,
}

/// Чего хочет пользователь.
enum Wish {
    Print,
    Save,
    Close,
}

impl Printing {
    fn proof(&self) -> Option<&Arc<Proof>> {
        match &self.state {
            // Выбор уже другой, а страницы ещё прежние.
            State::Ready(proof) if self.prepared.as_ref() == Some(&self.choice) => Some(proof),
            _ => None,
        }
    }

    fn chosen(&self) -> Option<&Printer> {
        self.printers.as_ref()?.as_ref().ok()?.get(self.printer)
    }
}

impl App {
    /// Открывает окно печати активного документа.
    pub(crate) fn start_printing(&mut self) {
        let Some(material) = self.material() else {
            return;
        };
        let Material {
            source,
            origin,
            stem,
            review,
        } = material;
        self.printing = Some(Printing {
            title: stem,
            kind: source.document.kind(),
            source,
            review,
            origin,
            printers: None,
            panel_failed: false,
            printer: 0,
            copies: 1,
            sides: Sides::default(),
            choice: Choice::default(),
            prepared: None,
            prepare_at: 0.0,
            state: State::Waiting,
            number: 0,
            cancel: Cancel::new(),
            shown: 0,
            picture: None,
            drawing: None,
        });
        let language = self.window.language;
        if cfg!(target_os = "macos") {
            return;
        }
        self.jobs.start(SEARCH, None, move || {
            let found = ro_print::printers();
            let found = found.map_err(|error| error.localize(language));
            Report::Printing(Outcome::Printers(found))
        });
    }

    /// Показывает окно и выполняет выбранное.
    pub(crate) fn show_printing(&mut self, ctx: &Context) {
        self.prepare_pages(ctx);
        self.draw_page();
        let Some(printing) = &mut self.printing else {
            return;
        };
        let Some(wish) = printing.show(ctx, &self.shared.kit) else {
            return;
        };
        match wish {
            Wish::Print => {
                #[cfg(target_os = "macos")]
                {
                    let Some(proof) = printing.proof() else {
                        return;
                    };
                    if ro_macos::show_print_panel(&proof.pdf, &printing.title).is_none() {
                        printing.panel_failed = true;
                        return;
                    }
                }
                #[cfg(not(target_os = "macos"))]
                self.send_to_printer();
            }
            Wish::Save => self.save_proof(),
            Wish::Close => {}
        }
        if let Some(printing) = self.printing.take() {
            printing.cancel.cancel();
        }
        self.wants_focus = true;
    }

    /// Начинает подготовку, когда выбор изменился.
    fn prepare_pages(&mut self, ctx: &Context) {
        let language = self.window.language;
        let Some(printing) = &mut self.printing else {
            return;
        };
        if printing.prepared.as_ref() == Some(&printing.choice) {
            return;
        }
        let left = printing.prepare_at - ctx.input(|input| input.time);
        if left > 0.0 {
            return ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        printing.cancel.cancel();
        printing.cancel = Cancel::new();
        printing.number += 1;
        printing.prepared = Some(printing.choice.clone());
        (printing.shown, printing.drawing, printing.picture) = (0, None, None);
        printing.state = State::Waiting;
        let pages = printing.choice.pages.trim();
        let pages = match pages.is_empty() {
            true => None,
            false => match pages.parse::<PageChoice>() {
                Ok(pages) => Some(pages),
                Err(error) => {
                    printing.state = State::Failed(error.localize(language));
                    return;
                }
            },
        };
        let order = Order {
            pages,
            layout: printing.choice.layout,
            review: printing.review,
            is_printed: true,
            ..Order::new(Format::Pdf, language)
        };
        let (source, cancel) = (printing.source.clone(), printing.cancel.clone());
        let number = printing.number;
        self.jobs.start(PREPARE, Some(cancel.clone()), move || {
            let proof = proof(source, &order, &cancel, language);
            Report::Printing(Outcome::Proof(number, proof.map(Arc::new)))
        });
    }

    /// Рисует открытую страницу в стороне от окна.
    fn draw_page(&mut self) {
        let language = self.window.language;
        let Some(printing) = &mut self.printing else {
            return;
        };
        let State::Ready(proof) = &printing.state else {
            return;
        };
        let shown = printing.shown;
        let is_drawn = printing.picture.as_ref().is_some_and(|own| own.0 == shown);
        if is_drawn || printing.drawing.is_some() {
            return;
        }
        printing.drawing = Some(shown);
        let (proof, number) = (proof.clone(), printing.number);
        self.jobs.start(PREPARE, None, move || {
            let (width, height) = proof.sizes.get(shown).copied().unwrap_or((1.0, 1.0));
            // Достаточно для чёткого предпросмотра на экране с двойной
            // плотностью.
            let scale = (dialog::PREVIEW.x * 2.0 / width).min(dialog::PREVIEW.y * 2.0 / height);
            let image = proof.renderer.page(shown, scale);
            let image = image.map_err(|error| error.localize(language));
            Report::Printing(Outcome::Page(number, shown, image))
        });
    }

    pub(crate) fn printing_report(&mut self, ctx: &Context, outcome: Outcome) {
        let Some(printing) = &mut self.printing else {
            return;
        };
        match outcome {
            Outcome::Printers(found) => {
                if let Ok(list) = &found {
                    let default = list.iter().position(|printer| printer.is_default);
                    printing.printer = default.unwrap_or(0);
                }
                printing.printers = Some(found);
            }
            Outcome::Proof(number, proof) if number == printing.number => {
                printing.state = match proof {
                    Ok(proof) => State::Ready(proof),
                    Err(reason) => State::Failed(reason),
                };
            }
            Outcome::Page(number, page, image) if number == printing.number => {
                printing.drawing = None;
                match image {
                    Ok(image) => {
                        let size = [image.width, image.height];
                        let image = ColorImage::from_rgba_unmultiplied(size, &image.pixels);
                        let name = format!("print page {page}");
                        let picture = ctx.load_texture(name, image, TextureOptions::LINEAR);
                        printing.picture = Some((page, picture));
                    }
                    Err(reason) => printing.state = State::Failed(reason),
                }
            }
            Outcome::Proof(..) | Outcome::Page(..) => {}
        }
        ctx.request_repaint();
    }

    #[cfg(not(target_os = "macos"))]
    fn send_to_printer(&mut self) {
        let language = self.window.language;
        let Some(printing) = &self.printing else {
            return;
        };
        let (Some(proof), Some(printer)) = (printing.proof(), printing.chosen()) else {
            return;
        };
        let job = Job {
            printer: printer.name.clone(),
            title: printing.title.clone(),
            pdf: proof.pdf.clone(),
            size: proof.sizes.first().copied().unwrap_or_default(),
            copies: printing.copies,
            sides: printing.sides,
        };
        let cancel = Cancel::new();
        self.jobs.start(PRINT, Some(cancel.clone()), move || {
            let done = ro_print::print(&job, &cancel);
            let done = done.map_err(|error| error.localize(language));
            let name = &job.printer;
            Report::Exported(done.map(|()| {
                ro_i18n::tr!(
                    language,
                    "Документ передан на печать: «{name}».",
                    "The document was sent to “{name}”."
                )
            }))
        });
    }

    /// Записывает показанные страницы в файл: так же устроен экспорт.
    fn save_proof(&mut self) {
        let language = self.window.language;
        let Some(printing) = &self.printing else {
            return;
        };
        let Some(proof) = printing.proof() else {
            return;
        };
        let (pdf, origin) = (proof.pdf.clone(), printing.origin.clone());
        let picked = AsyncFileDialog::new()
            .set_title(crate::export::TITLE.get(language))
            .set_file_name(format!("{}.pdf", printing.title))
            .add_filter("PDF", &["pdf"]);
        let folder = origin.as_deref().and_then(std::path::Path::parent);
        let picked = match folder {
            Some(folder) => picked.set_directory(folder),
            None => picked,
        };
        let picked = picked.save_file();
        self.jobs.start(crate::export::TITLE, None, move || {
            let Some(file) = wait(picked) else {
                return Report::Picked(Vec::new());
            };
            let target = crate::export::named(file.path(), Format::Pdf);
            let done =
                ro_shell::store_export(file.path(), &target, &pdf, origin.as_deref(), language);
            Report::Exported(done.map(|()| crate::export::summary(&[target], false, language)))
        });
    }
}

fn proof(
    source: Source,
    order: &Order,
    cancel: &Cancel,
    language: Language,
) -> Result<Proof, String> {
    let done = export(source, order, cancel, &|_, _| {});
    let done = done.map_err(|error| error.localize(language))?;
    let pdf: Arc<[u8]> = done
        .files
        .into_iter()
        .next()
        .map(|file| file.bytes)
        .unwrap_or_default()
        .into();
    let read = || {
        let renderer = Renderer::open(pdf.clone())?;
        let sizes = (0..renderer.page_count()).map(|page| renderer.size(page));
        let sizes = sizes.collect::<Result<Vec<_>, _>>()?;
        Ok((renderer, sizes))
    };
    let read: Result<_, ro_render_pdf::RenderError> = read();
    let (renderer, sizes) = read.map_err(|error| error.localize(language))?;
    Ok(Proof {
        pdf,
        renderer,
        sizes,
    })
}
