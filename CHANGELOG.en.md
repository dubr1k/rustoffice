## 0.1.4
<!-- summary: Trackpad zoom, PDF columns and Word tables -->

This version is in development.

### Application updates

- If you have the published version 0.1.3 or earlier, install 0.1.4 manually once it is released. You can also go straight to a later release. Save your documents and back up your profile first.
- The 0.1.3 app requires `SHA256SUMS.sig` in every update mode. For future updates, the 0.1.4 app checks the sizes and SHA-256 digests of the checksum list and archive against GitHub Releases. The list no longer needs a separate signature.
- If you installed the app in its standard location, you can install future updates on exit. Update portable copies manually.
- Archive downloads can take up to ten minutes. The previous 45-second limit could interrupt transfers even while data was arriving.

### File exchange and collaboration

- Writer preserves individual cell margins in DOC and ODT. It reads stored results for DOC fields with external links.
- Sheets preserves XLS scenarios and editing restrictions in XLS and ODS. In Calc, charts linked to a sheet update when their source cells change.
- Slides recognizes tables in PPT and preserves custom shows in PPT, PPTX and ODP.
- Copies of Numbers files support hiding and showing sheets. Keynote copies support moving text boxes and looping the presentation. CLI and MCP can save edits to separate DOC, XLS, PPT, ODT, ODS and ODP copies.
- Co-editing now requires a separate RustOffice Relay server on your VPS or local network. The host pastes a private profile and creates fresh invitations. Guests only need an invitation and the host’s approval. Both sides connect outbound. Previous invitations no longer work.
- The RustOffice Relay installer, terminal dashboard and commands support English and Russian. Administrators can edit addresses, test the connection, view the host profile and rotate the key.
- Hosts can resolve conflicting replacements individually, even when they arrive together. For cells, the original address is shown. Restore is blocked if it would overwrite a later edit.
- Participants see a warning when a deletion conflicts with an edit to the same object. Undoing an insertion takes other people's edits into account.
- Saving preferences preserves unknown profile fields. RustOffice protects damaged settings and version history in an unfamiliar format from being overwritten.
- Writer and Slides now distinguish chart data fields in the ribbon and inspector for screen readers. Editing several fields at once keeps all changes.
- When a local model completes a structured request with an empty answer, RustOffice retries once without the schema using the same selection.
- AI selections are measured in characters, including Cyrillic text. Jobs cancelled before processing begins are never sent to the model.

### Power Query and the data model

- Sheets runs Power Query queries: it reads workbook tables, CSV, JSON, XML and other workbooks, then joins, groups and pivots rows. The result is loaded as a table, and loading again refreshes it in place. Queries are saved in the Excel format.
- The data model, similar to Power Pivot, relates tables and evaluates DAX measures, including running totals and the previous year. A report over the measures is built on a new sheet.
- Both sections are in the Sheets inspector. A query reads a file, folder or website only after you allow it. Opening a workbook runs nothing.
- BESSELI, BESSELJ, BESSELK, BESSELY and XIRR are calculated the same way as in Excel. BETA.INV accepts a probability of 1.

### Working with documents

- Writer splits long table rows across pages, respects merged cell formatting and preserves text when exporting multi-page tables to PDF.
- Sheets detects when an ODS file cannot preserve a very hidden sheet and blocks unsupported protection changes in Numbers. Messages for external formulas identify missing inputs.
- Slides keeps embedded recordings and playback settings when saving ODP copies. It checks whether an object can retain its position in Keynote.
- PDF editing accounts for hyphenation and nonbreaking spaces. It checks whether the replacement would cover nearby text or form fields before saving.
- In long source files, jumping to the last line and keeping it visible when zooming is more reliable. Rust declaration search skips strings and comments.
- When editing a PDF paragraph, you can include the adjacent column on the right if its lines align. Preview both columns, including lines that will be cleared, and undo the changes in one step.
- Editing a PDF preserves available word fonts and the hover and pressed states of form fields. Copying images respects cropping, mirroring and masks.
- Writer accounts for individual cell margins and improves page breaks in Word tables with repeated headers and merged cells.
- Sheets improves the accuracy of standard deviation, correlation, covariance and linear forecasts for large, small and closely spaced values.
- Slides inherits title formatting from PowerPoint layouts more accurately, distinguishes animation triggers from their targets and recognizes embedded media without duplicate links.
- Markdown speeds up typing in long files. Enter continues numbering and tasks inside quotes and leaves list examples in code blocks alone.

