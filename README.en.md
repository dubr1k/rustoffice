<picture>
  <source media="(prefers-color-scheme: dark)" srcset="apps/desktop/assets/ink/logo-dark.png">
  <img src="apps/desktop/assets/ink/logo.png" alt="RustOffice" width="420">
</picture>

[Русский](README.md) · **English**

# RustOffice

RustOffice is a desktop office suite written in Rust for macOS, Windows and Linux. Check figures in a spreadsheet, edit a report, prepare slides and annotate a PDF in one window. Each tab keeps its own zoom level, selection and undo history.

The interface is available in English and Russian. Choose a light or dark theme and a compact toolbar or ribbon. To tell editors apart as you switch tabs, turn on **View → Theme → Tint window by editor**.

**[Download 0.1.3](https://github.com/dubr1k/rustoffice/releases/tag/v0.1.3)** · [Installation and OCR](docs/install.md) · [What’s new](CHANGELOG.en.md) · [Roadmap in Russian](PLAN.md)

**Upgrading from 0.1.3.** This app requires a signature for the checksum list before it downloads an update. Releases ship without that signature starting with 0.1.3. Once 0.1.4 is available, [install it manually once](docs/install.md#upgrading-from-013). You can then install future updates on exit if the app is in its standard location.

[Writer](#writer) · [Sheets](#sheets) · [Slides](#slides) · [Markdown](#markdown) · [PDF](#pdf) · [Code editor](#code-editor) · [LaTeX](#latex)

## Screenshots

These five documents from the City Gardens project are open in RustOffice on macOS. Click a screenshot to see it at full size.

[![Slides in dark mode with the City Gardens title slide and slide thumbnails](docs/screenshots/macos/en/slides.png)](docs/screenshots/macos/en/slides.png)

| Writer · DOCX | Sheets · XLSX |
|:---:|:---:|
| [![Writer with a document outline and a garden attendance report](docs/screenshots/macos/en/writer.png)](docs/screenshots/macos/en/writer.png) | [![Sheets with monthly visitor counts and a column chart](docs/screenshots/macos/en/sheets.png)](docs/screenshots/macos/en/sheets.png) |
| **Markdown · MD** | **PDF** |
| [![Markdown with the plan and its preview side by side](docs/screenshots/macos/en/markdown.png)](docs/screenshots/macos/en/markdown.png) | [![PDF showing a tour schedule and the OCR button on the ribbon](docs/screenshots/macos/en/pdf.png)](docs/screenshots/macos/en/pdf.png) |

## Editor features

This section describes **0.1.4 in development**. It has been [tested locally on Mac](docs/compatibility-results/2027-01-01-macos-014-suite.md) and has yet to be published. See the [0.1.3 release notes](CHANGELOG.en.md#013) for changes in the public release.

On the start screen, find recent files by name or folder path, pin favorites and recover multiple drafts at once. Open **File → Version history** to compare saved versions, open a copy or restore an earlier version.

Press **Ctrl+Shift+P** (**⇧⌘P** on Mac) to search for commands. **F7** checks spelling in English and Russian offline.

### Writer

- Format **DOCX** documents with styles, lists, columns, headers and footers. Use headings to build a table of contents and navigate between sections.
- Insert tables, pictures, charts and equations. Add captions, cross-references, footnotes and a bibliography. Press **F9** to update fields.
- Compare two copies of a document, leave comments and accept or reject tracked changes individually or in groups.

### Sheets

- Open **XLSX** workbooks and import or export CSV and TSV files. Freeze rows and columns, filter data and highlight values with conditional formatting.
- Type `=SU`, select **SUM** with the arrow keys and press **Tab**. Drag from B2 to B10 and press **Enter**. **F4** cycles through reference types and **F9** recalculates the workbook.
- Hold **⌘** on Mac or **Ctrl** on Windows and Linux while dragging to add another range. In a function such as `=SUM(A1:A4,C2:C4)`, Sheets inserts the argument separator for you.
- Use **fx** to find a function by name or description. Enter formulas in English or Russian. Sheets calculates **509 of 524** functions in the [Excel function catalog](docs/excel-formulas.md).
- Build Power Query queries with buttons or in M, relate tables in a data model and summarize it in pivot tables with DAX measures.
- Build charts and pivot tables, compare scenarios and use Goal Seek to find the unit price that would meet a revenue target.

### Slides

- Open **Design → Templates** to choose from eight themes for an existing **PPTX** presentation. Start a new deck with Studio, Orbit, Atlas or Edition. Each template includes four slides.
- Arrange text, tables, pictures and charts. Guides help you align objects and space them evenly.
- Set transitions and animations, write speaker notes and time your rehearsal. **F5** starts the configured slide show and **Shift+F5** starts from the current slide.

### Markdown

- Edit the markup directly or choose **Split** to see the source and preview side by side.
- Check off tasks and edit table cells in the preview. Navigate by heading or follow links such as `[[Plan#Deadlines]]`.
- Add images, equations and Mermaid diagrams. Export notes to HTML, DOCX or PDF.

### PDF

- Reorder, rotate and extract pages or compare two pages side by side.
- Edit a paragraph in one column or continue it in the adjacent column on the right when the rows align. Preview both columns before applying the changes.
- Fill in forms, annotate pages and add images. To redact sensitive data, apply permanent redactions and check the resulting copy. Cropping a page leaves hidden content in the file.
- Recognize scanned text and add a searchable text layer. OCR requires [Tesseract and language data](docs/install.md#first-launch-and-ocr).
- Export text and images to DOCX, simple tables to XLSX and pages to PPTX.

### Code editor

Syntax highlighting, symbol navigation, code folding and automatic indentation are available for 13 languages. For example, fold a function in `report.py` and search for text inside it with **Ctrl+F** (**⌘F** on Mac). The editor expands the matching block. **Alt+F11** (**⌥F11** on Mac) opens the VBA panel, where you can step through a subset of Office macros.

### LaTeX

Edit a `.tex` project and its included files, manage a bibliography and preview pages beside the source. **F12** jumps to a label, citation source or included file. Writer handles page layout for PDF and DOCX export, so page breaks can differ from TeX. TikZ and EPS are unsupported.

### File exchange and AI

Writer, Sheets and Slides save supported changes in separate copies of DOC, XLS, PPT, OpenDocument and iWork files. For example, you can change table cell margins in DOC, hide a Numbers sheet or move a Keynote text box. [Limitations](docs/compatibility.md) depend on the file structure. Keep the original and check the copy in the source application.

To review text with a local model, select a passage and review the suggestion before applying it. Tests on Mac used Qwen 4 in LM Studio with selections from large documents. They did not evaluate processing an entire document in one request.

### Co-editing in 0.1.4

The development version uses [RustOffice Relay](packaging/relay/README.en.md) for co-editing. An administrator installs this separate package on a VPS or local network server. The host and guests both connect outbound, so their computers need no incoming ports. Run `sudo rustoffice-relay tui --lang en` to open the dashboard. Press F2 to switch between English and Russian.

The host chooses **File → Collaboration → Co-editing…**, pastes the private profile from the administrator and shares only read or edit invitations. Guests choose **Join with an invitation…** and wait for approval. The host keeps the document tab open. The server forwards encrypted traffic and does not store documents. Invitations from previous versions are incompatible.
