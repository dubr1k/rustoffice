//! Файлы проекта, пакеты и команды, которые на текст не влияют.

use ro_latex::Absent;
use ro_properties::Property;

use crate::NoticeKind;
use crate::engine::Engine;
use crate::token::{Kind, Token};
use crate::words::Tongue;

/// Определения сборщика: места в исходнике у них нет.
pub(crate) const BUILT_IN: u32 = u32::MAX;
/// Больше файлов друг в друга не вкладывается.
const MAX_NESTED: usize = 32;

/// Пакеты, команды которых сборщик знает или которым нечего менять в тексте.
const PACKAGES: &str = " inputenc fontenc fontspec babel polyglossia csquotes cmap mathtext t1enc \
    lmodern times mathptmx helvet courier paratype PTSans PTSerif tempora newtxtext newtxmath \
    libertine cm-super microtype ragged2e indentfirst setspace parskip geometry fancyhdr \
    lastpage titlesec titletoc tocloft tocbibind sectsty secdot misccorr extsizes authblk \
    amsmath amssymb amsfonts amsthm amstext amsopn amscd mathtools mathrsfs bm dsfont bbm eucal \
    esint cancel nicefrac xfrac physics siunitx icomma upgreek stmaryrd wasysym textcomp gensymb \
    graphicx graphics epstopdf caption subcaption subfig float placeins wrapfig rotating \
    pdflscape lscape afterpage epsfig color xcolor colortbl soul ulem normalem \
    array tabularx tabulary longtable multirow multicol booktabs makecell threeparttable dcolumn \
    hhline enumitem enumerate paralist etoolbox xparse xspace calc ifthen iftex ifpdf ifxetex \
    keyval kvoptions xkeyval environ comment verbatim fancyvrb moreverb listings minted \
    alltt url hyperref hyperxmp bookmark cleveref nameref varioref footmisc footnote perpage \
    natbib biblatex cite chngcntr appendix abstract changepage lipsum todonotes needspace \
    pdfpages textpos eso-pic fixltx2e latexsym exscale relsize anyfontsize scrextend hyphenat \
    glossaries acronym makeidx imakeidx datetime datetime2 letltxmacro ltablex cprotect \
    blindtext algorithmicx \
    epigraph framed mdframed tcolorbox algorithm algorithmic algpseudocode algorithm2e tikz \
    pgfplots chemformula mhchem ";

/// Пакеты из списка выше, от которых документ потеряет заметную часть.
const PARTIAL: &str = " tikz pgfplots algorithm2e tcolorbox mdframed chemformula pdfpages ";

