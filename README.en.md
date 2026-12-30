<picture>
  <source media="(prefers-color-scheme: dark)" srcset="apps/desktop/assets/ink/logo-dark.png">
  <img src="apps/desktop/assets/ink/logo.png" alt="RustOffice by dubr1k" width="420">
</picture>

[Русский](README.md) · **English** · [![Build for macOS, Windows and Linux](https://github.com/dubr1k/rustoffice/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/dubr1k/rustoffice/actions/workflows/build.yml) · [Apache-2.0](LICENSE)

# RustOffice

[Download the latest release](https://github.com/dubr1k/rustoffice/releases/latest) · [Installation](#installation) · [Editors](#five-editors) · [Code editor](#code-editor) · [LaTeX](#latex) · [Run from source](#run-from-source) · [Contributing](#contributing)

RustOffice is a desktop office suite written in Rust for macOS, Windows and Linux. Keep a report, its spreadsheet, a slide deck, your Markdown notes, a PDF and source code open in the same window. Each tab keeps its own selection, zoom level and undo history. The interface is available in English and Russian.

**Version 0.1.3.** This version is for testing. Start with copies of your files. The [compatibility matrix](docs/compatibility.md) distinguishes editing from preview and lists what may change when you save.

## Five editors

[Writer](#writer) · [Sheets](#sheets) · [Slides](#slides) · [Markdown](#markdown) · [PDF](#pdf) · [Shared features](#working-in-the-window)

These macOS screenshots show five documents from a fictional City Gardens project open in tabs. Click a screenshot to see it at full size.

[![Slides in dark mode with the City Gardens title slide and slide thumbnails](docs/screenshots/macos/en/slides.png)](docs/screenshots/macos/en/slides.png)

| Writer · DOCX | Sheets · XLSX |
|:---:|:---:|
| [![Writer with a document outline and a garden attendance report](docs/screenshots/macos/en/writer.png)](docs/screenshots/macos/en/writer.png) | [![Sheets with monthly visitor counts and a column chart](docs/screenshots/macos/en/sheets.png)](docs/screenshots/macos/en/sheets.png) |
| **Markdown · MD** | **PDF** |
| [![Markdown with the plan and its preview side by side](docs/screenshots/macos/en/markdown.png)](docs/screenshots/macos/en/markdown.png) | [![PDF showing a tour schedule and the OCR button on the ribbon](docs/screenshots/macos/en/pdf.png)](docs/screenshots/macos/en/pdf.png) |

Click **Review** above the document. Use **Author** to set your name once for all tabs. In Writer, turn on **Track changes**. On the ribbon, choose **Review → Track changes**. Start a comment in Writer, Sheets or Slides, or annotate a selection in PDF. In Markdown, check edits since opening or browse version history.

Drop a PNG or JPEG into an open Writer document, spreadsheet, slide or PDF page. Drag a corner handle to resize the picture proportionally.

### Writer

Apply heading styles to a **DOCX** report to build a table of contents and navigate sections in the left pane.

- Set up lists, indents, tab stops, spacing, columns, headers and footers. Click the word count to see statistics for the document or just the selection.
- Merge and split table cells and align their contents. Insert pictures and charts, and preview equations as you type.
- Add [captions and cross-references](docs/decisions/0066-contents-captions.md), footnotes, endnotes and a bibliography. After moving sections, press **F9** to update fields.
- Leave comments, track changes and accept or reject edits individually or in groups. [Compare two copies](docs/decisions/0071-document-comparison.md) to see text differences as tracked changes in a new tab.

<details>
<summary>How to cite a source and build a bibliography</summary>

On the ribbon, choose **References → Sources and citations… → New source…**. Save the source, select it and insert a citation in the text, a footnote or an endnote. In an empty paragraph, select **Only cited sources** and click **Bibliography**. After editing, use **Update fields**. See [bibliographies in DOCX](docs/decisions/0068-bibliography.md).

</details>

### Sheets

Use **XLSX** workbooks to check calculations and build reports. Import and export tabular data as CSV or TSV.

- In a build from `main`, click **fx** beside the formula bar. Search by name or description, hover for help and press **Enter** to insert a function. Alternatively, type `=SU`, select **SUM** with the arrow keys and press **Tab**. Drag from B2 to B10. **F4** cycles through reference types, **Next** starts another argument and **Enter** commits the formula.
- Enter formulas in English or Russian, name ranges and fill cells automatically. Copy `=B2*$F$1` down one row and it becomes `=B3*$F$1`. The `$` signs keep both formulas linked to the rate in `F1`. Press **F9** to recalculate the workbook.
- Freeze rows and columns, validate input and apply conditional formatting. Sort rows and filter several columns at once.
- Build [pivot tables](docs/decisions/0073-pivot-tables.md) and charts, and filter results with slicers. Compare scenarios or use Goal Seek to find the unit price that would meet a revenue target.
- To total sales by region, select the data with its headers and open [**Transform range**](docs/decisions/0114-range-transform.md) in the inspector. Group by region, sum the sales column and check the preview. The new sheet contains the resulting values. Run the transformation again when the source changes.

Version 0.1.3 calculates **509 of 524** functions in the [Excel function catalog](docs/excel-formulas.md). See the [15 remaining functions](crates/calc/catalog/gaps.tsv) and the [Excel for Mac comparison](docs/compatibility-results/2026-12-27-excel-mac.md) for known numerical differences.

### Slides

Build a **PPTX** deck and rehearse it in the same window.

- In a build from `main`, open **Design → Templates** or **Slide design** on the compact toolbar. The top cards change colors and fonts on slides using the current master. The bottom cards open a four-slide deck in a new tab. Choose Studio for a portfolio, Orbit for a product demo, Atlas for a report or Edition for a lecture.
- Choose a theme and layout, then add text, tables, pictures and charts. In the slide sorter, organize slides into sections, reorder them and copy groups to another presentation.
- When moving or resizing shapes, use [guides](docs/decisions/0116-slide-guides.md) to line up edges and centers, match sizes and keep gaps even.
- Set transitions and animation effects, and add speaker notes. For a shorter talk, create a [custom show](docs/decisions/0079-slide-shows.md) from selected slides while keeping the full deck intact.
- **F5** starts the configured show. **Shift+F5** starts from the current slide. Use **Alt+F5** (**⌥F5** on Mac) for Presenter View. Rehearse with a timer and save the time spent on each slide. Recording narration requires microphone access.

### Markdown

Open a `.md`, `.markdown` or `.mdown` file. **Source** shows all the markup, **Edit** reveals it at the cursor and **Split** shows the source and preview side by side.

- In **Preview**, check off tasks and edit cells in [GitHub Flavored Markdown tables](docs/decisions/0120-markdown-tables.md). Add or remove rows and columns and set column alignment. Use the source for nested tables or rows with uneven cell counts.
- Follow headings and links such as `[[Plan#Deadlines]]`. Preview local images, equations and [Mermaid diagrams](docs/decisions/0031-markdown-diagrams-links.md), including flowcharts and sequence diagrams.
- Export notes as HTML, DOCX or PDF. The editor opens `.txt` and `.log` files as plain text.

### PDF

- Reorder, rotate and extract pages. Add bookmarks and links, or compare two pages from the same file side by side.
- Edit lines and [paragraphs within a single column](docs/decisions/0123-pdf-editing.md). Copy images between PDF tabs, crop them and adjust their rotation. A pasted image becomes a stamp.
- Fill in forms, annotate pages and draw with the pen. Calibrate a drawing against a known distance to measure length, perimeter and area.
- On scans, even out the background and correct skew or perspective. Click **OCR** in the status bar to recognize a region, selected pages or the whole document. Add the recognized text as a searchable layer. Install [Tesseract and language data](docs/install.md#first-launch-and-ocr) separately.
- Export text and pictures to DOCX, simple numeric tables to XLSX or pages to PPTX. By default, each slide contains a page image. TXT, PNG and JPEG are also available.

**Before sharing a PDF**, remember that cropping a page or marking an area for redaction leaves the underlying data in the file. To [remove the content](docs/decisions/0083-pdf-redaction.md), choose **Remove marked content…** and inspect the resulting copy.

## Code editor

Open a file with **Ctrl+O** (**⌘O** on Mac). RustOffice selects the language from the extension. For example, `report.py` opens as Python and `tasks.ts` as TypeScript. Click a function or class in the left pane to jump to its declaration.

**13 languages** — Python, Rust, C, C++, C#, Swift, Go, Java, Kotlin, JavaScript, TypeScript, Shell and SQL. The editor also recognizes JSX and TSX, JSON and JSONL, YAML and TOML. See [all file extensions](crates/editors/source/src/language.rs).

- **Reading code.** The editor uses a monospaced font, line numbers and syntax highlighting. It highlights the full current line and matching `()`, `[]` and `{}` next to the cursor.
- **Indentation.** Next to the language name or on the **Home** ribbon tab, choose **Auto**, **2 spaces**, **4 spaces** or **Tabs**. The setting applies as you type. Existing lines keep their indentation.
- **Nesting.** Turn on **Indent guides** to see how blocks nest. **Whitespace** shows dots for spaces and arrows for tabs.
- **Folding.** Click the triangle next to a line number to collapse or expand a block. Search reveals matches inside folded blocks. Saving includes all hidden lines.

| Action | Windows and Linux | macOS |
|---|---|---|
| Keep the current indent or increase it after a block opener | `Enter` | `Enter` |
| Start a line without indentation | `Shift+Enter` | `⇧Enter` |
| Indent or outdent selected lines | `Tab` / `Shift+Tab` | `Tab` / `⇧Tab` |
| Fold the block starting on this line | `Ctrl+Alt+[` | `⌥⌘[` |
| Expand all blocks in the file | `Ctrl+Alt+]` | `⌥⌘]` |
| Find and replace | `Ctrl+F` | `⌘F` |

Try typing `def total(values):` in `report.py` and press **Enter**. The new line is indented by one level. Type `return sum(values)`, fold the function and search for `sum`. The editor expands the function and highlights the match.

**F7** checks spelling in comments and message strings. It can also flag mismatched brackets, an unclosed block comment or a missing delimiter in a multiline string. Click the message to jump to the first structural issue. Structural checks skip Shell and YAML. The editor [analyzes the source](docs/decisions/0124-code-editing.md) without compiling, type-checking or running the program.

For **VBA macros**, press **Alt+F11** (**⌥F11** on Mac) to open the [**VBA code** panel](docs/decisions/0102-vba-editor.md). **Code view** offers the same indentation and display settings. With the cursor in VBA code, **F9** toggles a breakpoint, **F8** steps into a procedure and **F5** runs or resumes it. RustOffice supports a subset of the Office object models.

## LaTeX

In a [LaTeX project](docs/decisions/0106-latex-project.md), edit the `.tex` source and included files, manage references and work with a bibliography. Press **F12** to jump to a label definition, bibliography entry or included file. **Split** shows the source alongside the typeset pages. The inspector reports missing files and unknown commands.

Writer lays out the pages for PDF and DOCX export. Line and page breaks can differ from TeX. RustOffice supports [a subset of packages](docs/decisions/0108-latex-packages.md). TikZ and EPS are unsupported.

## Installation

[Changelog](CHANGELOG.en.md) · **[RustOffice Updates](docs/install.md#updates-and-rollback)** are available from 0.1.1. Open the command palette and type `GitHub`. Check manually (the default), download automatically or install on exit.

Choose the download for your system. Each package includes the desktop app, CLI and MCP server. You can install it without Rust or a GitHub account.

| System | Download 0.1.3 | How to install |
|---|---|---|
| [Mac with Apple silicon](docs/install.md#macos) | [RustOffice-0.1.3-macos-arm64.zip](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/RustOffice-0.1.3-macos-arm64.zip) | Extract the ZIP and drag `RustOffice.app` to Applications. |
| [Intel Mac](docs/install.md#macos) | [RustOffice-0.1.3-macos-x86_64.zip](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/RustOffice-0.1.3-macos-x86_64.zip) | Extract the ZIP and drag `RustOffice.app` to Applications. |
| [Windows x64](docs/install.md#windows) | **[EXE installer](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/RustOffice-0.1.3-windows-x64-Setup.exe)** | Double-click the file, choose **Install**, then **Finish**. |
| [Linux x64](docs/install.md#linux) · glibc 2.39+, OpenSSL 3 | [rustoffice-0.1.3-linux-x86_64.tar.gz](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/rustoffice-0.1.3-linux-x86_64.tar.gz) | Extract the archive and run `sh install.sh` in the installer directory without sudo. |

On Windows, the installer, app, CLI and MCP server share the Ink octopus icon. All five downloads are covered by [SHA256SUMS](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/SHA256SUMS) and [its signature](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/SHA256SUMS.sig).

To run on Windows without installing, extract the [portable ZIP with the octopus icon](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/RustOffice-0.1.3-windows-x64.zip) and open `rustoffice-desktop.exe`.

The [installation guide](docs/install.md) covers verification, first launch, optional OCR, updates, rollback and removal. Mac builds use ad hoc signing without notarization. Windows executables are unsigned.

## Working in the window

- **Find text.** Click the magnifying glass in the tab strip or press **Ctrl+F** (**⌘F** on Mac). **Enter** and **Shift+Enter** move between matches. **Esc** closes the bar. Replace is unavailable in this bar for PDFs and read-only documents.
- **Find a command.** Press **Ctrl+Shift+P** (**⇧⌘P** on Mac), type part of a command name, use the arrow keys and press **Enter**. In a narrow window, use the keyboard icon.
- **Spelling.** Press **F7** to [check Russian and US English spelling](docs/decisions/0060-spelling.md) offline. **Ignore** lasts until you quit. **Add to dictionary** remembers the word on this computer. Use **Dictionary** to find, add or remove words. Toggle **Underline mistakes** to hide or show the red squiggles.
- **Appearance.** Open **⋯ → Settings → Interface** to choose the compact toolbar, the two-row toolbar or the tabbed ribbon. Turn on **View → Theme → Tint window by editor** to change the panel color as you switch tabs. Writer uses blue, Sheets green and code amber. This leaves the document unchanged.
- **Text size.** In Writer, Sheets and Slides, click a font size arrow or drag it horizontally. Undo the whole drag in one step. The **Aa** button in the left pane changes the size of navigation labels (12–24 pt).
- **Export.** Save a copy of a Writer, Sheets, Slides or Markdown document as PDF, PDF/A or PNG.
- **Version history.** Click the clock next to the inspector or choose **File → Version history**. Select a version on the right, then choose **Compare**, **Open a copy** or **Restore…**. Before a major change, click **Save version** and give it a name such as “Before review”. Use the **Named** filter to find it later. [History is local](docs/decisions/0061-versions.md) and tied to the file path.
- **Collaboration.** The [session host](docs/decisions/0110-network-coediting.md) admits participants and grants read or edit access. By default, only this computer can connect. For a network session the host selects an address. [Tests between Mac and Linux](docs/compatibility-results/2026-12-27-desktop.md) showed that a direct connection to a Linux host timed out. The same setup worked over SSH.
- **Agent suggestions.** Compare **Before** and **Proposed** in the assistant panel. Choose **Accept all** or **Reject**. Undo the whole proposal with **Ctrl+Z** (**⌘Z** on Mac).

## Run from source

Install [Rust](https://rustup.rs/) 1.95 or later with Cargo and a native linker. On macOS, install the Xcode Command Line Tools. On Linux, check the [build environment](tools/ci/linux.Dockerfile) for system packages such as `pkg-config` and `libssl-dev`. Run these commands in a graphical session:

```sh
git clone https://github.com/dubr1k/rustoffice.git
cd rustoffice
cargo run --locked --release -p ro-desktop
```

Cargo builds and opens the desktop app. For a first test, copy the [month-end sample folder](fixtures/synthetic/monthly-report/en/) outside the repository. Open `plan.md` and `report.docx` in separate tabs. In `plan.md`, change `- [ ] Check the report` to `- [x] Check the report`. Save the copy, close it and reopen it. The task should still be checked.

### Packaging

[GitHub Actions](.github/workflows/build.yml) builds packages when source or packaging files change on `main`. To start a build manually, choose **Actions → Build RustOffice → Run workflow**. See the [build and verification notes](tools/ci/README.md) in Russian.

For a local build, run the script from the repository root. Choose a new output directory for each build.

| Target | Command | Result |
|---|---|---|
| [macOS](packaging/macos/README.md) | `sh packaging/macos/build.sh` | Locally signed `artifacts/macos/RustOffice.app`, not notarized. |
| [Linux](packaging/linux/README.md) | `sh packaging/linux/build.sh` | A `.tar.gz` archive with a per-user installer. |
| [Windows x64](packaging/windows/README.md) | `sh packaging/windows/build.sh` | A ZIP of MSVC binaries built in Git Bash on Windows or with Docker or `cargo-xwin` on Linux. |
| [Windows Setup](packaging/windows/README.md#установщик-exe) | `bash tools/ci/windows-setup/build.sh artifacts/windows/RustOffice-0.1.3-windows-x64.zip artifacts/setup` | An EXE installer and its SHA-256 checksum. Requires NSIS. |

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
- [CLI and MCP contract](docs/agent-interfaces.md) · [Excel formula coverage](docs/excel-formulas.md) · [Excel comparisons](docs/compatibility-results/2026-12-27-excel-mac.md)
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

RustOffice’s own code is licensed under the [Apache License 2.0](LICENSE). You can use it free of charge at home and at work, modify it and include it in commercial products.

When redistributing the software, provide a copy of the license, mark modified files and retain applicable attribution notices. [NOTICE](NOTICE) identifies the author and links to the original project. See the [distribution guide in Russian](docs/distribution-options.md).

Third-party materials retain their own licenses. [Third-party components and notices for 0.1.3](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/THIRD-PARTY-NOTICES.txt).
