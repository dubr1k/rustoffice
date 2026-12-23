//! Исходник, страницы или то и другое рядом.

use egui::{Rect, Response, Stroke, Ui, pos2};
use ro_latex::Tone;
use ro_markdown_view::{Grammar, Ink, SourceView};
use ro_source::SourceSession;
use ro_view_kit::Kit;
use ro_writer::{Position, Selection, WriterSession};
use ro_writer_view::WriterView;

use crate::map::{PageMap, PagePlace};

/// Уже этого страница рядом с исходником не читается.
const LEAST: f32 = 700.0;

static LATEX: Grammar = Grammar {
    id: "latex",
    inks: |text| {
        let tones = ro_latex::highlight(text).into_iter();
        tones.map(|(range, tone)| (range, ink(tone))).collect()
    },
    prose: ro_latex::prose,
    enter: ro_latex::enter,
    step: "  ",
};

fn ink(tone: Tone) -> Ink {
    match tone {
        Tone::Command => Ink::Command,
        Tone::Title => Ink::Title,
        Tone::Name => Ink::Name,
        Tone::Math => Ink::Formula,
        Tone::Mark => Ink::Mark,
        Tone::Comment => Ink::Comment,
        Tone::Verbatim => Ink::Code,
    }
}

/// Что показано в окне.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Source,
    Split,
    Pages,
}

/// Вид одного файла.
pub struct LatexView {
    pub mode: Mode,
    source: SourceView,
    pages: WriterView,
    map: PageMap,
    /// Место каретки, к которому страницы уже прокручены.
    followed: Option<usize>,
}

impl Default for LatexView {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            source: SourceView::new(&LATEX),
            pages: WriterView::default(),
            map: PageMap::default(),
            followed: None,
        }
    }
}

/// Собранный документ для показа.
pub struct Paper<'a, 'b> {
    pub session: &'a mut WriterSession,
    /// Отдаёт рисунок по имени части файла.
    pub resource: &'a dyn Fn(&str) -> Option<&'b [u8]>,
}

pub struct LatexShown {
    /// Область документа. К ней окно привязывает контекстное меню.
    pub response: Response,
    pub error: Option<String>,
    /// Место имени, по которому щёлкнули с Ctrl или Command.
    pub asked: Option<usize>,
    /// Адрес ссылки на странице.
    pub link: Option<String>,
    /// Место в исходнике, из которого взят абзац на странице.
    pub place: Option<PagePlace>,
}

impl LatexView {
    pub fn cancel_composition(&mut self) {
        self.source.cancel_composition();
    }

    /// Ставит новые страницы. Прокрутка остаётся прежней.
    pub fn set_map(&mut self, map: PageMap) {
        self.map = map;
        self.followed = None;
    }

    /// Показывает файл. `waiting` — что сказать, пока страниц нет.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &mut SourceSession,
        (zoom, editable): (f32, bool),
        paper: Option<Paper<'_, '_>>,
        waiting: &str,
    ) -> LatexShown {
        let whole = ui.max_rect();
        let mode = match self.mode {
            Mode::Split if whole.width() < LEAST => Mode::Source,
            mode => mode,
        };
        let middle = whole.center().x.round();
        let (left, right) = match mode {
            Mode::Source => (Some(whole), None),
            Mode::Pages => (None, Some(whole)),
            Mode::Split => (
                Some(Rect::from_min_max(whole.min, pos2(middle, whole.bottom()))),
                Some(Rect::from_min_max(pos2(middle, whole.top()), whole.max)),
            ),
        };
        let (mut response, mut error, mut asked) = (None, None, None);
        if let Some(area) = left {
            let builder = egui::UiBuilder::new().max_rect(area).id_salt("source");
            let mut child = ui.new_child(builder);
            let shown = self.source.show(&mut child, kit, session, zoom, editable);
            (response, error, asked) = (Some(shown.response), shown.error, shown.asked);
        }
        let (mut link, mut place) = (None, None);
        if let Some(area) = right {
            let builder = egui::UiBuilder::new().max_rect(area).id_salt("pages");
            let mut child = ui.new_child(builder);
            child.set_clip_rect(area.intersect(ui.clip_rect()));
            let head = session.selection().head;
            match paper {
                Some(Paper { session, resource }) => {
                    if self.followed.replace(head) != Some(head)
                        && let Some(paragraph) = self.map.paragraph(head)
                    {
                        let start = Position {
                            paragraph,
                            offset: 0,
                        };
                        session.select(Selection::caret(start));
                    }
                    let shown = self
                        .pages
                        .show(&mut child, kit, session, zoom, false, resource);
                    let is_asked =
                        shown.response.clicked() && ui.input(|input| input.modifiers.command);
                    link = shown.link;
                    if is_asked && link.is_none() {
                        let paragraph = session.selection().head.paragraph;
                        place = self.map.place(session.model(), paragraph);
                    }
                    response.get_or_insert(shown.response);
                }
                None => {
                    child.painter().rect_filled(area, 0.0, kit.colors.canvas);
                    child.centered_and_justified(|ui| ui.weak(waiting));
                }
            }
            if mode == Mode::Split {
                let line = Stroke::new(1.0, kit.colors.border);
                ui.painter().vline(middle, whole.y_range(), line);
            }
        }
        LatexShown {
            response: response.unwrap_or_else(|| ui.response()),
            error,
            asked,
            link,
            place,
        }
    }
}
