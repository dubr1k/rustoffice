//! Сборка небольших документов целиком.

use std::collections::HashMap;

use ro_latex::{Absent, Shelf};
use ro_latex_manuscript::{Composed, Contents, NoticeKind, Options, Supply, compose};
use ro_manuscript::{Block, Paragraph, Piece};

struct Files(HashMap<&'static str, &'static str>);

impl Shelf for Files {
    fn read(&self, path: &str) -> Result<String, Absent> {
        let found = self.0.get(path).map(|text| (*text).to_owned());
        found.ok_or(Absent::NotFound)
    }

    fn has(&self, path: &str) -> bool {
        self.0.contains_key(path)
    }
}

impl Supply for Files {
    fn bytes(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
}

fn project(files: &[(&'static str, &'static str)]) -> Composed {
    let files = Files(files.iter().copied().collect());
    let options = Options {
        today: (2026, 12, 22),
    };
    compose("main.tex", &files, &options).unwrap()
}

fn whole(text: &'static str) -> Composed {
    project(&[("main.tex", text)])
}

fn paragraphs(blocks: &[Block]) -> Vec<&Paragraph> {
    let mut output = Vec::new();
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => output.push(paragraph),
            Block::Table(table) => {
                for cell in table.rows.iter().flat_map(|row| &row.cells) {
                    output.extend(paragraphs(&cell.blocks));
                }
            }
        }
    }
    output
}

fn texts(composed: &Composed) -> Vec<String> {
    let all = paragraphs(&composed.manuscript.blocks).into_iter();
    let texts = all.map(|paragraph| paragraph.text().trim().to_owned());
    texts.filter(|text| !text.is_empty()).collect()
}

#[test]
fn sections_are_numbered_and_references_find_them() {
    let composed = whole(
        "\\documentclass{article}\\begin{document}\n\
         See section~\\ref{end}.\n\n\
         \\section{One}\n\\subsection{Part}\n\\section{Two}\\label{end}\n\
         \\section*{Plain}\nText.\n\\end{document}\nafter",
    );
    let texts = texts(&composed);
    assert_eq!(texts[0], "See section\u{A0}2.");
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("1.1") && text.ends_with("Part"))
    );
    assert!(texts.iter().any(|text| text == "Plain"));
    assert!(!texts.iter().any(|text| text.contains("after")));
    assert_eq!(composed.notices, []);
}

/// Номер страницы становится известен после вёрстки, поэтому это поле.
#[test]
fn page_number_is_a_field() {
    let codes = |head: &'static str| -> Vec<String> {
        let text =
            format!("\\documentclass{{article}}{head}\\begin{{document}}Text\\end{{document}}");
        let composed = whole(Box::leak(text.into_boxed_str()));
        let footer = composed.manuscript.sections[0].footers.every.clone();
        let footer = footer.unwrap_or_default();
        let pieces = paragraphs(&footer)
            .into_iter()
            .flat_map(|own| own.pieces.clone());
        let codes = pieces.filter_map(|piece| match piece {
            Piece::Field(code, _) => Some(code),
            _ => None,
        });
        codes.collect()
    };
    assert_eq!(codes(""), ["PAGE"]);
    assert_eq!(
        codes("\\renewcommand{\\thepage}{\\roman{page}}"),
        ["PAGE \\* roman"]
    );
}

#[test]
fn own_commands_and_environments_are_expanded() {
    let composed = whole(
        "\\documentclass{article}\n\
         \\newcommand{\\who}[2][World]{#2, \\textbf{#1}!}\n\
         \\newenvironment{twice}[1]{(#1 }{ #1)}\n\
         \\begin{document}\n\
         \\who{Hello} \\who[Rust]{Hi}\n\n\
         \\begin{twice}{*}inside\\end{twice}\n\
         \\end{document}",
    );
    let texts = texts(&composed);
    assert_eq!(texts[0], "Hello, World! Hi, Rust!");
    assert_eq!(texts[1], "(* inside *)");
}

#[test]
fn equations_become_objects_with_numbers() {
    let composed = whole(
        "\\documentclass{article}\\begin{document}\n\
         Inline $a^2$ and\n\
         \\begin{equation}\\label{main} \\frac{1}{2} \\end{equation}\n\
         see (\\ref{main}).\n\
         \\end{document}",
    );
    let all = paragraphs(&composed.manuscript.blocks);
    let pieces = all.iter().flat_map(|paragraph| &paragraph.pieces);
    let count = pieces.filter(|piece| matches!(piece, Piece::Equation(..)));
    assert_eq!(count.count(), 2);
    let texts = texts(&composed);
    assert!(texts.iter().any(|text| text == "(1)"));
    assert!(texts.iter().any(|text| text.contains("see (1).")));
}

#[test]
fn parts_of_the_project_are_read_in_place() {
    let composed = project(&[
        (
            "main.tex",
            "\\documentclass{article}\\begin{document}\\input{parts/a}\\input{none}\\end{document}",
        ),
        ("parts/a.tex", "From the part."),
    ]);
    assert_eq!(texts(&composed), ["From the part."]);
    assert_eq!(composed.files, ["main.tex", "parts/a.tex"]);
    let is_missing = |kind: &NoticeKind| matches!(kind, NoticeKind::File(_));
    assert!(composed.notices.iter().any(|own| is_missing(&own.kind)));
}

