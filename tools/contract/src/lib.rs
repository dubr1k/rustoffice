//! Одни и те же запросы через движок и через внешний интерфейс.
//!
//! Тесты CLI и MCP передают сюда способ вызова. Каждый ответ сравнивается с
//! ответом движка целиком, поэтому интерфейсы не могут разойтись между собой.

use std::fs;
use std::path::{Path, PathBuf};

use ro_agent_access::contract::ErrorReport;
use ro_agent_access::{Access, Call, Engine, Request, Settings};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_storage::Fingerprint;
use ro_tasks::Cancel;
use serde_json::{Value, json};

/// Один запрос в двух записях.
pub struct Step {
    pub tool: &'static str,
    /// Параметры инструмента MCP и файла `--request`.
    pub arguments: Value,
    /// Аргументы CLI без общих ключей. Для правок — только имя команды.
    pub command: Vec<String>,
}

/// Куда писать и что читать проверяемому интерфейсу.
pub struct Folders {
    root: PathBuf,
    pub read: PathBuf,
    pub write: PathBuf,
    pub state: PathBuf,
}

impl Drop for Folders {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Готовит документы. `name` отличает параллельные проверки.
pub fn prepare(name: &str) -> Folders {
    let root = format!("ro-contract-{}-{name}", std::process::id());
    let root = std::env::temp_dir().join(root);
    let _ = fs::remove_dir_all(&root);
    for part in ["in", "expected", "expected-state", "actual", "state"] {
        fs::create_dir_all(root.join(part)).expect("временная папка");
    }
    let root = fs::canonicalize(root).expect("временная папка");
    let folders = Folders {
        read: root.join("in"),
        write: root.join("actual"),
        state: root.join("state"),
        root,
    };
    let engine = engine(&folders.read, &folders.read, &folders.state);
    let path = |file: &str| folders.read.join(file).display().to_string();
    let documents = [
        json!({"path":path("F01.pdf"),"output":path("Отзыв.pdf"),"key":"пометки",
            "revision":Fingerprint::of(include_bytes!("../../../fixtures/synthetic/F01.pdf")).to_string(),
            "edits":[{"op":"annotate","page":1,"shape":"highlight","rect":[70,72,160,20],
            "author":"Анна","text":"Уточнить дату"}]}),
        json!({"new":"slides","output":path("Итоги.pptx"),"edits":[
            {"op":"add_section","at":"#2","name":"Планы"}]}),
        json!({"new": "sheets", "output": path("Расчёт.xlsx"), "edits": [{"op": "set_cells",
            "at": "A1", "values": [["Количество", "Цена", "Итог"], [3, 12.5, "=A2*B2"]]}]}),
        json!({"new": "writer", "output": path("Отчёт.docx"), "edits": [
            {"op": "set_text", "at": "p1", "text": "Итог за март: 37,5"}]}),
    ];
    fs::write(folders.read.join("Формулы.docx"), ro_fixtures::equations()).expect("исходник");
    fs::write(
        folders.read.join("P01.pptx"),
        include_bytes!("../../../fixtures/synthetic/P01.pptx"),
    )
    .expect("исходник");
    fs::write(
        folders.read.join("F01.pdf"),
        include_bytes!("../../../fixtures/synthetic/F01.pdf"),
    )
    .expect("исходник");
    let invoice = ro_fixtures::report(Language::Russian).into_iter();
    let invoice = invoice.filter(|(name, _)| *name == "invoice.pdf");
    for (name, bytes) in invoice.chain([("печать.png", ro_fixtures::PICTURE.to_vec())]) {
        fs::write(folders.read.join(name), bytes).expect("исходник");
    }
    for document in documents {
        let answer = run(&engine, "apply", document);
        assert!(answer.get("error").is_none(), "{answer}");
    }
    fs::copy(
        folders.read.join("Итоги.pptx"),
        folders.root.join("Вне.pptx"),
    )
    .unwrap();
    folders
}

/// Сравнивает ответы на все запросы.
pub fn compare(folders: &Folders, mut call: impl FnMut(&Step) -> Value) {
    let expected = folders.root.join("expected");
    let engine = engine(
        &folders.read,
        &expected,
        &folders.root.join("expected-state"),
    );
    let plain = |answer: &Value| {
        let mut text = answer.to_string();
        for folder in [&expected, &folders.write] {
            // В JSON обратная косая черта путей Windows записана дважды.
            let folder = Value::from(folder.display().to_string()).to_string();
            text = text.replace(folder.trim_matches('"'), "<копии>");
        }
        serde_json::from_str::<Value>(&text).expect("JSON")
    };
    let count = steps(&folders.read, &expected).len();
    for index in 0..count {
        // Адреса копий зависят от папки, остальное в запросах одинаково.
        let own = steps(&folders.read, &expected).swap_remove(index);
        let other = steps(&folders.read, &folders.write).swap_remove(index);
        let wanted = run(&engine, own.tool, own.arguments);
        if other.arguments["key"] == "устарело" {
            assert_eq!(wanted["error"]["code"], "conflict");
        }
        if other.arguments["key"] == "вне" {
            assert_eq!(wanted["error"]["code"], "access_denied");
        }
        if matches!(
            other.arguments["key"].as_str(),
            Some(
                "группа"
                    | "импорт"
                    | "диаграмма"
                    | "преобразование"
                    | "замена рисунка"
                    | "номера PDF"
                    | "дублирование PDF"
                    | "перенумерация PDF"
                    | "ссылки PDF"
            )
        ) {
            assert!(wanted.get("error").is_none(), "{wanted}");
        }
        let found = call(&other);
        if other.arguments["key"] == "дублирование PDF" {
            assert_eq!(found["changes"][0]["at"], "4", "{found}");
            assert_eq!(found["changes"][1]["at"], "5", "{found}");
            assert_eq!(
                folders.write.join("Дубликаты.pdf").is_file(),
                other.tool == "apply"
            );
        }
        if other.tool == "read" && other.arguments["at"] == "1/l1" {
            let item = &found["items"][0];
            assert_eq!(item["to_page"], 2, "{found}");
            assert_eq!(item["rect"], json!([10.0, 40.0, 130.0, 24.0]));
            assert!(item.get("url").is_none());
        }
        if other.tool == "snapshot" {
            assert_eq!(found["image"], "3/i1", "{found}");
            assert_eq!(found["page"], 3);
            assert_eq!(found["mime_type"], "image/png");
            let png = ro_codecs::base64::decode(found["data"].as_str().unwrap()).unwrap();
            assert_eq!(found["size"], png.len());
            assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
            // В F01 на странице 3 фотография размером 48 × 32 пикселя.
            assert_eq!(&png[16..24], &[0, 0, 0, 48, 0, 0, 0, 32]);
        }
        if other.arguments["key"] == "пропуск PDF" {
            assert!(found.get("error").is_some(), "{found}");
            assert!(!folders.write.join("Пропуск.pdf").exists());
        }
        if other.arguments["key"] == "перенумерация PDF" {
            assert!(folders.write.join("Порядок.pdf").is_file(), "{found}");
        }
        if other.arguments["key"] == "отступы PDF" {
            assert!(folders.write.join("Отступы.pdf").is_file(), "{found}");
        }
        if other.tool == "export" && !other.arguments["process"].is_null() {
            assert_eq!(found["format"], "pdf", "{found}");
            let bytes = fs::read(folders.write.join("Рамка.pdf")).unwrap();
            assert!(bytes.windows(8).any(|p| p == b"/CropBox"));
        } else if other.tool == "export" && other.arguments["format"] == "flat_pdf" {
            assert_eq!(found["format"], "flat_pdf", "{found}");
            assert!(
                fs::read(folders.write.join("Сведённый.pdf"))
                    .unwrap()
                    .starts_with(b"%PDF-")
            );
        } else if other.tool == "export" && other.arguments["format"] == "annotations" {
            assert_eq!(found["format"], "annotations", "{found}");
            let report = fs::read_to_string(folders.write.join("Пометки.txt")).unwrap();
            assert!(report.contains("Анна") && report.contains("Уточнить дату"));
            assert!(!report.contains("Delivery report"));
        } else if other.tool == "export" && other.arguments["format"] == "jpeg" {
            assert_eq!(found["format"], "jpeg", "{found}");
            assert_eq!(found["files"][0]["page"], 3);
            let image = fs::read(folders.write.join("Фото.jpg")).expect("страница PDF");
            assert!(image.starts_with(b"\xff\xd8\xff"));
        } else if other.tool == "export"
            && let Some(format @ ("docx" | "xlsx" | "pptx")) = other.arguments["format"].as_str()
        {
            assert_eq!(found["format"], format, "{found}");
            assert!(
                found["warnings"]
                    .as_array()
                    .is_some_and(|notes| !notes.is_empty())
            );
            let target = folders.write.join(format!("Страница.{format}"));
            assert!(fs::read(target).unwrap().starts_with(b"PK"));
        } else if other.tool == "export" {
            assert_eq!(found["format"], "txt", "{found}");
            let text = fs::read_to_string(folders.write.join("Отчёт.txt")).expect("текст PDF");
            assert!(text.contains("Delivery report"));
            assert!(!text.contains("Attachment"));
        }
        if other.tool == "apply" && other.arguments["edits"][0]["op"] == "set_paragraph" {
            let path = folders.write.join("Абзац.pdf");
            assert!(path.is_file(), "{found}");
        }
        let (tool, command) = (other.tool, &other.command);
        assert_eq!(plain(&wanted), plain(&found), "{tool} {command:?}");
    }
}

fn engine(read: &Path, write: &Path, state: &Path) -> Engine {
    let settings = Settings {
        access: Access::limited(&[read.to_owned()], &[write.to_owned()]).expect("папки"),
        state: Some(state.to_owned()),
        language: Language::Russian,
        limits: Limits::default(),
        passwords: Vec::new(),
        window: None,
    };
    Engine::new(settings).expect("движок")
}

fn run(engine: &Engine, tool: &str, arguments: Value) -> Value {
    let cancel = Cancel::new();
    let call = Call {
        cancel: &cancel,
        report: &|_| {},
    };
    let language = Request::language_of(&arguments);
    match Request::parse(tool, arguments).and_then(|request| engine.run(&request, &call)) {
        Ok(response) => serde_json::to_value(response).expect("JSON"),
        Err(failure) => {
            let language = language.unwrap_or(Language::Russian);
            json!({"error": ErrorReport::new(&failure, language)})
        }
    }
}

fn steps(read: &Path, write: &Path) -> Vec<Step> {
    let source = |file: &str| read.join(file).display().to_string();
    let copy = |file: &str| write.join(file).display().to_string();
    let (book, report) = (source("Расчёт.xlsx"), source("Отчёт.docx"));
    let revision = |path: &str| {
        let bytes = fs::read(path).expect("исходник");
        Fingerprint::of(&bytes).to_string()
    };
    let step = |tool: &'static str, arguments: Value, command: &[&str]| Step {
        tool,
        arguments,
        command: command.iter().map(|text| (*text).to_owned()).collect(),
    };
    let edit = |tool: &'static str, arguments: Value| step(tool, arguments, &[tool]);
    let deck = source("Итоги.pptx");
    let import = json!({
        "new":"slides", "output":copy("Секции.pptx"), "key":"импорт",
        "edits":[{"op":"import_slides","presentation":deck,"source_revision":revision(&deck),"slides":["#2","#1"],"after":"s256"}],
    });
    let fixture = source("P01.pptx");
    let chart = json!({
        "new":"slides", "output":copy("Диаграмма.pptx"), "key":"диаграмма",
        "edits":[{"op":"import_slides","presentation":fixture,"source_revision":revision(&fixture),"slides":["#2"],"after":"s256"}],
    });
    let mut stale = import.clone();
    stale["key"] = json!("устарело");
    stale["edits"][0]["source_revision"] = json!(revision(&book));
    let mut outside = import.clone();
    outside["key"] = json!("вне");
    outside["edits"][0]["presentation"] = json!(read.parent().unwrap().join("Вне.pptx"));
    let group = json!({
        "path":deck, "revision":revision(&deck), "output":copy("Копия.pptx"), "key":"группа",
        "edits":[
            {"op":"transfer_slides","slides":["#2","#1"],"gap":3,"section":"section2","copy":true},
            {"op":"transfer_slides","slides":["#2","#4"],"gap":1,"section":"section1","copy":false}
        ],
    });
    let new_book = copy("Расчёт.xlsx");
    let calculation = json!({
        "path": book, "revision": revision(&book), "output": new_book, "key": "расчёт",
        "before": ["C2=37.5"], "expect": ["C2=50"],
        "edits": [{"op": "set_cells", "at": "A2", "values": [[4]]}],
    });
    // Запрос, загрузка, модель и отчёт должны давать один ответ в CLI и MCP.
    let analysis = json!({
        "path": book, "revision": revision(&book),
        "output": copy("Модель.xlsx"), "key": "запросы и модель",
        "expect": ["Отчёт!D1=17", "Отчёт!E1=0"],
        "edits": [
            {"op":"set_query","name":"Группы","text":"#table({\"Код\", \"Группа\"}, {{1, \"А\"}, {2, \"Б\"}})"},
            {"op":"set_query","name":"Продажи","text":"#table({\"Код\", \"Сумма\"}, {{1, 10}, {2, 5}, {1, 7}})"},
            {"op":"load_query","at":"Группы"},
            {"op":"load_query","at":"Продажи","sheet":"Ввод"},
            {"op":"set_model_table","name":"Продажи","sheet":"Продажи"},
            {"op":"set_model_table","name":"Группы","query":"Группы"},
            {"op":"set_relation","from":"Продажи[Код]","to":"Группы[Код]"},
            {"op":"set_measure","at":"Продажи","name":"Итого","formula":"SUM(Продажи[Сумма])"},
            {"op":"set_kpi","at":"Итого","goal":"20","low":80,"high":100},
            {"op":"model_report","name":"Отчёт","plan":{"rows":["Группы[Группа]"],"values":[{"name":"Итого"}]}},
            {"op":"refresh_queries"},
            {"op":"set_cells","at":"Отчёт!D1","values":[["=CUBEVALUE(\"ThisWorkbookDataModel\",\"[Measures].[Итого]\",\"[Группы].[Группа].&[А]\")","=CUBEVALUE(\"ThisWorkbookDataModel\",CUBEKPIMEMBER(\"ThisWorkbookDataModel\",\"Итого\",3),\"[Группы].[Группа].&[А]\")"]]},
            {"op":"refresh_model"},
        ],
    });
    let transform = json!({
        "path":book, "revision":revision(&book), "output":copy("Результат.xlsx"),
        "key":"преобразование", "expect":["Итоги!A2=3","Итоги!B2=1","Итоги!C2=37.5"],
        "edits":[{"op":"transform_range","at":"A1:C2","name":"Итоги","plan":{
            "convert":[{"column":1,"kind":"number"}],"group_by":[1],"totals":[{"column":3,"function":"sum"}]
        }}]
    });
    let filter = json!({
        "path": book, "revision": revision(&book), "output": copy("Отбор.xlsx"), "key":"фильтр",
        "edits": [
            {"op":"set_cells","at":"A3","values":[[7,10],[3,15]]},
            {"op":"filter","at":"A1:C4","column":"A","value":"3"},
            {"op":"filter_values","at":"A1:C4","criteria":[{"column":"A","values":["3","7"]},{"column":"B","values":["10"]}]},
            {"op":"format","at":"C2:C4","number_format":"0.00"},
            {"op":"filter","at":"A1:C4","column":"C","value":"37.50"},
            {"op":"clear_filter","at":"A1:C4"},
            {"op":"set_cells","at":"D2","values":[[45292,"=C2/75"],[45293,0.5],[45292,0.25]]},
            {"op":"format","at":"D2:D4","number_format":"yyyy-mm-dd"},
            {"op":"format","at":"E2:E4","number_format":"hh:mm"},
            {"op":"filter_values","at":"A1:E4","criteria":[{"column":"D","values":["2024-01-01"]},{"column":"E","values":["12:00"]}]},
            {"op":"filter_values","at":"A1:E4","criteria":[{"column":"D","group":"year","values":["2024"]}]},
            {"op":"filter_values","at":"A1:E4","criteria":[{"column":"D","group":"month","values":["2024-01"]}]},
            {"op":"filter_values","at":"A1:E4","criteria":[{"column":"D","group":"mixed","values":["2023","2024-01-01","2025-02"]}]},
        ],
    });
    let clear = json!({
        "path": book, "revision": revision(&book),
        "edits": [
            {"op":"filter","at":"A1:C2","column":"A","value":"7"},
            {"op":"clear_filter","at":"A1:C2"},
        ],
    });
    let structure = json!({
        "path": book, "revision": revision(&book), "output": copy("Строки.xlsx"), "key": "строки",
        "before": ["C2=37.5"], "expect": ["'Март 2027'!D3=37.5"],
        "edits": [{"op": "insert_rows", "at": "Лист1!2:2"},
            {"op": "insert_columns", "at": "Лист1!A:A"},
            {"op": "rename_sheet", "at": "Лист1", "name": "Март 2027"},
            {"op": "set_size", "at": "B:C", "width": 96},
            {"op": "format", "at": "B1:C1", "fill": "#FFF2CC", "align": "center"}],
    });
    // Ошибка приходит на языке запроса, даже если он не разобран.
    let columns = json!({
        "path": book, "revision": revision(&book), "language": "en",
        "edits": [{"op": "insert_rows", "at": "B:C"}],
    });
    let misspelt = json!({"path": book, "language": "en", "odd": 1});
    let text = json!({
        "path": report, "revision": revision(&report), "output": copy("Отчёт.docx"),
        "language": "en",
        "edits": [{"op": "replace_text", "find": "37,5", "with": "50"},
            {"op": "format", "at": "p1", "bold": true, "strike": true, "align": "end",
             "layout":"exact","layout_value":"16","keep_lines": true, "keep_next": false, "widow_control": false, "page_break_before": true},
             {"op":"format","at":"p1","layout":"tabs","layout_value":"36 72 144"},
             {"op":"format","at":"p1","layout":"section","layout_value":"continuous"}],
    });
    let borders = |at: &str| {
        json!({
            "path": report, "revision": revision(&report), "output": copy("Таблица.docx"),
            "edits": [{"op":"add_table","at":"p1","values":[["Цена","Итог"],[12.5,50]]},
                      {"op":"set_table_borders","at":at,"visible":false},
                      {"op":"set_table_borders","at":at,"side":"top","visible":true,"color":"#0145AF","width_pt":1.25}],
        })
    };
    let paper = source("Формулы.docx");
    let equation = |latex: &str, number: usize| {
        json!({
            "path": paper, "revision": revision(&paper), "output": copy("Формулы.docx"),
            "edits": [{"op": "set_equation", "at": "p2", "latex": latex, "number": number}],
        })
    };
    let picture = json!({
        "path": report, "revision":revision(&report),"output":copy("Рисунок.docx"),
        "edits":[{"op":"insert_picture","at":"p1","image":source("печать.png"),"text":"Печать"},
            {"op":"format","at":"p1","layout":"image_wrap","layout_value":"right"}]
    });
    let replacement = json!({
        "path": report, "revision":revision(&report),"output":copy("Замена.docx"),"key":"замена рисунка",
        "edits":[{"op":"insert_picture","at":"p1","image":source("печать.png"),"text":"Печать"},
            {"op":"replace_picture","at":"p1","image":source("печать.png"),"fit":"fit"},
            {"op":"format","at":"p1","layout":"image_correction","layout_value":"10 -15"}]
    });
    let duplicate = json!({
        "path":source("F01.pdf"), "revision":revision(&source("F01.pdf")),
        "output":copy("Дубликаты.pdf"), "key":"дублирование PDF",
        "edits":[{"op":"duplicate_pages","pages":[1,3]}]
    });
    let invoice = source("invoice.pdf");
    let stamp = |image: &str| {
        json!({
            "path": invoice, "revision": revision(&invoice), "output": copy("Накладная.pdf"),
            "key": "печать", "edits": [{"op": "add_image", "page": 1, "image": image,
                "rect": [380, 640, 120, 120], "text": "Печать"}],
        })
    };
    let conflict = json!({
        "path": report, "revision": "00", "output": copy("Нет.docx"),
        "edits": [{"op": "delete", "at": "p1"}],
    });
    let batch = json!({"items": [
        {"id": "план", "new": "markdown", "output": copy("План.md"),
         "edits": [{"op": "set_text", "at": "1", "text": "- [x] Отчёт"}]},
        {"id": "ошибка", "path": book, "revision": "00", "output": copy("Нет.xlsx"), "edits": []},
    ]});
    let office = |format: &str| {
        let path = source("F01.pdf");
        let target = copy(&format!("Страница.{format}"));
        step(
            "export",
            json!({"path": path,"output": target,"format":format,"pages":"1","dpi":48}),
            &[
                "export", &path, &target, "--format", format, "--pages", "1", "--dpi", "48",
            ],
        )
    };
    vec![
        office("docx"),
        office("xlsx"),
        office("pptx"),
        step(
            "export",
            json!({"path":source("F01.pdf"),"output":copy("Рамка.pdf"),"process":"crop:6,8,6,8","pages":"1"}),
            &[
                "export",
                &source("F01.pdf"),
                &copy("Рамка.pdf"),
                "--process",
                "crop:6,8,6,8",
                "--pages",
                "1",
            ],
        ),
        step(
            "export",
            json!({"path":source("Отзыв.pdf"),"output":copy("Пометки.txt"),"format":"annotations","pages":"1"}),
            &[
                "export",
                &source("Отзыв.pdf"),
                &copy("Пометки.txt"),
                "--format",
                "annotations",
                "--pages",
                "1",
            ],
        ),
        step(
            "export",
            json!({"path": source("F01.pdf"), "output": copy("Сведённый.pdf"), "format": "flat_pdf", "pages":"1"}),
            &[
                "export",
                &source("F01.pdf"),
                &copy("Сведённый.pdf"),
                "--format",
                "flat_pdf",
                "--pages",
                "1",
            ],
        ),
        step(
            "export",
            json!({"path": source("F01.pdf"), "output": copy("Отчёт.txt"), "pages": "1"}),
            &[
                "export",
                &source("F01.pdf"),
                &copy("Отчёт.txt"),
                "--pages",
                "1",
            ],
        ),
        step(
            "export",
            json!({"path": source("F01.pdf"), "output": copy("Фото.jpg"), "format": "jpeg", "pages": "3", "dpi": 24}),
            &[
                "export",
                &source("F01.pdf"),
                &copy("Фото.jpg"),
                "--format",
                "jpeg",
                "--pages",
                "3",
                "--dpi",
                "24",
            ],
        ),
        step(
            "snapshot",
            json!({"path": source("F01.pdf"), "image": "3/i1"}),
            &["snapshot", &source("F01.pdf"), "--image", "3/i1"],
        ),
        step("inspect", json!({"path": book}), &["inspect", &book]),
        step(
            "read",
            json!({"path": book, "at": "Лист1!A1:C2"}),
            &["read", &book, "--range", "Лист1!A1:C2"],
        ),
        step(
            "read",
            json!({"path": report, "fields": ["at", "text"], "max_bytes": 2048}),
            &[
                "read",
                &report,
                "--fields",
                "at,text",
                "--max-bytes",
                "2048",
            ],
        ),
        step(
            "search",
            json!({"path": report, "query": "март"}),
            &["search", &report, "март"],
        ),
        step(
            "capabilities",
            json!({"kind": "sheets", "functions": ["ВПР", "XLOOKUP"], "schemas": ["read"],
                "language": "en"}),
            &[
                "capabilities",
                "--kind",
                "sheets",
                "--function",
                "ВПР",
                "--function",
                "XLOOKUP",
                "--schema",
                "read",
                "--lang",
                "en",
            ],
        ),
        edit(
            "apply",
            json!({
                "path":source("F01.pdf"), "revision":revision(&source("F01.pdf")),
                "output":copy("Номера.pdf"), "key":"номера PDF",
                "edits":[{"op":"add_page_labels","at":"1:3","prefix":"Дело-","start":17,"digits":5}]
            }),
        ),
        edit(
            "apply",
            json!({
                "path":source("F01.pdf"), "revision":revision(&source("F01.pdf")),
                "output":copy("Ссылки.pdf"), "key":"ссылки PDF",
                "edits":[
                    {"op":"add_pdf_link","page":1,"rect":[10,20,120,24],"url":"https://example.org/a"},
                    {"op":"set_pdf_link","at":"1/l1","to_page":2,"rect":[10,40,130,24]},
                    {"op":"add_pdf_link","page":2,"rect":[10,50,120,24],"to_page":1},
                    {"op":"delete","at":"2/l1"}
                ]
            }),
        ),
        step(
            "read",
            json!({"path":copy("Ссылки.pdf"), "at":"1/l1"}),
            &["read", &copy("Ссылки.pdf"), "--at", "1/l1"],
        ),
        edit("preview", duplicate.clone()),
        edit("apply", duplicate),
        edit("preview", stale),
        edit("preview", outside),
        edit("preview", chart.clone()),
        edit("apply", chart.clone()),
        edit("apply", chart),
        edit("preview", import.clone()),
        edit("apply", import.clone()),
        edit("apply", import),
        edit("preview", group.clone()),
        edit("apply", group.clone()),
        edit("apply", group),
        edit("preview", analysis.clone()),
        edit("apply", analysis.clone()),
        edit("apply", analysis),
        edit("preview", transform.clone()),
        edit("apply", transform.clone()),
        edit("apply", transform),
        edit(
            "apply",
            json!({
                "path":source("F01.pdf"), "revision":revision(&source("F01.pdf")),
                "output":copy("Удалено.pdf"), "key":"очистка PDF",
                "edits":[{"op":"redact","matching_lines":"Quantity","white_fill":true}]
            }),
        ),
        edit(
            "apply",
            json!({
                "path":source("F01.pdf"), "revision":revision(&source("F01.pdf")),
                "output":copy("Абзац.pdf"), "key":"абзац PDF",
                "edits":[{"op":"set_paragraph","at":"1/2","lines":3,"text":"Раз Два Три Четыре","width":51,"font":"ubuntu_light"}]
            }),
        ),
        edit("preview", calculation.clone()),
        edit("apply", calculation.clone()),
        // Повтор отвечает по журналу и не пишет второй раз.
        edit("apply", calculation),
        edit("apply", structure),
        edit("apply", filter),
        edit(
            "apply",
            json!({
                "path":source("F01.pdf"), "revision":revision(&source("F01.pdf")),
                "output":copy("Отступы.pdf"), "key":"отступы PDF",
                "edits":[{"op":"add_page_labels","at":"1:3","prefix":"Дело-","align":"right","side_margin":24.5,"edge_margin":12}]
            }),
        ),
        edit(
            "apply",
            json!({
                "path":source("F01.pdf"), "revision":revision(&source("F01.pdf")),
                "output":copy("Порядок.pdf"), "key":"перенумерация PDF",
                "edits":[
                    {"op":"add_page_labels","at":"1:3","prefix":"Лист "},
                    {"op":"move_page","at":"1","to":3},
                    {"op":"add_page_labels","at":"1:3","prefix":"Лист ","renumber":true}
                ]
            }),
        ),
        edit(
            "apply",
            json!({
                "path":source("F01.pdf"), "revision":revision(&source("F01.pdf")),
                "output":copy("Пропуск.pdf"), "key":"пропуск PDF",
                "edits":[
                    {"op":"add_page_labels","at":"1:2"},
                    {"op":"add_page_labels","at":"1:3","renumber":true}
                ]
            }),
        ),
        edit("preview", clear),
        edit("preview", columns),
        edit("preview", misspelt),
        edit("apply", text),
        edit("preview", borders("t2")),
        edit("apply", borders("t1")),
        edit("apply", conflict),
        step(
            "read",
            json!({"path": paper, "at": "p2"}),
            &["read", &paper, "--range", "p2"],
        ),
        edit("preview", equation(r"\frac{a}{b", 1)),
        edit("preview", equation("x", 2)),
        edit("preview", equation("x", 3)),
        edit("apply", equation(r"\frac{a_1^2}{b+c}", 1)),
        edit("preview", picture.clone()),
        edit("apply", picture),
        edit("preview", replacement.clone()),
        edit("apply", replacement.clone()),
        edit("apply", replacement),
        edit("preview", stamp(&source("печать.png"))),
        edit("apply", stamp(&source("печать.png"))),
        edit("apply", stamp("/etc/hostname")),
        edit("batch", batch),
        step(
            "verify",
            json!({"path": new_book, "expect": ["C2=50"], "source": book}),
            &["verify", &new_book, "--expect", "C2=50", "--source", &book],
        ),
        step(
            "verify",
            json!({"path": new_book, "expect": ["C2=51"]}),
            &["verify", &new_book, "--expect", "C2=51"],
        ),
        step(
            "read",
            json!({"path": "/etc/hostname"}),
            &["read", "/etc/hostname"],
        ),
    ]
}
