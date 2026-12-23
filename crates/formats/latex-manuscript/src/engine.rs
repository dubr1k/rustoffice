//! Главный цикл: читает знаки и раздаёт команды тем, кто их знает.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ro_manuscript::{
    Align, Block, Break, Leading, List, Note, NoteKind, Paragraph, ParagraphLook, Piece, Section,
    TextLook,
};
use ro_properties::Properties;

use crate::algorithm::Steps;
use crate::cite::Cites;
use crate::color::Colors;
use crate::count::{Counter, Digits};
use crate::define::{Definition, Definitions, Shape, filled};
use crate::faces::Faces;
use crate::floats::Float;
use crate::flow::{Flow, Item};
use crate::measure::twips;
use crate::page::Page;
use crate::refs::Labels;
use crate::terms::Terms;
use crate::token::{Kind, Place, Token};
use crate::words::Tongue;
use crate::{Notice, NoticeKind, Options, Supply};

/// Замечаний ко всему документу.
const MAX_NOTICES: usize = 200;

/// То, что возвращается к прежнему значению в конце группы.
#[derive(Clone)]
pub(crate) struct Scope {
    /// Окружение, которое открыло группу. Пустое имя — просто скобки.
    pub name: Rc<str>,
    pub look: TextLook,
    pub align: Option<Align>,
    /// Отступы абзацев в двадцатых долях пункта.
    pub start: i32,
    pub end: i32,
    /// Отступ первой строки, если он не как у обычного текста.
    pub first: Option<i32>,
    /// Ширина колонки.
    pub width: i32,
    pub tongue: Tongue,
    /// Номер, на который укажет метка, и его счётчик.
    pub mark: Option<(String, Rc<str>)>,
    /// Вложенность нумерованных и маркированных списков.
    pub numbered: usize,
    pub bulleted: usize,
    pub is_verse: bool,
    /// Рисунок или таблица с подписью, внутри которых стоит текст.
    pub float: Option<Float>,
    /// Группа собирает часть, которая встанет рядом с другими.
    pub is_panel: bool,
    /// Строки алгоритма.
    pub steps: Option<Steps>,
    /// Аргументы окружения: они бывают нужны и в его конце.
    pub arguments: Rc<Vec<Vec<Token>>>,
}

pub(crate) enum Undo {
    Macro(Rc<str>, Option<Rc<Definition>>),
    Environment(Rc<str>, Option<Rc<Definition>>),
    Length(Rc<str>, Option<f64>),
}

struct Saved {
    scope: Scope,
    undo: Vec<Undo>,
}

/// Место, куда нужно поставить оглавление или список подписей.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Contents {
    Headings(u8),
    Captions(String),
}

pub(crate) struct Engine<'a> {
    pub supply: &'a dyn Supply,
    pub options: &'a Options,
    pub mouth: crate::mouth::Mouth,
    pub scope: Scope,
    saved: Vec<Saved>,
    pub undo: Vec<Undo>,
    pub macros: Definitions,
    environments: Definitions,
    pub flags: HashMap<Rc<str>, bool>,
    pub counters: HashMap<Rc<str>, Counter>,
    pub lengths: HashMap<Rc<str>, f64>,
    pub packages: Vec<String>,
    pub colors: Colors,
    pub faces: Faces,
    pub page: Page,
    pub labels: Labels<'a>,
    pub flow: Flow,
    /// Сколько частей собирается внутри других.
    pub depth: usize,
    pub in_body: bool,
    pub is_over: bool,
    /// Уровни и виды номеров в отметке списка, пока собирается её шаблон.
    pub template: Option<Vec<(usize, Digits)>>,
    /// Знак, который сейчас читается.
    pub place: Place,
    pub places: Vec<Place>,
    pub files: Vec<String>,
    /// Файлы стилей: их внутренние команды замечаний не вызывают.
    pub styles: HashSet<u32>,
    pub notices: Vec<Notice>,
    pub lists: Vec<List>,
    pub notes: Vec<Note>,
    pub sections: Vec<Section>,
    pub contents: Vec<(usize, Contents)>,
    pub properties: Properties,
    /// Тексты `\title`, `\author` и других частей титула.
    pub front: HashMap<Rc<str>, Vec<Token>>,
    pub open_lists: Vec<crate::lists::OpenList>,
    /// Последний номер списка: с него продолжает `resume`.
    pub last_number: i64,
    /// Промежутков между пунктами нет во всём документе.
    pub is_compact: bool,
    /// Метки и номер строки формулы, которая сейчас читается.
    pub row: crate::formula::RowMarks,
    /// Номер подчинённых уравнений: `2` в `2а`.
    pub parent: Option<(String, i64)>,
    /// Текст вокруг частей, которые сейчас собираются.
    pub outer: Vec<Flow>,
    /// Знак между номером и текстом подписи.
    pub separator: &'static str,
    /// Последние номера подписей по счётчикам.
    pub last_captions: HashMap<Rc<str>, i64>,
    /// Свои виды столбцов: число аргументов и описание.
    pub columns: HashMap<char, (usize, Vec<Token>)>,
    /// Папки с рисунками.
    pub picture_folders: Vec<String>,
    pub cites: Cites,
    pub terms: Terms,
}

