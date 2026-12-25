//! OCR01: отсутствие программы, языка и отмена не мешают остальной работе.
#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use ro_ocr::{DEFAULT_LANGUAGES, Engine, OcrError, Scan, recognize_region};
use ro_pdf::Rect;
use ro_render_pdf::Renderer;
use ro_tasks::Cancel;

const SCAN: Scan<'_> = Scan {
    width: 2,
    height: 1,
    gray: &[0, 255],
    dots_per_inch: 300,
};

/// Подменная программа с заданным поведением.
struct Fake(PathBuf);

impl Fake {
    fn new(name: &str, body: &str) -> Self {
        let file = format!("ro-ocr-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(file);
        let list = "[ \"$1\" = --list-langs ] && { echo 'List:'; echo eng; echo rus; exit 0; }";
        // Файл пишет отдельный процесс. Открытый на запись дескриптор этого
        // процесса унаследовала бы программа, которую в ту же секунду
        // запускает соседний тест, и система отказала бы: «Text file busy».
        let mut writer = Command::new("sh")
            .args(["-c", "cat > \"$0\" && chmod 700 \"$0\""])
            .arg(&path)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let script = format!("#!/bin/sh\n{list}\n{body}\n");
        let mut input = writer.stdin.take().unwrap();
        input.write_all(script.as_bytes()).unwrap();
        drop(input);
        assert!(writer.wait().unwrap().success());
        Self(path)
    }

    fn engine(&self) -> Engine {
        Engine::at(&self.0).unwrap()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[test]
fn missing_program_and_language_are_reported() {
    let missing = Engine::at(&PathBuf::from("/нет/tesseract"));
    assert!(matches!(missing, Err(OcrError::NotInstalled)));
    let fake = Fake::new("languages", "exit 9");
    let engine = fake.engine();
    assert_eq!(engine.languages().unwrap(), ["eng", "rus"]);
    let run = |languages: &str| engine.recognize(SCAN, languages, &Cancel::new());
    match run("rus+deu") {
        Err(OcrError::MissingLanguage { wanted, .. }) => assert_eq!(wanted, "deu"),
        other => panic!("{other:?}"),
    }
    for wrong in ["", "rus+", "--help", "rus eng", "../eng"] {
        let outcome = run(wrong);
        assert!(
            matches!(outcome, Err(OcrError::InvalidLanguage(_))),
            "{wrong}"
        );
    }
    assert!(matches!(run("rus"), Err(OcrError::Failed(_))));
}

#[test]
fn image_goes_through_the_pipe() {
    // Размер полученного изображения возвращается текстом слова.
    let body = "size=$(wc -c | tr -d ' ')\n\
        printf '5\\t1\\t1\\t1\\t1\\t1\\t0\\t0\\t2\\t1\\t88\\t%s:%s\\n' \"$size\" \"$6\"";
    let fake = Fake::new("pipe", body);
    let words = fake
        .engine()
        .recognize(SCAN, "rus", &Cancel::new())
        .unwrap();
    assert_eq!(words[0].text, "13:rus");
}

#[test]
fn large_image_is_not_stuck_when_the_program_does_not_read() {
    let fake = Fake::new("deaf", "exit 0");
    let gray = vec![255; 4_000_000];
    let scan = Scan {
        width: 2000,
        height: 2000,
        gray: &gray,
        dots_per_inch: 300,
    };
    let words = fake
        .engine()
        .recognize(scan, "rus", &Cancel::new())
        .unwrap();
    assert_eq!(words, []);
}

#[test]
fn cancellation_stops_the_process() {
    let fake = Fake::new("slow", "exec sleep 30");
    let engine = fake.engine();
    let cancel = Cancel::new();
    let start = Instant::now();
    let outcome = thread::scope(|scope| {
        let work = scope.spawn(|| engine.recognize(SCAN, "rus", &cancel));
        thread::sleep(Duration::from_millis(200));
        cancel.cancel();
        work.join().unwrap()
    });
    assert!(matches!(outcome, Err(OcrError::Cancelled)));
    assert!(start.elapsed() < Duration::from_secs(5));
}

/// Страница со строкой «Total: 50» крупным шрифтом.
fn page() -> Vec<u8> {
    let content = "BT /F 24 Tf 40 300 Td (Total: 50) Tj ET BT /F 24 Tf 40 100 Td (Other) Tj ET";
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Count 1/Kids[3 0 R]>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>".into(),
        format!("<</Length {}>>\nstream\n{content}\nendstream", content.len()),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
    ];
    let mut output = String::from("%PDF-1.5\n");
    let mut table = String::from("xref\n0 6\n0000000000 65535 f \n");
    for (index, body) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", output.len()));
        output.push_str(&format!("{} 0 obj\n{body}\nendobj\n", index + 1));
    }
    let start = output.len();
    output.push_str(&format!(
        "{table}trailer\n<</Size 6/Root 1 0 R>>\nstartxref\n{start}\n%%EOF"
    ));
    output.into_bytes()
}

#[test]
fn installed_program_reads_only_the_region() {
    let Ok(engine) = Engine::find() else {
        eprintln!("Tesseract не установлен, проверка пропущена");
        return;
    };
    // В Arch и CachyOS Tesseract ставится без английского словаря.
    if !engine.languages().unwrap().iter().any(|name| name == "eng") {
        eprintln!("Нет данных eng для Tesseract, проверка пропущена");
        return;
    }
    let renderer = Renderer::open(page().into()).unwrap();
    let region = Rect::new(30.0, 60.0, 200.0, 60.0);
    let cancel = Cancel::new();
    let layer = recognize_region(&engine, &renderer, 0, region, "eng", &cancel).unwrap();
    assert_eq!(layer.text(), "Total: 50");
    let word = &layer.words[0];
    // Заглавная буква стоит в точке (40, 100 − высота) с точностью до пункта.
    assert!((word.rect.x - 40.0).abs() < 2.0, "{:?}", word.rect);
    assert!((word.rect.bottom() - 100.0).abs() < 2.0, "{:?}", word.rect);
    cancel.cancel();
    let stopped = recognize_region(&engine, &renderer, 0, region, DEFAULT_LANGUAGES, &cancel);
    assert!(matches!(stopped, Err(OcrError::Cancelled)));
}

#[test]
fn auto_reruns_the_chosen_dictionary_and_records_the_real_language() {
    let renderer = Renderer::open(page().into()).unwrap();
    let region = Rect::new(30., 60., 200., 60.);
    let cancel = Cancel::new();
    for (name, sample, expected) in [
        ("ru", "Пример", "rus"),
        ("en", "Report", "eng"),
        ("mixed", "Счёт USD", "rus+eng"),
        ("digits", "12345", "rus+eng"),
    ] {
        let body = format!(
            r#"cat >/dev/null
case "$6" in
  rus+eng) confidence=82 ;;
  {expected}) confidence=99 ;;
  *) exit 9 ;;
esac
printf '5\t1\t1\t1\t1\t1\t10\t10\t65\t18\t%s\t{sample}\n' "$confidence""#
        );
        let fake = Fake::new(&format!("auto-{name}"), &body);
        let read = |languages: &str| {
            recognize_region(&fake.engine(), &renderer, 0, region, languages, &cancel).unwrap()
        };
        let layer = read(ro_ocr::AUTO_LANGUAGES);
        assert_eq!(layer.language, expected);
        assert_eq!(layer.words[0].text, sample);
        let confidence = if expected == DEFAULT_LANGUAGES {
            82.
        } else {
            99.
        };
        assert_eq!(layer.words[0].confidence, confidence);
        let manual = read(DEFAULT_LANGUAGES);
        assert_eq!(manual.language, DEFAULT_LANGUAGES);
        assert_eq!(manual.words[0].confidence, 82.);
    }
}

#[test]
fn auto_keeps_the_first_pass_when_numbers_change() {
    let body = r#"cat >/dev/null
case "$6" in
  rus+eng) word='Report 159' ;;
  eng) word='Report 519' ;;
  *) exit 9 ;;
esac
printf '5\t1\t1\t1\t1\t1\t10\t10\t65\t18\t91\t%s\n' "$word""#;
    let fake = Fake::new("auto-figures", body);
    let cancel = Cancel::new();
    let words = fake
        .engine()
        .recognize(SCAN, ro_ocr::AUTO_LANGUAGES, &cancel)
        .unwrap();
    assert_eq!(words[0].text, "Report 159");
    cancel.cancel();
    assert!(matches!(
        fake.engine()
            .recognize(SCAN, ro_ocr::AUTO_LANGUAGES, &cancel),
        Err(OcrError::Cancelled)
    ));
}
