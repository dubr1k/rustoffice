//! Проект из нескольких файлов: порядок чтения, общая структура и замечания,
//! которых в одном файле не видно.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::{Contents, FileKind, FileLink, Named, Problem, ProblemKind, Section, contents};

/// Больше файлов проекта за один раз не читается.
const MAX_FILES: usize = 1000;
/// Вложенность, глубже которой файлы не открываются.
const MAX_DEPTH: usize = 32;
/// Замечаний ко всему проекту.
const MAX_PROBLEMS: usize = 1000;

/// Почему файла нет.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Absent {
    NotFound,
    /// Файл вне проекта, слишком большой, не читается или в другой кодировке.
    Refused,
}

/// Откуда берутся файлы проекта. Пути считаются от папки главного файла,
/// папки разделены `/`.
pub trait Shelf {
    fn read(&self, path: &str) -> Result<String, Absent>;
    fn has(&self, path: &str) -> bool;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFile {
    pub path: String,
    pub kind: FileKind,
    pub contents: Contents,
    /// Номер файла для каждой ссылки `contents.files`. `None` — файла нет или
    /// он не читается как текст.
    pub links: Vec<Option<usize>>,
    /// Замечания к файлу, вместе с теми, что видны только в проекте.
    pub problems: Vec<Problem>,
    /// Место каждого перевода строки.
    breaks: Vec<usize>,
}

impl ProjectFile {
    fn new(path: String, kind: FileKind, text: &str) -> Self {
        let contents = contents(text);
        let bytes = text.bytes().enumerate();
        let breaks = bytes.filter(|(_, byte)| *byte == b'\n');
        Self {
            path,
            kind,
            links: vec![None; contents.files.len()],
            problems: contents.problems.clone(),
            contents,
            breaks: breaks.map(|(at, _)| at).collect(),
        }
    }

    /// Номер строки с единицы.
    pub fn line(&self, at: usize) -> usize {
        self.breaks.partition_point(|place| *place < at) + 1
    }
}

/// Место в файле проекта.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub file: usize,
    pub range: Range<usize>,
}

/// Раздел проекта в порядке чтения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub title: String,
    pub place: Place,
}

/// Первый файл — главный.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Project {
    pub files: Vec<ProjectFile>,
}

/// Читает главный файл и всё, что он подключает.
pub fn project(main: &str, shelf: &dyn Shelf) -> Result<Project, Absent> {
    let text = shelf.read(main)?;
    let mut builder = Builder {
        shelf,
        files: Vec::new(),
        known: HashMap::new(),
        folders: vec![String::new()],
        is_full: false,
    };
    builder.add(main.to_owned(), FileKind::Text, &text);
    builder.follow(0, &mut Vec::new());
    let mut project = Project {
        files: builder.files,
    };
    project.check();
    Ok(project)
}

/// Файл, которого ещё нет на диске. Соседних файлов у него нет.
pub fn alone(name: &str, text: &str) -> Project {
    let mut project = Project {
        files: vec![ProjectFile::new(name.to_owned(), FileKind::Text, text)],
    };
    project.check();
    project
}

struct Builder<'a> {
    shelf: &'a dyn Shelf,
    files: Vec<ProjectFile>,
    known: HashMap<String, usize>,
    /// Папки, где ищут рисунки.
    folders: Vec<String>,
    is_full: bool,
}

/// Имена файла, которые пробует LaTeX.
fn names(link: &FileLink) -> Vec<String> {
    let address = tidy(&link.address);
    let file = address.rsplit('/').next().unwrap_or_default();
    let has = |extensions: &[&str]| {
        let own = file.rsplit_once('.').map(|(_, own)| own.to_lowercase());
        own.is_some_and(|own| extensions.contains(&own.as_str()))
    };
    let with = |extensions: &[&str]| -> Vec<String> {
        let own = extensions.iter();
        own.map(|own| format!("{address}.{own}")).collect()
    };
    match link.kind {
        FileKind::Text if has(&["tex"]) => vec![address],
        FileKind::Text => {
            let mut names = with(&["tex"]);
            names.push(address);
            names
        }
        FileKind::Bibliography if has(&["bib"]) => vec![address],
        FileKind::Bibliography => with(&["bib"]),
        FileKind::Style => with(&["sty", "cls"]),
        FileKind::Code => vec![address],
        FileKind::Picture if has(&PICTURES) => vec![address],
        FileKind::Picture => with(&PICTURES),
    }
}

const PICTURES: [&str; 7] = ["pdf", "png", "jpg", "jpeg", "svg", "eps", "ps"];

/// Путь без `./` и лишних черт.
fn tidy(address: &str) -> String {
    let parts = address.trim().split('/');
    let parts: Vec<&str> = parts.filter(|part| !matches!(*part, "." | "")).collect();
    let path = parts.join("/");
    match address.trim().starts_with('/') {
        // Путь от корня диска проекту не принадлежит, и чтение его отклонит.
        true => format!("/{path}"),
        false => path,
    }
}