impl<'a> Engine<'a> {
    pub fn new(supply: &'a dyn Supply, options: &'a Options, labels: Labels<'a>) -> Self {
        let lengths = crate::measure::LENGTHS.iter();
        let scope = Scope {
            name: "".into(),
            look: TextLook::default(),
            align: None,
            start: 0,
            end: 0,
            first: None,
            width: twips(345.0),
            tongue: Tongue::English,
            mark: None,
            numbered: 0,
            bulleted: 0,
            is_verse: false,
            float: None,
            is_panel: false,
            steps: None,
            arguments: Rc::default(),
        };
        Self {
            supply,
            options,
            mouth: crate::mouth::Mouth::new(),
            scope,
            saved: Vec::new(),
            undo: Vec::new(),
            macros: HashMap::new(),
            environments: HashMap::new(),
            flags: HashMap::new(),
            counters: HashMap::new(),
            lengths: lengths
                .map(|(name, value)| ((*name).into(), *value))
                .collect(),
            packages: Vec::new(),
            colors: Colors::default(),
            faces: Faces::default(),
            page: Page::default(),
            labels,
            flow: Flow::default(),
            depth: 0,
            in_body: false,
            is_over: false,
            template: None,
            place: Place::default(),
            places: Vec::new(),
            files: Vec::new(),
            styles: HashSet::new(),
            notices: Vec::new(),
            lists: Vec::new(),
            notes: Vec::new(),
            sections: Vec::new(),
            contents: Vec::new(),
            properties: Properties::default(),
            front: HashMap::new(),
            open_lists: Vec::new(),
            last_number: 0,
            is_compact: false,
            row: Default::default(),
            parent: None,
            outer: Vec::new(),
            separator: crate::floats::SEPARATOR,
            last_captions: HashMap::new(),
            columns: HashMap::new(),
            picture_folders: Vec::new(),
            cites: Cites::default(),
            terms: Terms::default(),
        }
    }

    /// Собирает прочитанное до конца или до границы отдельной части.
    pub fn run(&mut self) {
        while let Some(token) = self.next() {
            if token.kind == Kind::Stop {
                return;
            }
            self.act(token);
        }
    }

    fn act(&mut self, token: Token) {
        // Вставка из файла стиля не должна уводить от места в тексте.
        if !self.styles.contains(&token.place.file) {
            self.place = token.place;
        }
        match token.kind {
            Kind::Char(symbol) => self.character(symbol),
            Kind::Space => {
                if self.in_body {
                    self.flow.space(&self.scope.look);
                }
            }
            Kind::Par => self.end_paragraph(),
            Kind::Open => self.open(""),
            Kind::Close | Kind::Leave => self.close(),
            Kind::Math => self.dollar(),
            Kind::Sup => self.write("^"),
            Kind::Sub => self.write("_"),
            Kind::Hash => self.write("#"),
            Kind::Cell | Kind::Parameter(_) | Kind::Stop => {}
            Kind::Command(_) => self.command(&token),
        }
    }

    fn command(&mut self, token: &Token) {
        if self.expand(token) {
            return;
        }
        if let Some(name) = token.name() {
            let name = name.clone();
            if !self.built_in(&name) {
                self.unknown(&name);
            }
        }
    }

    pub(crate) fn built_in(&mut self, name: &str) -> bool {
        match name {
            "begin" => self.begin(),
            "end" => self.end(),
            "\\" | "newline" | "tabularnewline" => {
                if name == "\\" {
                    self.star();
                    if let Some(space) = self.optional() {
                        self.flow.before += twips(self.amount(&space));
                    }
                }
                self.break_line();
            }
            "par" => self.end_paragraph(),
            "bgroup" | "begingroup" => self.open(""),
            "egroup" | "endgroup" => self.close(),
            _ => {
                return self.text_command(name)
                    || self.face_command(name)
                    || self.structure_command(name)
                    || self.formula_command(name)
                    || self.float_command(name)
                    || self.picture_command(name)
                    || self.table_command(name)
                    || self.cite_command(name)
                    || self.term_command(name)
                    || self.unit_command(name)
                    || self.algorithm_command(name)
                    || self.ref_command(name)
                    || self.list_command(name)
                    || self.space_command(name)
                    || self.define_command(name)
                    || self.count_command(name)
                    || self.color_command(name)
                    || self.page_command(name)
                    || self.file_command(name)
                    || self.branch_command(name)
                    || self.measure_command(name)
                    || self.quiet_command(name);
            }
        }
        true
    }

