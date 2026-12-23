<picture>
  <source media="(prefers-color-scheme: dark)" srcset="apps/desktop/assets/ink/logo-dark.png">
  <img src="apps/desktop/assets/ink/logo.png" alt="RustOffice by dubr1k" width="420">
</picture>

**English** · [Русский](README.ru.md)

# RustOffice

RustOffice is a desktop office suite written in Rust for macOS, Windows and Linux. Keep a report, its spreadsheet, a slide deck, your Markdown notes and a PDF open in the same window. Each tab keeps its own selection, zoom level and undo history. The interface is available in English and Russian.

**Development build.** Testing for 1.0 is still in progress. Start with copies of your files. The [compatibility matrix](docs/compatibility.md) distinguishes editing from preview and lists what may change when you save.

## Five editors

| Editor | Try it with | What you can do |
|---|---|---|
| Writer | DOCX | Apply paragraph styles, edit tables, cite sources and generate a bibliography. |
| Sheets | XLSX | Recalculate formulas, filter rows, build charts and run Goal Seek. |
| Slides | PPTX | Snap shapes to guides, space them evenly and change the font across a selection. |
| Markdown | MD, TXT | Edit text, task lists and tables. Source highlighting does not execute code. |
| PDF | PDF | Edit text and images, redact content and recognize scanned text with optional OCR. |

## Run from source

Install [Rust](https://rustup.rs/) 1.95 or later with Cargo and a native linker. On macOS, install the Xcode Command Line Tools. On Linux, check the [build environment](tools/ci/linux.Dockerfile) for system packages such as `pkg-config` and `libssl-dev`. Run these commands in a graphical session:

```sh
git clone https://github.com/dubr1k/rustoffice.git
cd rustoffice
cargo run --locked --release -p ro-desktop
```

Cargo builds and opens the desktop app. For a first test, copy the [month-end sample folder](fixtures/synthetic/monthly-report/en/) outside the repository. Open `plan.md` and `report.docx` in separate tabs. In `plan.md`, change `- [ ] Check the report` to `- [x] Check the report`. Save the copy, close it and reopen it. The task should still be checked.

### Working in the window

- Press **Ctrl+Shift+P** (**⇧⌘P** on Mac) to find a command. Type part of its name, use the arrow keys and press Enter. In a narrow window, use the magnifying glass next to the toolbar selector.
- Switch between the compact toolbar, the two-row toolbar and the tabbed ribbon. In Writer, Sheets and Slides, click a font size arrow or drag it horizontally. Undo the whole drag in one step. The **Aa** button in the left pane changes its text size (12–24 pt), not the document.
- In Writer’s ribbon, choose **References → Sources and citations… → New source…**. Save the source, select it and insert a citation in the text, a footnote or an endnote. In an empty paragraph, select **Only cited sources** and click **Bibliography**. After editing, use **Update fields**. See [DOCX limitations](docs/decisions/0068-bibliography.md).

### Packaging

Run the script from the repository root. Choose a new output directory for each build. The linked guides cover installation and removal.

| Target | Command | Result |
|---|---|---|
| [macOS](packaging/macos/README.md) | `sh packaging/macos/build.sh` | Locally signed `artifacts/macos/RustOffice.app`, not notarized. |
| [Linux](packaging/linux/README.md) | `sh packaging/linux/build.sh` | A `.tar.gz` archive with a per-user installer. |
| [Windows x64](packaging/windows/README.md) | `sh packaging/windows/build.sh` | An unsigned ZIP built on Linux with Docker or `cargo-xwin`. |

Scan recognition requires [Tesseract 5](https://github.com/tesseract-ocr/tesseract) and language data such as `eng` or `rus`. You can open and edit PDFs without it.

## Automation and AI

The desktop app, the `rustoffice` CLI and the `rustoffice-mcp` server share document operations. File commands need neither a GUI nor a language model. To inspect available capabilities without opening a document:

```sh
cargo run --locked --release -p ro-cli -- capabilities --json
```

The command prints JSON. The [agent guide](skills/README.md) explains how to set up the CLI, MCP server and six skills, and how to restrict access to specific folders. The built-in assistant can use a local model. External providers require explicit configuration. Review suggested edits before applying them.

## Compatibility and development

Support varies by operation. For example, Sheets can preserve a formula and its last saved value without recalculating it if the function requires an external service. Editing an existing iWork file does not imply that RustOffice can create one from scratch.

The following documents are in Russian:

- [Roadmap](PLAN.md) · [Architecture](docs/architecture.md) · [Dependency policy](docs/dependencies.md)
- [CLI and MCP contract](docs/agent-interfaces.md) · [Excel formula coverage](docs/excel-formulas.md) · [Excel comparisons](docs/compatibility-results/2026-12-20-excel.md)
- Test reports for specific builds: [macOS](docs/compatibility-results/2026-12-20-macos.md), [Linux](docs/compatibility-results/2026-12-20-linux.md), [Windows 11](docs/compatibility-results/2026-12-21-windows.md), [CachyOS](docs/compatibility-results/2026-12-21-cachyos.md) and [slide guides](docs/compatibility-results/2026-12-23-guides.md).

Development takes place on [GitHub](https://github.com/dubr1k/rustoffice) in `main`. When [reporting a problem](https://github.com/dubr1k/rustoffice/issues), include your OS, commit, steps to reproduce and expected result. Use synthetic examples instead of private documents.

## License

No license has been selected for the project yet. Third-party assets retain their own licenses.