impl Builder<'_> {
    fn add(&mut self, path: String, kind: FileKind, text: &str) -> usize {
        let own = ProjectFile::new(path.clone(), kind, text);
        let folders = own.contents.folders.iter().map(|folder| tidy(folder));
        self.folders.extend(folders);
        let index = self.files.len();
        self.known.insert(path, index);
        self.files.push(own);
        index
    }

    /// Открывает файлы, которые подключает этот. `above` — путь от главного.
    fn follow(&mut self, file: usize, above: &mut Vec<usize>) {
        above.push(file);
        let links = self.files[file].contents.files.clone();
        for (index, link) in links.iter().enumerate() {
            match link.kind {
                FileKind::Picture => {
                    if !self.has_picture(link) {
                        self.complain(file, link, ProblemKind::MissingFile);
                    }
                }
                FileKind::Code => match self.shelf.has(&tidy(&link.address)) {
                    true => {}
                    false => self.complain(file, link, ProblemKind::MissingFile),
                },
                FileKind::Text | FileKind::Bibliography | FileKind::Style => {
                    self.open(file, index, link, above);
                }
            }
        }
        above.pop();
    }

    fn open(&mut self, file: usize, index: usize, link: &FileLink, above: &mut Vec<usize>) {
        let names = names(link);
        let known = names.iter().find_map(|name| self.known.get(name).copied());
        if let Some(known) = known {
            if above.contains(&known) {
                return self.complain(file, link, ProblemKind::Cycle);
            }
            self.files[file].links[index] = Some(known);
            return;
        }
        if self.files.len() >= MAX_FILES || above.len() >= MAX_DEPTH {
            if !self.is_full {
                self.is_full = true;
                self.complain(file, link, |_| ProblemKind::TooManyFiles);
            }
            return;
        }
        let mut reason = Absent::NotFound;
        for name in names {
            match self.shelf.read(&name) {
                Ok(text) => {
                    let next = self.add(name, link.kind, &text);
                    self.files[file].links[index] = Some(next);
                    return self.follow(next, above);
                }
                Err(Absent::NotFound) => {}
                Err(Absent::Refused) => reason = Absent::Refused,
            }
        }
        match reason {
            Absent::Refused => self.complain(file, link, ProblemKind::RefusedFile),
            // Обычный стиль приходит вместе с TeX, рядом его и не должно быть.
            Absent::NotFound if link.kind == FileKind::Style => {}
            Absent::NotFound => self.complain(file, link, ProblemKind::MissingFile),
        }
    }

    fn has_picture(&self, link: &FileLink) -> bool {
        let names = names(link);
        self.folders.iter().any(|folder| {
            names.iter().any(|name| match folder.as_str() {
                "" => self.shelf.has(name),
                folder => self.shelf.has(&format!("{folder}/{name}")),
            })
        })
    }

    fn complain(&mut self, file: usize, link: &FileLink, kind: impl Fn(String) -> ProblemKind) {
        self.files[file].problems.push(Problem {
            kind: kind(link.address.clone()),
            range: link.range.clone(),
        });
    }
}

impl Project {
    /// Замечания, для которых нужны все файлы.
    fn check(&mut self) {
        // Повтор — это вторая метка с тем же именем, поэтому порядок важен.
        let labels = self.repeated(|own| &own.labels);
        let entries = self.repeated(|own| &own.entries);
        let has_entries = self
            .files
            .iter()
            .any(|file| !file.contents.entries.is_empty() || file.kind == FileKind::Bibliography);
        let mut found = Vec::new();
        for (index, one) in labels.repeats {
            found.push((index, one.range, ProblemKind::RepeatedLabel(one.name)));
        }
        for (index, one) in entries.repeats {
            found.push((index, one.range, ProblemKind::RepeatedEntry(one.name)));
        }
        for (index, file) in self.files.iter().enumerate() {
            let own = &file.contents;
            for one in &own.references {
                if !labels.names.contains(&one.name) {
                    let kind = ProblemKind::UnknownLabel(one.name.clone());
                    found.push((index, one.range.clone(), kind));
                }
            }
            // Без списка литературы неизвестны все источники сразу.
            for one in own.citations.iter().filter(|_| has_entries) {
                if !entries.names.contains(&one.name) {
                    let kind = ProblemKind::UnknownCitation(one.name.clone());
                    found.push((index, one.range.clone(), kind));
                }
            }
        }
        for (index, range, kind) in found.into_iter().take(MAX_PROBLEMS) {
            self.files[index].problems.push(Problem { kind, range });
        }
        for file in &mut self.files {
            file.problems.sort_by_key(|problem| problem.range.start);
        }
    }

    fn repeated(&self, list: impl Fn(&Contents) -> &Vec<Named>) -> Repeated {
        let mut output = Repeated::default();
        for (index, file) in self.files.iter().enumerate() {
            for one in list(&file.contents) {
                if !output.names.insert(one.name.clone()) {
                    output.repeats.push((index, one.clone()));
                }
            }
        }
        output
    }