    fn unknown(&mut self, name: &str) {
        // Настройка неизвестной команды читателю не нужна.
        self.optional();
        self.notice(NoticeKind::Command(name.to_owned()));
    }

    /// Каждое замечание появляется один раз, у первого места.
    pub fn notice(&mut self, kind: NoticeKind) {
        let is_known = self.notices.iter().any(|own| own.kind == kind);
        let is_quiet = self
            .mouth
            .files()
            .last()
            .is_some_and(|own| self.styles.contains(&own));
        if !is_known && !is_quiet && self.notices.len() < MAX_NOTICES {
            let place = self.place;
            self.notices.push(Notice { kind, place });
        }
    }

    pub fn stop_endless(&mut self) {
        self.notice(NoticeKind::Endless);
        self.is_over = true;
    }

    // Группы и окружения.

    pub fn open(&mut self, name: &str) {
        let mut scope = self.scope.clone();
        scope.name = name.into();
        scope.is_panel = false;
        scope.arguments = Rc::default();
        let scope = std::mem::replace(&mut self.scope, scope);
        let undo = std::mem::take(&mut self.undo);
        self.saved.push(Saved { scope, undo });
    }

    pub fn close(&mut self) {
        if self.saved.is_empty() {
            return;
        }
        let panel = self.scope.is_panel.then(|| self.finish_panel());
        let Some(saved) = self.saved.pop() else {
            return;
        };
        self.scope = saved.scope;
        for undo in std::mem::replace(&mut self.undo, saved.undo)
            .into_iter()
            .rev()
        {
            match undo {
                Undo::Macro(name, own) => restore(&mut self.macros, name, own),
                Undo::Environment(name, own) => restore(&mut self.environments, name, own),
                Undo::Length(name, own) => restore(&mut self.lengths, name, own),
            }
        }
        if let Some(panel) = panel {
            self.add_panel(panel);
        }
    }

    pub fn level(&self) -> usize {
        self.saved.len()
    }

    /// Закрывает группы, которые открыла отдельная часть.
    pub fn close_to(&mut self, level: usize) {
        while self.saved.len() > level {
            self.close();
        }
    }

    /// Закрывает группы, которые документ забыл закрыть.
    pub fn close_all(&mut self) {
        while !self.saved.is_empty() {
            self.close();
        }
    }

    pub fn define(&mut self, name: Rc<str>, own: Definition) {
        let before = self.macros.insert(name.clone(), Rc::new(own));
        self.undo.push(Undo::Macro(name, before));
    }

    /// Команда без аргументов.
    pub fn define_plain(&mut self, name: &str, body: Vec<Token>) {
        let shape = Shape::List(Vec::new());
        let body = body.into();
        self.define(name.into(), Definition::Macro { shape, body });
    }

    pub fn define_environment(&mut self, name: Rc<str>, own: Rc<Definition>) {
        let before = self.environments.insert(name.clone(), own);
        self.undo.push(Undo::Environment(name, before));
    }

    fn begin(&mut self) {
        let name = self.name();
        if name == "document" {
            return self.start_document();
        }
        self.open(&name);
        let own = self.environments.get(&*name).cloned();
        match own.as_deref() {
            Some(Definition::Environment { shape, begin, .. }) => {
                let arguments = self.arguments(shape);
                let body = filled(begin, &arguments, self.place);
                self.scope.arguments = Rc::new(arguments);
                self.mouth.push(body);
            }
            Some(Definition::Theorem(theorem)) => self.begin_theorem(theorem),
            _ => {
                if !self.begin_known(&name) {
                    self.notice(NoticeKind::Environment(name));
                }
            }
        }
    }

    fn begin_known(&mut self, name: &str) -> bool {
        self.begin_formula(name)
            || self.begin_list(name)
            || self.begin_structure(name)
            || self.begin_page(name)
            || self.begin_float(name)
            || self.begin_table(name)
            || self.begin_cites(name)
            || self.begin_algorithm(name)
            || self.begin_drawing(name)
            || self.begin_verbatim(name)
    }