/// Команды без видимого результата и вид их аргументов: `s` — звёздочка, `o` —
/// настройка в квадратных скобках, `m` — обязательный аргумент.
const QUIET: &[(&str, &str)] = &[
    ("NeedsTeXFormat", "mo"),
    ("ProvidesPackage", "mo"),
    ("ProvidesClass", "mo"),
    ("ProvidesFile", "mo"),
    ("DeclareOption", "smm"),
    ("ExecuteOptions", "m"),
    ("ProcessOptions", "s"),
    ("PassOptionsToPackage", "mm"),
    ("PassOptionsToClass", "mm"),
    ("DeclareUnicodeCharacter", "mm"),
    ("DeclareMathAlphabet", "mmmmm"),
    ("DeclareSymbolFont", "mmmmm"),
    ("DeclareMathSymbol", "mmmm"),
    ("DeclareGraphicsExtensions", "m"),
    ("DeclareGraphicsRule", "mmmm"),
    ("DeclareCaptionLabelSeparator", "mm"),
    ("DeclareCaptionFormat", "mm"),
    ("DeclareCaptionFont", "mm"),
    ("DeclareFieldFormat", "omm"),
    ("DeclareSourcemap", "m"),
    ("DeclareLanguageMapping", "mm"),
    ("floatstyle", "m"),
    ("restylefloat", "sm"),
    ("floatplacement", "mm"),
    ("newfloat", "mmm"),
    ("sisetup", "m"),
    ("lstset", "m"),
    ("lstdefinestyle", "mm"),
    ("lstdefinelanguage", "omom"),
    ("usemintedstyle", "om"),
    ("setminted", "om"),
    ("fvset", "m"),
    ("usetikzlibrary", "m"),
    ("pgfplotsset", "m"),
    ("tikzset", "m"),
    ("tcbuselibrary", "m"),
    ("tcbset", "m"),
    ("ExecuteBibliographyOptions", "om"),
    ("titleformat", "smomomm"),
    ("titlespacing", "smmmmo"),
    ("titlelabel", "m"),
    ("titlecontents", "smommmm"),
    ("dottedcontents", "mommm"),
    ("allsectionsfont", "m"),
    ("sectionfont", "m"),
    ("setkomafont", "mm"),
    ("addtokomafont", "mm"),
    ("KOMAoptions", "m"),
    ("MakeOuterQuote", "m"),
    ("crefname", "mmm"),
    ("Crefname", "mmm"),
    ("crefformat", "mm"),
    ("newtheoremstyle", "mmmmmmmmm"),
    ("allowdisplaybreaks", "o"),
    ("hyphenation", "m"),
    ("babelprovide", "om"),
    ("babelfont", "mom"),
    ("babelhyphenation", "om"),
    ("addto", "mm"),
    ("useshorthands", "m"),
    ("defineshorthand", "omm"),
    ("languageshorthands", "m"),
    ("defaultfontfeatures", "om"),
    ("microtypesetup", "m"),
    ("DisableLigatures", "om"),
    ("newfontfamily", "momo"),
    ("newfontfamilyfont", "momo"),
    ("setmathfont", "omo"),
    ("usefont", "mmmm"),
    ("fontencoding", "m"),
    ("fontseries", "m"),
    ("fontshape", "m"),
    ("DeclareFontFamily", "mmm"),
    ("DeclareFontShape", "mmmmmm"),
    ("renewcommand*", ""),
    ("AtBeginDocument", "m"),
    ("AtEndDocument", "m"),
    ("AtBeginEnvironment", "mm"),
    ("AtEndEnvironment", "mm"),
    ("BeforeBeginEnvironment", "mm"),
    ("AfterEndEnvironment", "mm"),
    ("AddToHook", "mom"),
    ("pretocmd", "mmmm"),
    ("apptocmd", "mmmm"),
    ("patchcmd", "ommmmm"),
    ("addtocontents", "mm"),
    ("addtocategory", "mm"),
    ("cftsetindents", "mmm"),
    ("setcitestyle", "m"),
    ("bibpunct", "ommmmmm"),
    ("index", "m"),
    ("glossary", "m"),
    ("phantomsection", ""),
    ("pdfbookmark", "omm"),
    ("belowpdfbookmark", "mm"),
    ("currentpdfbookmark", "mm"),
    ("hypertarget", "m"),
    ("disableextrarowheight", ""),
    ("thisfancypage", "mm"),
    ("marginpar", "om"),
    ("reversemarginpar", ""),
    ("normalmarginpar", ""),
    ("raggedbottom", ""),
    ("flushbottom", ""),
    ("sloppy", ""),
    ("fussy", ""),
    ("frenchspacing", ""),
    ("nonfrenchspacing", ""),
    ("nopagebreak", "o"),
    ("nolinebreak", "o"),
    ("nobreak", ""),
    ("allowbreak", ""),
    ("break", ""),
    ("goodbreak", ""),
    ("filbreak", ""),
    ("penalty", "n"),
    ("tolerance", "n"),
    ("pretolerance", "n"),
    ("hbadness", "n"),
    ("vbadness", "n"),
    ("hfuzz", "n"),
    ("vfuzz", "n"),
    ("hyphenpenalty", "n"),
    ("exhyphenpenalty", "n"),
    ("clubpenalty", "n"),
    ("widowpenalty", "n"),
    ("displaywidowpenalty", "n"),
    ("binoppenalty", "n"),
    ("relpenalty", "n"),
    ("interfootnotelinepenalty", "n"),
    ("brokenpenalty", "n"),
    ("looseness", "n"),
    ("pdfoutput", "n"),
    ("pdfminorversion", "n"),
    ("pdfcompresslevel", "n"),
    ("mathsurround", "n"),
    ("lineskip", "n"),
    ("lineskiplimit", "n"),
    ("baselineskip", "n"),
    ("overfullrule", "n"),
    ("enlargethispage", "sm"),
    ("needspace", "m"),
    ("Needspace", "sm"),
    ("FloatBarrier", ""),
    ("normalbaselines", ""),
    ("selectfont", ""),
    ("boldmath", ""),
    ("unboldmath", ""),
    ("long", ""),
    ("global", ""),
    ("outer", ""),
    ("immediate", ""),
    ("maketitlehooka", "m"),
    ("listfiles", ""),
    ("nofiles", ""),
    ("makeindex", "o"),
    ("makeglossaries", ""),
    ("batchmode", ""),
    ("nonstopmode", ""),
    ("scrollmode", ""),
    ("errorstopmode", ""),
    ("typeout", "m"),
    ("message", "m"),
    ("wlog", "m"),
    ("PackageWarning", "mm"),
    ("PackageError", "mmm"),
    ("GenericWarning", "mm"),
    ("smash", "o"),
    ("vphantom", "m"),
    ("hphantom", "m"),
    ("phantom", "m"),
    ("usebox", "m"),
    ("newsavebox", "m"),
    ("sbox", "mm"),
    ("savebox", "moom"),
    ("todo", "om"),
    ("bigskipamount", "n"),
    ("suppressfloats", "o"),
    ("counterwithoutfull", ""),
    ("pagecolor", "om"),
    ("nopagecolor", ""),
    ("everymath", "m"),
    ("everydisplay", "m"),
    ("everypar", "m"),
    ("setcounterpageref", "mm"),
    ("setcounterref", "mm"),
    ("endgraf", ""),
    ("ignorespacesafterend", ""),
    ("hangindent", "n"),
    ("hangafter", "n"),
    ("parshape", "n"),
    ("csdef", "mm"),
    ("endhead", ""),
    ("printindex", "o"),
    ("printglossaries", ""),
    ("printglossary", "o"),
    ("singlespace", ""),
    ("lipsum", "o"),
    ("blindtext", "o"),
    ("Blindtext", "o"),
    ("bottomrule", ""),
];