    pub fn main(&self) -> Option<&ProjectFile> {
        self.files.first()
    }

    pub fn index_of(&self, path: &str) -> Option<usize> {
        self.files.iter().position(|file| file.path == path)
    }

    /// Разделы всех файлов в том порядке, в котором их увидит читатель.
    pub fn headings(&self) -> Vec<Heading> {
        let mut output = Vec::new();
        self.collect(0, &mut HashSet::new(), &mut output);
        output
    }

    fn collect(&self, index: usize, seen: &mut HashSet<usize>, output: &mut Vec<Heading>) {
        let Some(file) = self.files.get(index) else {
            return;
        };
        // Файл, подключённый дважды, в структуре стоит один раз.
        if !seen.insert(index) {
            return;
        }
        let mut sections = file.contents.sections.iter().peekable();
        let push = |section: &Section, output: &mut Vec<Heading>| {
            output.push(Heading {
                level: section.level,
                title: section.title.clone(),
                place: Place {
                    file: index,
                    range: section.range.clone(),
                },
            });
        };
        for (link, target) in file.contents.files.iter().zip(&file.links) {
            while let Some(section) =
                sections.next_if(|section| section.range.start < link.range.start)
            {
                push(section, output);
            }
            if let (FileKind::Text, Some(target)) = (link.kind, target) {
                self.collect(*target, seen, output);
            }
        }
        sections.for_each(|section| push(section, output));
    }

    pub fn label(&self, name: &str) -> Option<Place> {
        self.find(name, |own| &own.labels)
    }

    pub fn entry(&self, name: &str) -> Option<Place> {
        self.find(name, |own| &own.entries)
    }

    fn find(&self, name: &str, list: impl Fn(&Contents) -> &Vec<Named>) -> Option<Place> {
        let mut files = self.files.iter().enumerate();
        files.find_map(|(file, own)| {
            let found = list(&own.contents).iter().find(|one| one.name == name)?;
            Some(Place {
                file,
                range: found.range.clone(),
            })
        })
    }

    /// Куда ведёт имя под курсором: к метке, источнику или файлу.
    pub fn target(&self, file: usize, at: usize) -> Option<Place> {
        let own = self.files.get(file)?;
        let is_here = |range: &Range<usize>| range.start <= at && at <= range.end;
        let named = |list: &[Named]| {
            let mut list = list.iter();
            list.find(|one| is_here(&one.range))
                .map(|one| one.name.clone())
        };
        if let Some(name) = named(&own.contents.references) {
            return self.label(&name);
        }
        if let Some(name) = named(&own.contents.citations) {
            return self.entry(&name);
        }
        let mut links = own.contents.files.iter().zip(&own.links);
        let (_, target) = links.find(|(link, _)| is_here(&link.range))?;
        target.map(|file| Place { file, range: 0..0 })
    }

    pub fn problems(&self) -> impl Iterator<Item = (usize, &Problem)> {
        let files = self.files.iter().enumerate();
        files.flat_map(|(index, file)| file.problems.iter().map(move |one| (index, one)))
    }
}

#[derive(Default)]
struct Repeated {
    names: HashSet<String>,
    repeats: Vec<(usize, Named)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Files(Vec<(&'static str, &'static str)>);

    impl Shelf for Files {
        fn read(&self, path: &str) -> Result<String, Absent> {
            if path.starts_with("..") {
                return Err(Absent::Refused);
            }
            let found = self.0.iter().find(|(name, _)| *name == path);
            found
                .map(|(_, text)| (*text).to_owned())
                .ok_or(Absent::NotFound)
        }

        fn has(&self, path: &str) -> bool {
            self.0.iter().any(|(name, _)| *name == path)
        }
    }

    #[test]
    fn files_are_joined() {
        let files = Files(vec![
            (
                "main.tex",
                "\\documentclass{book}\\usepackage{amsmath}\\graphicspath{{img/}}\n\
                 \\begin{document}\\chapter{A}\\input{one}\\chapter{C}\\ref{x}\\ref{y}\n\
                 \\includegraphics{pic}\\input{../no}\\cite{k,z}\\bibliography{refs}\\end{document}",
            ),
            ("one.tex", "\\section{B}\\label{x}\\input{main}"),
            ("refs.bib", "@book{k, title={T}}"),
            ("img/pic.png", ""),
        ]);
        let project = project("main.tex", &files).unwrap();
        let titles: Vec<String> = project
            .headings()
            .into_iter()
            .map(|one| one.title)
            .collect();
        assert_eq!(titles, ["A", "B", "C"]);
        let ids: Vec<_> = project
            .problems()
            .map(|(file, one)| (file, one.kind.id()))
            .collect();
        assert_eq!(
            ids,
            [
                (0, "unknown_label"),
                (0, "refused_file"),
                (0, "unknown_citation"),
                (1, "cycle"),
            ]
        );
        assert_eq!(project.label("x").unwrap().file, 1);
        let link = project.files[0].contents.references[0].range.start;
        assert_eq!(project.target(0, link).unwrap().file, 1);
    }
}