    fn end(&mut self) {
        let name = self.name();
        if name == "document" {
            self.is_over = self.depth == 0;
            return;
        }
        // Лишний конец пропускается, забытый — подразумевается.
        let mut outer = self.saved.iter().rev().map(|saved| &saved.scope.name);
        let is_open = *self.scope.name == *name || outer.any(|own| **own == *name);
        if !is_open {
            return;
        }
        while *self.scope.name != *name {
            self.close();
        }
        let own = self.environments.get(&*name).cloned();
        match own.as_deref() {
            Some(Definition::Environment { end, .. }) => {
                let mut body = filled(end, &self.scope.arguments, self.place);
                body.push(Token::new(Kind::Leave, self.place));
                self.mouth.push(body);
                return;
            }
            Some(Definition::Theorem(_)) => self.end_theorem(),
            _ => {
                let _ = self.end_list(&name)
                    || self.end_structure(&name)
                    || self.end_page(&name)
                    || self.end_formula(&name)
                    || self.end_float(&name)
                    || self.end_cites(&name)
                    || self.end_algorithm(&name);
            }
        }
        self.close();
    }

    // Отдельно собираемые части.

    /// Собирает строку: заголовок, подпись, отметку пункта.
    pub fn inline(&mut self, tokens: Vec<Token>) -> Vec<Piece> {
        self.nested(tokens, Flow::inline()).into_pieces()
    }

    /// Собирает абзацы: сноску, ячейку.
    pub fn blocks(&mut self, tokens: Vec<Token>) -> Vec<Block> {
        let mut flow = self.nested(tokens, Flow::default());
        flow.close();
        flow.blocks
    }

    fn nested(&mut self, mut tokens: Vec<Token>, flow: Flow) -> Flow {
        if !self.descend() {
            self.depth -= 1;
            return Flow::default();
        }
        tokens.push(Token::new(Kind::Stop, self.place));
        self.mouth.push(tokens);
        let outer = std::mem::replace(&mut self.flow, flow);
        let was_body = std::mem::replace(&mut self.in_body, true);
        let (level, place) = (self.saved.len(), self.place);
        self.open("");
        self.run();
        while self.saved.len() > level {
            self.close();
        }
        self.settle_panels();
        self.flow.close();
        self.place = place;
        self.in_body = was_body;
        self.depth -= 1;
        std::mem::replace(&mut self.flow, outer)
    }

    // Набор текста.

    pub fn write(&mut self, text: &str) {
        if !self.in_body || text.is_empty() {
            return;
        }
        // Пробелы между частями рисунка ничего не печатают.
        let is_between = !self.flow.panels.is_empty() && self.flow.line.is_none();
        if is_between && text.chars().all(char::is_whitespace) {
            return;
        }
        self.start_line();
        self.flow.text(text, &self.scope.look);
    }

    pub fn piece(&mut self, piece: Piece) {
        if self.in_body {
            self.start_line();
            self.flow.piece(piece);
        }
    }

    /// Номер места в исходнике для нового абзаца.
    pub fn origin(&mut self) -> Option<u32> {
        if self.places.last() != Some(&self.place) {
            self.places.push(self.place);
        }
        u32::try_from(self.places.len() - 1).ok()
    }

    /// Оформление нового абзаца по окружениям, в которых он стоит.
    pub fn paragraph(&mut self) -> Paragraph {
        let flow = &mut self.flow;
        let is_tight = std::mem::take(&mut flow.is_tight)
            | (std::mem::take(&mut flow.is_after_heading) && !self.page.indents_first);
        let before = std::mem::take(&mut flow.before);
        let has_page_break = std::mem::take(&mut flow.has_page_break);
        let parindent = twips(self.length("parindent").unwrap_or(0.0));
        let is_centered = matches!(self.scope.align, Some(Align::Center | Align::End));
        let first = match self.scope.first {
            _ if is_tight || is_centered => 0,
            Some(first) => first,
            None => parindent,
        };
        let before = before + twips(self.length("parskip").unwrap_or(0.0));
        let size = self.size();
        let usual = f64::from(self.faces.base);
        let leading = ((size - usual).abs() > 0.3 || self.page.stretch != self.page.usual_stretch)
            .then(|| Leading::AtLeast(twips(size * 1.2 * self.page.stretch)));
        let look = ParagraphLook {
            align: self.scope.align,
            before: (before > 0).then_some(before),
            start: (self.scope.start != 0).then_some(self.scope.start),
            end: (self.scope.end != 0).then_some(self.scope.end),
            first: (first != self.page.usual_first).then_some(first),
            leading,
            page_break: has_page_break.then_some(true),
            ..ParagraphLook::default()
        };
        Paragraph {
            look,
            origin: self.origin(),
            ..Paragraph::default()
        }
    }