### Large documents

- Zooming in long Writer documents is smoother. Writer recalculates line and page breaks after the gesture or before you start typing.
- Sheets skips runs of hidden rows and columns when drawing the grid. A merged cell keeps its fill even when a filter hides its first row.
- Markdown keeps the block under the pointer in place more accurately while zooming. The code editor uses less memory on the first insertion in a large file and jumps to the end of Rust source files faster.
- PDF reuses recently displayed zoom levels. During continuous zoom, it draws from the page image and refreshes the high-resolution detail after a short pause.

### Trackpad zoom

- PDF keeps the point under the pointer in place even when the center of the window is on another page. On Mac, pinching stops momentum from the previous scroll.
- Writer and Slides zoom around the point on the page or slide. Sheets keeps the same cell under the pointer. Markdown keeps the current line or preview block in view.
- When pages are fitted individually in PDF, zoom starts at the scale of the page under the pointer. In the gap between pages, the nearest edge stays in place. Previous view restores the scroll position.
- On Mac, simultaneous scrolling and pinching no longer shifts the document. When the slide sorter changes the number of columns, it keeps the thumbnail under the pointer at the same height.

### Saving a copy

- If RustOffice adds an extension and the file already exists, choose another name or enter the full name with its extension and confirm replacement. Save a copy also protects the original document against overwrites.

## 0.1.3
<!-- summary: Nested menus, easier access to settings and editor colors -->

### Nonadjacent ranges in Sheets

- Hold ⌘ on Mac or Ctrl on Windows and Linux to add a range to the selection. Status bar totals count each cell in overlapping ranges once.

### Finding settings

- Open **⋯ → Settings** in the top right of the window. On Mac, you can also use **RustOffice → Settings**. Hover over **Theme**, **Interface** or **Language** to see the choices. The current selection is marked.
- Turn on **View → Theme → Tint window by editor**. Panels change color as you switch tabs. Writer uses blue, Sheets green, Slides orange, Markdown purple and PDF ruby red. High contrast temporarily disables tinting.

### Commands for the active tab

- The **Document** menu shows sections available in the active editor. Look for **Sort and filter** in Sheets, **Slide show** in Slides or **PDF pages** in PDF.
- **File → Export** lists only applicable formats. To find a command by name, open **View → Command palette**.

[Installation and rollback](https://github.com/dubr1k/rustoffice/blob/v0.1.3/docs/install.md#updates-and-rollback)

## 0.1.2
<!-- summary: Review toolbar, PDF image drops and corner resizing -->

### Review

- Open **Review** at the top of the window. Click **Author** and save a name once for future tracked changes, comments and PDF annotations.
- In Writer, track edits, move between changes, accept or reject them with the inspector closed. Counting and finding changes takes less time in heavily revised documents.
- Start a discussion in Writer, Sheets or Slides. Annotate a selection in PDF. In Markdown, check edits since opening or browse version history.

### Images and interface

- Drop PNG or JPEG files into an open PDF without a UTF-8 error. Drag a corner handle to shrink or enlarge pictures proportionally in PDF, Writer, Sheets and Slides.
- The zoom slider stays in place as the percentage changes. Screen readers now receive both the value and the limits as percentages.
- The command palette switches to a keyboard icon to make room for more tabs. On Windows, the installer, app, CLI and MCP executables all have the Ink octopus icon.

[Installation and rollback](https://github.com/dubr1k/rustoffice/blob/v0.1.2/docs/install.md#updates-and-rollback)

## 0.1.1
<!-- summary: Animation and transition previews, menus and GitHub updates -->

### Presentations

- **Slide animations.** Instant entrance and exit effects stay visible long enough to preview. Click-triggered steps play without advancing the slide.
- **Transitions.** Previews start on the preceding slide. Quick effects and the animation pane are available on the ribbon.

### Across all editors

- Checkboxes and input borders are easier to see. Picking a color or a value from a nested list keeps its parent panel open.
- **RustOffice Updates** shows release notes, downloads releases from GitHub and can install them on exit. Checks are manual by default.

[Installation and rollback](https://github.com/dubr1k/rustoffice/blob/v0.1.1/docs/install.md#updates-and-rollback)

## 0.1.0
<!-- summary: First test release for macOS, Windows and Linux -->

First public test release for macOS, Windows and Linux. **Writer**, **Sheets**, **Slides**, **Markdown** and **PDF** share one window. Each package includes the `rustoffice` CLI and `rustoffice-mcp` server.