/// Команды, которые обращаются к системе, файлам или другим языкам. Ни одна
/// из них не выполняется.
const SYSTEM: [&str; 20] = [
    "write",
    "openout",
    "closeout",
    "openin",
    "closein",
    "read",
    "readline",
    "special",
    "directlua",
    "latelua",
    "luaexec",
    "luadirect",
    "ShellEscape",
    "DeleteFile",
    "pdfshellescape",
    "pdfobj",
    "pdfliteral",
    "pdfcatalog",
    "pdfextension",
    "bash",
];

impl Engine<'_> {
    pub(crate) fn file_command(&mut self, name: &str) -> bool {
        if SYSTEM.contains(&name) {
            self.refuse(name);
            return true;
        }
        match name {
            "usepackage" | "RequirePackage" => {
                let options = self.optional().unwrap_or_default();
                let names = self.name();
                self.optional();
                for name in names.split(',').map(str::trim) {
                    if !name.is_empty() {
                        self.package(name, &options);
                    }
                }
            }
            "input" | "include" | "subfile" | "subfileinclude" | "@input" => {
                let own = self.path();
                if name == "include" && self.in_body {
                    self.end_paragraph();
                    self.flow.has_page_break = !self.flow.blocks.is_empty();
                }
                self.include(&own);
            }
            "import" | "subimport" | "inputfrom" => {
                self.star();
                let (folder, own) = (self.name(), self.name());
                self.include(&format!("{}/{own}", folder.trim_end_matches('/')));
            }
            "InputIfFileExists" => {
                let own = self.name();
                let (yes, no) = (self.required(), self.required());
                match self.supply.has(&own) {
                    true => {
                        self.mouth.push(yes);
                        self.include(&own);
                    }
                    false => self.mouth.push(no),
                }
            }
            "verbatiminput" | "VerbatimInput" | "lstinputlisting" | "inputminted" => {
                self.star();
                let options = self.optional();
                if name == "inputminted" {
                    self.required();
                }
                let own = self.name();
                match self.supply.read(&own) {
                    Ok(text) if self.in_body => {
                        self.file(&own);
                        // Первая строка файла — тоже код.
                        self.listing(&format!("\n{text}"), options.as_deref());
                    }
                    Ok(_) => {}
                    Err(_) => self.notice(NoticeKind::File(own)),
                }
            }
            "includeonly" => {
                self.required();
            }
            "endinput" => self.mouth.close(),
            "makeatletter" => self.mouth.has_letter_at = true,
            "makeatother" => self.mouth.has_letter_at = false,
            "selectlanguage" | "setmainlanguage" | "setdefaultlanguage" => {
                self.optional();
                let own = self.name();
                self.speak(&own);
                if name != "selectlanguage" {
                    self.page.indents_first = indents_first(self.scope.tongue);
                }
            }
            "setotherlanguage" | "setotherlanguages" | "setkeys" => {
                self.optional();
                self.required();
                if name == "setkeys" {
                    self.required();
                }
            }
            "foreignlanguage" | "textrussian" | "textenglish" => {
                let own = match name {
                    "foreignlanguage" => self.name(),
                    _ => name.trim_start_matches("text").to_owned(),
                };
                let mut text = self.required();
                self.open("");
                self.speak(&own);
                text.push(Token::new(Kind::Leave, self.place));
                self.mouth.push(text);
            }
            "hypersetup" => {
                let options = self.required();
                for (key, value) in self.settings(&options) {
                    let property = match key.as_str() {
                        "pdftitle" => Property::Title,
                        "pdfauthor" => Property::Author,
                        "pdfsubject" => Property::Subject,
                        "pdfkeywords" => Property::Keywords,
                        _ => continue,
                    };
                    let value = self.flat(&value.unwrap_or_default());
                    self.properties.set(property, &value);
                }
            }
            _ => return false,
        }
        true
    }

    /// Путь после `\input`: в скобках или до пробела.
    fn path(&mut self) -> String {
        if let Some(own) = self.braced() {
            return self.flat(&own);
        }
        let mut own = Vec::new();
        while let Some(token) = self.next() {
            match token.kind {
                Kind::Char(_) | Kind::Sub => own.push(token),
                Kind::Space if own.is_empty() => {}
                _ => {
                    self.mouth.back(token);
                    break;
                }
            }
        }
        crate::token::source(&own)
    }

    pub(crate) fn include(&mut self, path: &str) {
        let path = path.trim().trim_matches('"').replace('\\', "/");
        let path = path.trim_start_matches("./");
        if path.is_empty() {
            return;
        }
        if self.mouth.files().count() >= MAX_NESTED {
            return self.stop_endless();
        }
        let full = format!("{path}.tex");
        let names = match path.ends_with(".tex") {
            true => vec![path],
            false => vec![full.as_str(), path],
        };
        for name in names {
            match self.supply.read(name) {
                Ok(text) => {
                    let file = self.file(name);
                    self.mouth.open(file, text.into(), false);
                    return;
                }
                Err(Absent::NotFound) => {}
                Err(Absent::Refused) => break,
            }
        }
        self.notice(NoticeKind::File(path.to_owned()));
    }

    /// Номер файла в списке прочитанных.
    pub(crate) fn file(&mut self, name: &str) -> u32 {
        let known = self.files.iter().position(|own| own == name);
        let index = known.unwrap_or_else(|| {
            self.files.push(name.to_owned());
            self.files.len() - 1
        });
        u32::try_from(index).unwrap_or(BUILT_IN - 1)
    }

    /// Выполняет определения сборщика до конца.
    pub(crate) fn define_from(&mut self, text: &str) {
        self.mouth.back(Token::new(Kind::Stop, self.place));
        self.styles.insert(BUILT_IN);
        self.mouth.open(BUILT_IN, text.into(), true);
        self.run();
    }

    fn package(&mut self, name: &str, options: &[Token]) {
        if self.packages.iter().any(|own| own == name) {
            return;
        }
        self.packages.push(name.to_owned());
        // Стиль рядом с документом важнее одноимённого пакета.
        let file = format!("{name}.sty");
        if self.supply.has(&file)
            && let Ok(text) = self.supply.read(&file)
        {
            let file = self.file(&file);
            self.styles.insert(file);
            self.mouth.open(file, text.into(), true);
            return;
        }
        let is_in = |list: &str| list.split_whitespace().any(|own| own == name);
        if !is_in(PACKAGES) || is_in(PARTIAL) {
            self.notice(NoticeKind::Package(name.to_owned()));
        }
        match name {
            "babel" => {
                let settings = self.settings(options);
                let mut main = None;
                for (key, value) in &settings {
                    match value {
                        None => main = Tongue::of(key).map(|_| key.clone()).or(main),
                        Some(value) if key == "main" => {
                            main = Some(crate::token::source(value));
                            break;
                        }
                        Some(_) => {}
                    }
                }
                if let Some(main) = main {
                    self.speak(&main);
                    self.page.indents_first = indents_first(self.scope.tongue);
                }
            }
            "natbib" | "biblatex" | "cite" => self.cite_package(name, options),
            "indentfirst" => self.page.indents_first = true,
            "geometry" => {
                let settings = self.settings(options);
                self.geometry(&settings);
            }
            "parskip" => {
                self.set_length("parindent".into(), 0.0);
                self.set_length("parskip".into(), 6.0);
            }
            "hyperref" => {
                let mut tokens = vec![Token::command("hypersetup", self.place)];
                tokens.push(Token::new(Kind::Open, self.place));
                tokens.extend_from_slice(options);
                tokens.push(Token::new(Kind::Close, self.place));
                self.mouth.push(tokens);
            }
            _ => {}
        }
    }

    /// Пропускает команду вместе с тем, что она записала бы или выполнила.
    fn refuse(&mut self, name: &str) {
        self.notice(NoticeKind::System(name.to_owned()));
        if name == "write" || name.starts_with("open") || name.starts_with("close") {
            // Номер потока: число, `\@auxout` или своя команда.
            if self.mouth.peek().is_some_and(|own| own.name().is_some()) {
                self.next();
            } else {
                self.quantity();
            }
            self.sign('=');
        }
        match name {
            "openout" | "openin" => {
                self.path();
            }
            "closeout" | "closein" | "pdfshellescape" => {}
            "read" | "readline" => {}
            _ => {
                self.braced();
            }
        }
    }

    pub(crate) fn quiet_command(&mut self, name: &str) -> bool {
        let found = QUIET.iter().find(|(own, _)| *own == name);
        let Some((_, arguments)) = found else {
            return false;
        };
        for argument in arguments.chars() {
            match argument {
                's' => {
                    self.star();
                }
                'o' => {
                    self.optional();
                }
                'n' => {
                    self.sign('=');
                    self.quantity();
                }
                _ => {
                    self.required();
                }
            }
        }
        true
    }
}

/// Стоит ли отступ и у первого абзаца после заголовка.
fn indents_first(tongue: Tongue) -> bool {
    !matches!(tongue, Tongue::English | Tongue::German)
}
