use std::env;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ro_tasks::Cancel;

use crate::dictionaries::Dictionaries;
use crate::table::{Word, parse};
use crate::{AUTO_LANGUAGES, DEFAULT_LANGUAGES, OcrError, auto};

/// Переменная с путём к программе, если она стоит в необычном месте.
const VARIABLE: &str = "RUSTOFFICE_TESSERACT";
const TIMEOUT: Duration = Duration::from_secs(180);
/// Страница плотного текста занимает меньше мегабайта.
const MAX_ANSWER: u64 = 16 << 20;

/// Папки, которых нет в `PATH` у приложений, запущенных не из терминала.
const FOLDERS: &[&str] = &[
    "/opt/homebrew/bin",
    "/usr/local/bin",
    "/opt/local/bin",
    "/usr/bin",
    "C:\\Program Files\\Tesseract-OCR",
    "C:\\Program Files (x86)\\Tesseract-OCR",
];

/// Изображение в оттенках серого для распознавания.
#[derive(Debug, Clone, Copy)]
pub struct Scan<'a> {
    pub width: usize,
    pub height: usize,
    /// По байту на точку, 0 — чёрный.
    pub gray: &'a [u8],
    pub dots_per_inch: u32,
}

/// Установленный Tesseract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Engine {
    program: PathBuf,
}

impl Engine {
    /// Ищет программу в переменной окружения, `PATH` и обычных папках.
    pub fn find() -> Result<Self, OcrError> {
        if let Some(path) = env::var_os(VARIABLE) {
            return Self::at(Path::new(&path));
        }
        let name = format!("tesseract{}", env::consts::EXE_SUFFIX);
        let listed = env::var_os("PATH").unwrap_or_default();
        let folders = env::split_paths(&listed).chain(FOLDERS.iter().map(PathBuf::from));
        folders
            // Относительная папка в PATH зависит от места запуска.
            .filter(|folder| folder.is_absolute())
            .map(|folder| folder.join(&name))
            .find_map(|path| Self::at(&path).ok())
            .ok_or(OcrError::NotInstalled)
    }

    pub fn at(program: &Path) -> Result<Self, OcrError> {
        if program.is_file() {
            Ok(Self {
                program: program.to_owned(),
            })
        } else {
            Err(OcrError::NotInstalled)
        }
    }

    /// Первая строка ответа `--version`.
    pub fn version(&self) -> Result<String, OcrError> {
        let text = self.run(&["--version"], Vec::new(), &Cancel::new(), None)?;
        Ok(text.lines().next().unwrap_or_default().trim().to_owned())
    }

    pub fn languages(&self) -> Result<Vec<String>, OcrError> {
        Ok(self.dictionaries(&Cancel::new())?.names())
    }

    fn dictionaries(&self, cancel: &Cancel) -> Result<Dictionaries, OcrError> {
        let text = self.run(&["--list-langs"], Vec::new(), cancel, None)?;
        // Первая строка — заголовок с путём.
        let names = text.lines().skip(1).map(str::trim);
        let installed = names
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        Ok(Dictionaries::new(installed))
    }

    /// Распознаёт изображение. Языки проверяются до запуска.
    pub fn recognize(
        &self,
        scan: Scan<'_>,
        languages: &str,
        cancel: &Cancel,
    ) -> Result<Vec<Word>, OcrError> {
        self.recognize_as(scan, languages, cancel)
            .map(|(_, words)| words)
    }

    /// Возвращает также словари, которыми прочитан принятый текст.
    pub(crate) fn recognize_as<'a>(
        &self,
        scan: Scan<'_>,
        languages: &'a str,
        cancel: &Cancel,
    ) -> Result<(&'a str, Vec<Word>), OcrError> {
        let is_name = |name: &str| {
            let plain = |symbol: char| symbol.is_ascii_alphanumeric() || "_/".contains(symbol);
            !name.is_empty() && name.len() < 40 && name.chars().all(plain)
        };
        if !languages.split('+').all(is_name) {
            return Err(OcrError::InvalidLanguage(
                languages.chars().take(60).collect(),
            ));
        }
        cancel.check()?;
        let dictionaries = self.dictionaries(cancel)?;
        let automatic = languages == AUTO_LANGUAGES;
        let first = if automatic {
            DEFAULT_LANGUAGES
        } else {
            languages
        };
        // Оба прохода используют один каталог, в том числе в пакете macOS.
        let selected = dictionaries.select(first)?;
        let words = self.read_words(scan, first, cancel, selected)?;
        cancel.check()?;
        if automatic && let Some(language) = auto::single(&words) {
            let retry = self.read_words(scan, language, cancel, selected)?;
            cancel.check()?;
            if auto::accept(language, &words, &retry) {
                return Ok((language, retry));
            }
        }
        Ok((first, words))
    }

    fn read_words(
        &self,
        scan: Scan<'_>,
        languages: &str,
        cancel: &Cancel,
        selected: Option<&Path>,
    ) -> Result<Vec<Word>, OcrError> {
        cancel.check()?;
        let mut image = format!("P5\n{} {}\n255\n", scan.width, scan.height).into_bytes();
        image.extend_from_slice(scan.gray);
        let density = scan.dots_per_inch.to_string();
        let arguments = [
            "stdin", "stdout", "--dpi", &density, "-l", languages, "--psm", "6", "tsv",
        ];
        Ok(parse(&self.run(&arguments, image, cancel, selected)?))
    }

    /// Запускает программу без оболочки. При отмене процесс завершается.
    fn run(
        &self,
        arguments: &[&str],
        input: Vec<u8>,
        cancel: &Cancel,
        data: Option<&Path>,
    ) -> Result<String, OcrError> {
        let mut command = Command::new(&self.program);
        if let Some(data) = data {
            command.env("TESSDATA_PREFIX", data);
        }
        command
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide_console(&mut command);
        let mut child = command.spawn()?;
        let (stdin, stdout, stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        thread::scope(|scope| {
            // Каналы обслуживаются одновременно, иначе стороны ждали бы друг друга.
            scope.spawn(move || {
                if let Some(mut pipe) = stdin {
                    // Программа вправе закрыть вход раньше, это не сбой.
                    let _ = pipe.write_all(&input);
                }
            });
            let output = scope.spawn(move || collect(stdout));
            let errors = scope.spawn(move || collect(stderr));
            let status = wait(&mut child, cancel);
            let output = output.join().unwrap_or_default();
            let errors = errors.join().unwrap_or_default();
            if status? {
                Ok(output)
            } else {
                let last = errors.lines().rev().find(|line| !line.trim().is_empty());
                Err(OcrError::Failed(
                    last.unwrap_or_default().chars().take(300).collect(),
                ))
            }
        })
    }
}

fn collect(pipe: Option<impl Read>) -> String {
    let mut bytes = Vec::new();
    if let Some(pipe) = pipe {
        let _ = pipe.take(MAX_ANSWER).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Ждёт завершения и сообщает, успешно ли оно.
fn wait(child: &mut Child, cancel: &Cancel) -> Result<bool, OcrError> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.success());
        }
        let stopped = if cancel.is_cancelled() {
            Some(OcrError::Cancelled)
        } else {
            (start.elapsed() > TIMEOUT).then_some(OcrError::TimedOut)
        };
        if let Some(reason) = stopped {
            let _ = child.kill();
            let _ = child.wait();
            return Err(reason);
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// Без этого Windows показала бы окно консоли.
fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, 0x0800_0000);
    #[cfg(not(windows))]
    let _ = command;
}