#[test]
fn commands_of_the_system_are_not_run() {
    let composed = whole(
        "\\documentclass{article}\\begin{document}\n\
         a\\immediate\\write18{rm -rf /}b\\input{|\"ls\"}\n\
         \\end{document}",
    );
    let is_system = |kind: &NoticeKind| matches!(kind, NoticeKind::System(_));
    assert!(composed.notices.iter().any(|own| is_system(&own.kind)));
    assert!(!texts(&composed).iter().any(|text| text.contains("rm -rf")));
}

#[test]
fn endless_macros_stop() {
    let composed = whole(
        "\\documentclass{article}\\newcommand{\\a}{x\\a}\n\
         \\begin{document}\\a\\end{document}",
    );
    let is_endless = |kind: &NoticeKind| *kind == NoticeKind::Endless;
    assert!(composed.notices.iter().any(|own| is_endless(&own.kind)));
}

#[test]
fn contents_stand_before_a_paragraph() {
    let composed = whole(
        "\\documentclass{article}\\begin{document}\n\
         \\tableofcontents\n\\section{One}\nText\n\\end{document}",
    );
    let [(at, Contents::Headings(_))] = composed.contents[..] else {
        panic!("{:?}", composed.contents);
    };
    let block = &composed.manuscript.blocks[at];
    assert!(matches!(block, Block::Paragraph(_)));
}

#[test]
fn unfinished_text_is_still_read() {
    for text in [
        "\\documentclass{article}\\begin{document}\\textbf{open",
        "\\begin{document}$a^",
        "\\begin{itemize}\\item",
        "}}}\\end{document}",
        "\\newcommand",
        "",
    ] {
        whole(text);
    }
}

#[test]
fn sources_are_listed_and_cited() {
    let composed = project(&[
        (
            "main.tex",
            "\\documentclass{article}\\begin{document}\n\
             See \\cite[p.~5]{two,one}.\n\n\
             \\bibliographystyle{plain}\\bibliography{refs}\n\\end{document}",
        ),
        (
            "refs.bib",
            "@book{one, author={Adams, Ann}, title={First}, publisher={Press}, year=2001}\n\
             @book{two, author={Brown, Bob}, title={Second}, publisher={Press}, year=2002}\n\
             @book{three, author={Clark, C.}, title={Third}, publisher={Press}, year=2003}",
        ),
    ]);
    let texts = texts(&composed);
    assert_eq!(texts[0], "See [2, 1, p.\u{A0}5].");
    assert!(texts.iter().any(|text| text == "References"));
    assert!(
        texts
            .iter()
            .any(|text| text.contains("Ann Adams. First. Press, 2001."))
    );
    assert!(!texts.iter().any(|text| text.contains("Third")));
    assert_eq!(composed.notices, []);
}

#[test]
fn lost_source_and_picture_are_reported() {
    let composed = whole(
        "\\documentclass{article}\\usepackage{graphicx}\\begin{document}\n\
         \\cite{none}\n\n\\includegraphics{photo}\n\\end{document}",
    );
    let has = |kind: NoticeKind| composed.notices.iter().any(|own| own.kind == kind);
    assert!(has(NoticeKind::Source("none".to_owned())));
    assert!(has(NoticeKind::File("photo".to_owned())));
}

#[test]
fn table_joins_cells_and_keeps_its_caption() {
    let composed = whole(
        "\\documentclass{article}\\begin{document}\n\
         \\begin{table}\\caption{Sizes}\\label{sizes}\n\
         \\begin{tabular}{|l|r|}\\hline\n\
         \\multicolumn{2}{|c|}{Both}\\\\ \\hline\n a & b \\\\ \\hline\n\
         \\end{tabular}\\end{table}\n\
         See table~\\ref{sizes}.\n\\end{document}",
    );
    let tables = composed
        .manuscript
        .blocks
        .iter()
        .filter_map(|own| match own {
            Block::Table(table) => Some(table),
            Block::Paragraph(_) => None,
        });
    let tables: Vec<_> = tables.collect();
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].rows.len(), 2);
    assert_eq!(tables[0].rows[1].cells.len(), 2);
    let texts = texts(&composed);
    assert!(texts.iter().any(|text| text.ends_with("Sizes")));
    assert!(texts.iter().any(|text| text == "See table\u{A0}1."));
}

#[test]
fn acronyms_are_spelled_out_once_even_before_their_list() {
    let composed = whole(
        "\\documentclass{article}\\usepackage{acronym}\\begin{document}\n\
         \\ac{UN} and \\ac{UN}, \\acl{UN}.\n\n\
         \\begin{acronym}[LONG]\\acro{UN}{United Nations}\\acro{eu}[EU]{European Union}\\end{acronym}\n\
         \\end{document}",
    );
    let texts = texts(&composed);
    assert_eq!(texts[0], "United Nations (UN) and UN, United Nations.");
    assert!(texts[1].starts_with("UN") && texts[1].ends_with("United Nations"));
    assert!(texts[2].starts_with("EU") && texts[2].ends_with("European Union"));
    assert_eq!(composed.notices, []);
}
