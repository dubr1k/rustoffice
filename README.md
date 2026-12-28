<picture>
  <source media="(prefers-color-scheme: dark)" srcset="apps/desktop/assets/ink/logo-dark.png">
  <img src="apps/desktop/assets/ink/logo.png" alt="RustOffice by dubr1k" width="420">
</picture>

**English** · [Русский](README.ru.md) · [![Build for macOS, Windows and Linux](https://github.com/dubr1k/rustoffice/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/dubr1k/rustoffice/actions/workflows/build.yml)

# RustOffice

[Download 0.1.0](https://github.com/dubr1k/rustoffice/releases/tag/v0.1.0) · [Installation](docs/install.md) · [Editors](#five-editors) · [Run from source](#run-from-source) · [Contributing](#contributing)

RustOffice is a desktop office suite written in Rust for macOS, Windows and Linux. Keep a report, its spreadsheet, a slide deck, your Markdown notes and a PDF open in the same window. Each tab keeps its own selection, zoom level and undo history. The interface is available in English and Russian.

**Version 0.1.0.** This is the first public release for testing. Start with copies of your files. The [compatibility matrix](docs/compatibility.md) distinguishes editing from preview and lists what may change when you save.

## Five editors

These macOS screenshots show five documents from a fictional City Gardens project open in tabs. Click a screenshot to see it at full size.

[![Slides in dark mode with the City Gardens title slide and slide thumbnails](docs/screenshots/macos/en/slides.png)](docs/screenshots/macos/en/slides.png)

| Writer · DOCX | Sheets · XLSX |
|:---:|:---:|
| [![Writer with a document outline and a garden attendance report](docs/screenshots/macos/en/writer.png)](docs/screenshots/macos/en/writer.png) | [![Sheets with monthly visitor counts and a column chart](docs/screenshots/macos/en/sheets.png)](docs/screenshots/macos/en/sheets.png) |
| **Markdown · MD** | **PDF** |
| [![Markdown with the plan and its preview side by side](docs/screenshots/macos/en/markdown.png)](docs/screenshots/macos/en/markdown.png) | [![PDF showing a tour schedule and the OCR button on the ribbon](docs/screenshots/macos/en/pdf.png)](docs/screenshots/macos/en/pdf.png) |

| Editor | Try it with | What you can do |
|---|---|---|
| Writer | DOCX | Apply paragraph styles, edit tables, cite sources and generate a bibliography. |
| Sheets | XLSX | Recalculate formulas, filter rows, build charts and run Goal Seek. |
| Slides | PPTX | Snap shapes to guides, space them evenly and change the font across a selection. |
| Markdown | MD, TXT, source files | Edit text, task lists and tables. Choose indentation, highlight matching brackets and fold blocks in the [code editor](docs/decisions/0124-code-editing.md). |
| PDF | PDF | Edit text and images, redact content and recognize scanned text with optional OCR. |

## Installation

Download the archive for your system below and check its hash against [SHA256SUMS](https://github.com/dubr1k/rustoffice/releases/download/v0.1.0/SHA256SUMS) before extracting it. Each archive includes the desktop app, CLI and MCP server. You can install it without Rust or a GitHub account.

| System | Archive for 0.1.0 | After extraction |
|---|---|---|
| [Mac with Apple silicon](docs/install.md#macos) | [RustOffice-0.1.0-macos-arm64.zip](https://github.com/dubr1k/rustoffice/releases/download/v0.1.0/RustOffice-0.1.0-macos-arm64.zip) | Drag `RustOffice.app` to Applications. |
| [Intel Mac](docs/install.md#macos) | [RustOffice-0.1.0-macos-x86_64.zip](https://github.com/dubr1k/rustoffice/releases/download/v0.1.0/RustOffice-0.1.0-macos-x86_64.zip) | Drag `RustOffice.app` to Applications. |
| [Windows x64](docs/install.md#windows) | [RustOffice-0.1.0-windows-x64.zip](https://github.com/dubr1k/rustoffice/releases/download/v0.1.0/RustOffice-0.1.0-windows-x64.zip) | Run `install.ps1` in PowerShell from the extracted folder. |
| [Linux x64](docs/install.md#linux) · glibc 2.39+, OpenSSL 3 | [rustoffice-0.1.0-linux-x86_64.tar.gz](https://github.com/dubr1k/rustoffice/releases/download/v0.1.0/rustoffice-0.1.0-linux-x86_64.tar.gz) | Run `sh install.sh` in the installer directory without sudo. |

The [installation guide](docs/install.md) covers verification, first launch, optional OCR, updates, rollback and removal. Mac builds use ad hoc signing without notarization. Windows executables are unsigned.

## Run from source

Install [Rust](https://rustup.rs/) 1.95 or later with Cargo and a native linker. On macOS, install the Xcode Command Line Tools. On Linux, check the [build environment](tools/ci/linux.Dockerfile) for system packages such as `pkg-config` and `libssl-dev`. Run these commands in a graphical session:

```sh
git clone https://github.com/dubr1k/rustoffice.git
cd rustoffice
cargo run --locked --release -p ro-desktop
```

Cargo builds and opens the desktop app. For a first test, copy the [month-end sample folder](fixtures/synthetic/monthly-report/en/) outside the repository. Open `plan.md` and `report.docx` in separate tabs. In `plan.md`, change `- [ ] Check the report` to `- [x] Check the report`. Save the copy, close it and reopen it. The task should still be checked.

### Working in the window

- Press **Ctrl+Shift+P** (**⇧⌘P** on Mac) to find a command. Type part of its name, use the arrow keys and press Enter. In a narrow window, use the keyboard icon.
- Click the magnifying glass or press **Ctrl+F** (**⌘F** on Mac) to find and replace text in the document.
- Press **F7** to check Russian and US English spelling offline. **Ignore** lasts until you quit. **Add to dictionary** remembers the word on this computer. Use **Dictionary** to find, add or remove words. Toggle **Underline mistakes** to hide or show the red squiggles.
- Switch between the compact toolbar, the two-row toolbar and the tabbed ribbon. In Writer, Sheets and Slides, click a font size arrow or drag it horizontally. Undo the whole drag in one step. The **Aa** button in the left pane changes its text size (12–24 pt), not the document.
- In Markdown, choose **Edit** to type in formatted text. **Preview** shows the result without a text cursor in the body. Tasks and table cells remain interactive.
- Click the **clock** next to the inspector or choose **File → Version history**. Select a version on the right, then choose **Compare**, **Open a copy** or **Restore…**. Before a major change, click **Save version** and give it a name such as “Before review”. Use the **Named** filter to find it later. [History is local](docs/decisions/0061-versions.md) and tied to the file path.
- When an agent proposes edits to an open tab, compare **Before** and **Proposed** in the assistant panel. Choose **Accept all** or **Reject**. Undo the whole proposal with **Ctrl+Z** (**⌘Z** on Mac).
- In Writer’s ribbon, choose **References → Sources and citations… → New source…**. Save the source, select it and insert a citation in the text, a footnote or an endnote. In an empty paragraph, select **Only cited sources** and click **Bibliography**. After editing, use **Update fields**. See [DOCX limitations](docs/decisions/0068-bibliography.md).

### Packaging

[GitHub Actions](.github/workflows/build.yml) builds packages when source or packaging files change on `main`. To start a build manually, choose **Actions → Build RustOffice → Run workflow**. See the [build and verification notes](tools/ci/README.md) in Russian.

For a local build, run the script from the repository root. Choose a new output directory for each build.

| Target | Command | Result |
|---|---|---|
| [macOS](packaging/macos/README.md) | `sh packaging/macos/build.sh` | Locally signed `artifacts/macos/RustOffice.app`, not notarized. |
| [Linux](packaging/linux/README.md) | `sh packaging/linux/build.sh` | A `.tar.gz` archive with a per-user installer. |
| [Windows x64](packaging/windows/README.md) | `sh packaging/windows/build.sh` | A ZIP of MSVC binaries built in Git Bash on Windows or with Docker or `cargo-xwin` on Linux. |

Scan recognition requires [Tesseract 5](https://github.com/tesseract-ocr/tesseract) and language data such as `eng` or `rus`. You can open and edit PDFs without it.

## Automation and AI

The desktop app, the `rustoffice` CLI and the `rustoffice-mcp` server share document operations. File commands need neither a GUI nor a language model. To inspect available capabilities without opening a document:

```sh
cargo run --locked --release -p ro-cli -- capabilities --json
```

The command prints JSON. The [agent guide](skills/README.md) explains how to set up the CLI, MCP server and six skills, and how to restrict access to specific folders. The built-in assistant can use a local model. External providers require explicit configuration. Review suggested edits before applying them.

## Project map

The desktop app, CLI and MCP server share the same [commands](crates/commands/). If a cell shows the wrong number, trace it from the file through calculation to the screen.

| What to check | Where to look |
|---|---|
| Value read from the XLSX file | [XLSX parser](crates/formats/xlsx/) |
| Result of a formula | [Calculation engine](crates/calc/) |
| How the cell appears on screen | [Sheets grid](crates/views/sheets/) |
| Where to change a ribbon button | [Ribbon](apps/desktop/src/toolbar/ribbon/) and [shared controls](crates/views/kit/) |

```text
rustoffice/
├── apps/                  Entry points
│   ├── desktop/           App window, ribbon and inspector
│   ├── cli/               Command-line interface
│   └── mcp/               MCP server
├── crates/                Shared Rust libraries
│   ├── shell/             Tabs, focus and drafts
│   ├── agent_access/      File access for CLI and MCP
│   ├── commands/          Document operations
│   ├── documents/         File detection and opening
│   ├── session/           Edit history and revisions
│   ├── editors/           Models and operations for each editor
│   ├── formats/           File readers and writers
│   ├── calc/              Formulas and recalculation
│   ├── objects/           Shapes, charts and comments
│   ├── layout/            Page, text and grid layout
│   ├── views/             Editor work areas
│   ├── render/            PDF rendering
│   ├── platform/          OS integration and printing
│   ├── services/          OCR, storage and collaboration
│   ├── ai/                Models, context and suggested edits
│   └── i18n/              English and Russian interfaces
├── fixtures/synthetic/    Samples with fictional data
├── tools/                 Checks, benchmarks and sample generators
├── packaging/             Build scripts for each OS
├── skills/                Instructions for external agents
└── docs/                  Architecture, decisions and test reports
```

This tree shows the main folders. See [Cargo.toml](Cargo.toml) for the full package list and the [workspace map](docs/architecture.md#карта-cargo-workspace) for details in Russian.

## Compatibility and development

Support varies by operation. For example, Sheets can preserve a formula and its last saved value without recalculating it if the function requires an external service. Editing an existing iWork file does not imply that RustOffice can create one from scratch.

The following documents are in Russian:

- [Roadmap](PLAN.md) · [Architecture](docs/architecture.md) · [Dependency policy](docs/dependencies.md)
- [CLI and MCP contract](docs/agent-interfaces.md) · [Excel formula coverage](docs/excel-formulas.md) · [Excel comparisons](docs/compatibility-results/2026-12-20-excel.md)
- Test reports for specific builds: [macOS](docs/compatibility-results/2026-12-20-macos.md), [Linux](docs/compatibility-results/2026-12-20-linux.md), [Windows 11](docs/compatibility-results/2026-12-21-windows.md), [CachyOS](docs/compatibility-results/2026-12-21-cachyos.md) and [slide guides](docs/compatibility-results/2026-12-23-guides.md).

## Contributing

The `main` branch is protected. We accept contributions through pull requests (PRs).

1. [Fork the repository](https://github.com/dubr1k/rustoffice/fork) on GitHub. Clone your fork and create a branch from an up-to-date `main`.
2. Keep each PR focused on one task. Add a test for any behavior change. Check formatting and run tests for the affected packages.
3. Push the branch to your fork and [open a PR](https://github.com/dubr1k/rustoffice/compare) against `dubr1k/rustoffice:main`. Explain what changed, why and how you tested it. For UI changes, include your OS and a screenshot.

<details>
<summary>Writer example using a new fork</summary>

Replace `YOUR-LOGIN` with your GitHub username. For another editor, use the package name from its `Cargo.toml`.

```sh
git clone https://github.com/YOUR-LOGIN/rustoffice.git
cd rustoffice
git switch -c fix/writer-selection
```

Make your changes. Use `git add -p` to select individual changes. Stage new files by name with `git add` before committing.

```sh
cargo fmt --all -- --check
cargo test --locked -p ro-writer
git add -p
git commit
git push -u origin fix/writer-selection
```

On GitHub’s comparison page, select **compare across forks**. Choose `dubr1k/rustoffice` and `main` on the left, then your fork and `fix/writer-selection` on the right.

</details>

When [reporting a problem](https://github.com/dubr1k/rustoffice/issues), include your OS, commit, steps to reproduce and expected result. Use synthetic examples instead of private documents.

## License

No license has been selected for the project yet. Third-party materials retain their own licenses. [Third-party components and notices for 0.1.0](https://github.com/dubr1k/rustoffice/releases/download/v0.1.0/THIRD-PARTY-NOTICES.txt).