    pub fn start_line(&mut self) {
        if self.flow.line.is_some() {
            return;
        }
        self.settle_panels();
        let mut paragraph = self.paragraph();
        paragraph.pieces = std::mem::take(&mut self.flow.marks);
        let item = self.flow.item.take();
        if let Some(Item { list, label, hang }) = item {
            paragraph.look.list = list;
            paragraph.look.first = Some(-hang);
            if list.is_none() {
                paragraph.look.tabs = vec![ro_manuscript::Tab {
                    place: self.scope.start,
                    align: ro_manuscript::TabAlign::Start,
                    leader: ro_manuscript::Line::None,
                }];
                paragraph.pieces.extend(label);
                ro_manuscript::push(&mut paragraph.pieces, "\t", &self.scope.look);
            }
        }
        self.flow.line = Some(crate::flow::Line::of(paragraph));
    }

    /// Пункт без текста всё равно виден: печатается его отметка.
    pub fn settle_item(&mut self) {
        self.settle_panels();
        if self.flow.item.is_none() {
            return;
        }
        self.start_line();
        if let Some(line) = self.flow.line.take() {
            self.flow.blocks.push(Block::Paragraph(line.paragraph));
        }
    }

    pub fn end_paragraph(&mut self) {
        if self.flow.is_inline {
            return self.flow.space(&self.scope.look);
        }
        self.settle_panels();
        self.flow.close();
        self.flow.is_tight = false;
    }

    /// Прерывает абзац формулой, списком или таблицей. Текст после них
    /// продолжит его, если не будет пустой строки.
    pub fn interrupt(&mut self) {
        self.settle_panels();
        self.flow.close();
        self.flow.is_tight = true;
    }

    pub fn break_line(&mut self) {
        self.settle_panels();
        if !self.in_body || !self.flow.has_text() {
            return;
        }
        let is_justified = self.scope.align.is_none();
        // Выровненная по ширине строка перед переносом растянулась бы.
        if self.flow.is_inline || !is_justified || self.scope.is_verse {
            return self.flow.piece(Piece::Break(Break::Line));
        }
        self.flow.close();
        self.flow.is_tight = true;
    }

    /// Готовый блок между абзацами.
    pub fn block(&mut self, block: Block) {
        if !self.in_body {
            return;
        }
        self.settle_item();
        self.flow.close();
        let is_table = matches!(block, Block::Table(_));
        if is_table && (self.flow.has_page_break || !self.flow.marks.is_empty()) {
            let mut paragraph = self.paragraph();
            paragraph.pieces = std::mem::take(&mut self.flow.marks);
            paragraph.look.leading = Some(Leading::Exactly(20));
            self.flow.blocks.push(Block::Paragraph(paragraph));
        }
        self.flow.blocks.push(block);
    }

    pub fn note(&mut self, tokens: Vec<Token>) -> Note {
        self.open("");
        self.scope.look = TextLook::default();
        (self.scope.start, self.scope.end) = (0, 0);
        self.scope.align = None;
        self.scope.first = Some(0);
        let mut blocks = self.blocks(tokens);
        self.close();
        for block in &mut blocks {
            if let Block::Paragraph(paragraph) = block {
                paragraph.style.get_or_insert_with(|| "FootnoteText".into());
            }
        }
        Note {
            kind: NoteKind::Footnote,
            blocks,
        }
    }
}

fn restore<T>(table: &mut HashMap<Rc<str>, T>, name: Rc<str>, own: Option<T>) {
    match own {
        Some(own) => table.insert(name, own),
        None => table.remove(&name),
    };
}

/// Известна ли команда сборщику. Нужно только для `\providecommand` и условий.
pub(crate) fn is_built_in(name: &str) -> bool {
    const BASIC: [&str; 24] = [
        "begin",
        "end",
        "par",
        "section",
        "chapter",
        "subsection",
        "part",
        "label",
        "ref",
        "cite",
        "footnote",
        "textbf",
        "textit",
        "emph",
        "texttt",
        "caption",
        "item",
        "centering",
        "title",
        "author",
        "date",
        "maketitle",
        "includegraphics",
        "tableofcontents",
    ];
    BASIC.contains(&name) || !ro_latex::letter(name).is_empty()
}
