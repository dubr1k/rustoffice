# Pages: order, rotation, merge and split

Field lists come from `capabilities` with `kind` set to `pdf`. Pages are numbered from 1, `at` is `2` or `2:4`.

- `{"op":"recognize","page":2,"languages":"auto"}` may run Tesseract twice per scan. Requires rus and eng. Check numbers and names in the preview.
- When `set_text` corrects a recognized word, `changes` may carry `doubts`: changed digits, a word that was read with confidence or an unlike word. Compare it with the scan.
- `rotate_page` turns pages clockwise by `degrees`: 90, 180 or 270. Annotations and recognized text turn with the page.
- `move_page` moves pages, `to` is the number the first of them gets.
- `{"op":"duplicate_pages","pages":[1,3]}` inserts copies of pages 1 and 3 of the current file at positions 4 and 5. Supply one or more distinct page numbers in increasing order. Selecting any page with form fields rejects the whole operation.
- `delete` with a page address removes pages. At least one page must stay.
- `add_page` inserts a blank page. `size` is `[width, height]` in points, without it the page next to it is copied in size.
- `import_pages` inserts pages of another PDF. `document` must be readable, `source_revision` is its `inspect` revision. `pages` lists source pages in the order of insertion, without it all pages are taken. Password-protected files are refused.
- `to` in `add_page` and `import_pages` is the number the first new page gets. Without it pages are appended.
- After reordering a complete set of numbered pages, use `{"op":"add_page_labels","at":"1:3","prefix":"R-","renumber":true}` with the same range, format and position as the original labels. Missing or edited labels block the whole change.

Edits run one after another, and every edit sees the page numbers left by the previous ones. To avoid mistakes, delete from the end of the file to the beginning. `changes` lists the new numbers.

## Merge

Take the first file as `path` and add one `import_pages` per remaining file, all in one request.

## Split

`keep_pages` leaves only the listed `pages` in the listed order. Send one `apply` per part with its own `output` and `key`. The source stays as it was.

## Page numbers and headers

Use `{"op":"add_page_labels","at":"1:3","prefix":"R-","start":17,"digits":5}` for visible, fixed page numbers R-00017 through R-00019. Check the range and preview first. Numbers remain on their pages if you reorder them. Use `top` for headers and `numbering:"none"` for text alone. Use `align` (`left`, `center`, `right`), `edge_margin` and, for side alignment, `side_margin` in points. After a reorder, repeat the same settings with `"renumber":true` to update a complete set of unmodified RustOffice numbers. If it fails, do not add overlapping numbers.

## Bookmarks and links

- `inspect` lists bookmarks as `b1` with `level` and `to_page`. `read` also lists the links of a page as `2/l1` with `to_page` or `url`. `is_blocked` marks an action that is never run.
- `{"op":"add_pdf_link","page":1,"rect":[62,70,192,46],"to_page":3}` creates an internal link. `{"op":"set_pdf_link","at":"1/l1","url":"https://example.org/report"}` changes the destination. Use either `to_page` or an HTTP(S) `url`. You may change just the `rect`. Use `delete` with `at: "1/l1"` to remove it. Verify the destination by reading the copy without following any URL.
- `add_bookmark` needs `text` and `page`. `y` is the distance from the top of the page in points: take it from the `rect` of a heading. `parent` puts it inside another bookmark, `after` right after one, without both it goes to the end.
- A new bookmark gets the next free number, `changes` returns its address. To build a nested outline, add a parent first and use its address as `parent` in the same request.
- `set_bookmark` changes the place, `set_text` the title, `move_bookmark` moves it `up`, `down`, `inside` the previous one or one level `outside`.
- `delete` with a bookmark address also removes everything inside it. `changes` lists every removed title.

## Annotations

- `add_image` places a PNG or JPEG file from an allowed folder as an annotation with `shape: "stamp"`. It fits within `rect` while keeping its proportions. Without `rect` it appears at the center of the page. Put a description for screen readers in `text`.
- `underline` and `strikeout` follow the text lines inside `rect`: take `rect` from `read`. On a scan without text the whole `rect` gets one line.
- `text` prints `text` over the page in `size` points, 12 by default. The box grows down to fit. Latin, Cyrillic and Greek letters are available, other characters are refused.
- `draw` takes `strokes`: lines of `[x, y]` points in the same units as `rect`. `width` is 1.5 by default. Use `opacity` for an integer percentage from 1 to 100 (default 100).
- `color` is `#RRGGBB`. `set_annotation` changes `color` and `size` of an annotation added in the same request, or of text that RustOffice wrote earlier.
- `set_annotation` with `rect` moves an annotation. Images, text written by RustOffice and annotations added in the same request also change size; an image is fitted into `rect` with its proportions kept. Saved frames and notes only move, saved highlights, lines and drawings stay where they are.
- `set_annotation` with `image` replaces a placed picture with a PNG or JPEG file and keeps its place and description. The old picture is no longer shown but stays inside the file: tell the user if it was confidential.
- `set_text` and `delete` work on `a1`. Text made by another program can be deleted but not changed.

## Page content

- `{"op":"set_paragraph","at":"1/2","lines":3,"width":120,"font":"original","text":"Three short lines of text"}` wraps words within the available line positions. Use 2–100 adjacent horizontal lines of one column. Width in points is optional. Choose `ubuntu_light` to replace the font. Preview every line and allow page scope for a proposal.
- `{"op":"set_paragraph","at":"1/2","column":true,"lines":4,"text":"New paragraph"}` counts four lines down from the anchor by position in one column, e.g. 1/2, 1/4, 1/6 and 1/8. Omitting `column` keeps consecutive numbering. Verify the list of changed and cleared addresses.
- `{"op":"set_paragraph","at":"1/2","column":true,"next_column":"1/3","lines":4,"text":"One\nTwo\nThree\nFour\nFive"}` flows from four lines on the left into four on the right. Choose 2–50 aligned rows per column on one page. Omit `width` to keep each original width. Ambiguous layouts and overflow are rejected. Preview the page first because unused lines in both columns are cleared.

- `read` returns lines `2/5` with `rect` and page images `2/i1` as `image`. `{"op":"set_text","at":"2/5","text":"Total: 75"}` rewrites one line. A line does not wrap: keep the new text about as long as the old one, or split it between existing lines.
- `set_content` changes `rect`, `size` and `color` of a line. Only the top left corner of `rect` matters. For an image it takes `rect` (proportions are kept) and `image`, a path to a PNG or JPEG that replaces it.
- `delete` with `2/5` or `2/i1` removes the line or the image. Other addresses stay the same until the file is saved. In the copy use `copy_at` from `changes`.
- Letters missing from the page font are written in Ubuntu Light, a refusal names the letter or the reason. Lines of a scan cannot be changed: the page shows a picture.
- This is not redaction. The old text can remain in bookmarks, properties, hidden structure or on other pages. Use `redact` for confidential data.

## Redaction

- Only on explicit request, `{"op":"redact","matching_lines":"Account ID","white_fill":true}` deletes **whole lines** or single OCR words containing a case-sensitive match across the PDF and applies all existing marks. Never combine this query with `page` or `rect`. Review the affected regions in the preview with the user before writing a separate copy. White fill changes the final colour for the whole copy. Check scans and text split across lines separately.

- `redact` with `page` and `rect` removes text, pictures, annotations and links inside the area from the copy and paints it black. Take `rect` from `read` and make it cover whole lines. Use it only when the user asks to remove the data for good.
- `annotate` with `shape: "redaction"` only marks a place, the content stays. `redact` without `page` and `rect` applies every mark, including marks from other programs.
- `changes` in `preview` shows the text that will be removed. Show it to the user before `apply`.
- `warnings` lists other places with the same text: pages, bookmarks, properties, fields. Redact or edit them too, or tell the user. Then `search` the copy for the removed words.
- A refusal means that removal cannot be guaranteed. Do not cover the place with a frame or an image instead: tell the user the reason.
- The markup for screen readers is removed from the whole copy. The source file still has the data.

## Forms

- `inspect` lists form fields as `f1` with `name`, `field` (`text`, `checkbox`, `radio`, `choice`, `button`, `signature`), the current value in `text`, `options`, `limit` and `required`. `locked` says why a field cannot be filled in.
- `fill_field` takes the address or the full name in `at` and a `value`: text, one of `options`, `true` or `false` for a checkbox, a list when `multiple` is true. An empty string clears the field. `{"op":"fill_field","at":"f1","value":"Anna Orlova"}`
- Never invent values for required fields: ask the user. Do not tick consents and declarations without a clear request.
- Scripts are not run, so totals and dependent fields stay as they were. Fill them in yourself only when the rule is known, and tell the user.

## What to tell the user

- After `delete` or `keep_pages` the file is rebuilt, so the removed pages cannot be recovered from the copy.
- Any page change breaks a digital signature, `warnings` says so.
- `inspect` lists `signatures` with `state`: `intact` (unchanged since signing), `extended` (something was added later), `partial` (not the whole file is covered), `altered` (signed data changed), `forged` (does not match the certificate), `unknown`. Quote `verdict` and say that trust in the certificate is not checked.
- Bookmarks that led to a removed page stay but lead nowhere.
- Form fields on inserted pages are shown but cannot be filled in. Bookmarks, named destinations and optional layers of an inserted file are not carried over.

## File details and hidden data

- `inspect` returns `properties` (title, author, dates, application) and `hidden` (kinds of hidden data with counts).
- `set_properties` changes `title`, `subject`, `author`, `keywords`. Fields left out stay, an empty string clears one.
- `remove_hidden` takes `what`, a list of kinds: `annotations`, `properties`. It deletes data, so use it only when the user asked and name what was removed.
- `hidden.other` lists what RustOffice cannot remove, such as macros or embedded files. Tell the user about it before they send the file.

## Export

For a local conversion use a new `.docx`, `.xlsx` or `.pptx` output. Explain that Word receives text and illustrations, spreadsheet columns are inferred from coordinates, and each slide is a rendered page by default. Choose `format: "pptx_text"` to put simple lines on white backgrounds into editable text boxes. Check fonts, position and any warnings about slides exported as images. For a report on visible annotations choose `format: "annotations"` and a fresh TXT path. Pass on the warnings.

For one simple table per page, use `format: "xlsx_table"` with an `.xlsx` destination. Check numeric cells, totals, leading zeroes, missing cells and the header filters. Default `xlsx` keeps cells as text. For TXT and Word verify reading order across columns.

For a print copy, set `format` to `flat_pdf` with a fresh `.pdf` output only when the user requests merging annotations into the page. Links and form widgets stay interactive. Ordinary PDF export keeps editable annotations. Run `rustoffice export /input/report.pdf /output/print.pdf --format flat_pdf` to create a print copy.

For JPEG, choose `.jpg` or `.jpeg`, select `pages` and optionally specify `dpi`.

For TXT, select pages with `pages` (e.g. `"1,4"`). Only the page text and confirmed OCR are included. Apply pending redactions to a separate copy before exporting its text. To get UTF-8 text from pages 1 and 4, run `rustoffice export /input/report.pdf /output/report.txt --pages 1,4` or call `office_export` with `{"path":"/input/report.pdf","output":"/output/report.txt","pages":"1,4"}`. Images, annotations and form fields are omitted. Export does not run OCR.

## Scan processing

To process selected pages in a complete PDF copy, use `process` with `pages`. Examples are `crop:5,12,5,8` or `clean:5,12,5,8` (left, top, right, bottom in mm), `size:148,210`, `split:50` (percent from the left), `mono`, `color`, `deskew`, `compress:75`. Split creates two separate rasters. Process full-page scans before cropping and OCR. Crop hides recoverable content. Use `redact` to remove confidential data only on explicit request.

For a flat page photographed at an angle, use `perspective:8,5,96,2,98,97,5,99` with the actual corners in clockwise order from top left. Each x,y pair is a percentage of width and height from 0 to 100. The enclosed area fills the output page. Anything outside the frame is cut off. Verify the edges before using the same frame on multiple scans.

For curved text near a spine, use `book:left,8` or `book:right,-4.5` on a full-page scan before OCR. Set the direction and actual bend in percent of page height (0.1–15 in magnitude, positive for downward curves). Group pages by side and bend. Check the corrected page and opposite edge.

## OCR and word corrections

A scan has `has_text: false` and a rectangle in `images`. `recognize` adds an invisible text layer to `rect`. Omit `rect` to process every scan on `page`. Omit `page` as well to process the whole document. Areas with text are refused. Use `languages: "auto"` to try Russian or English for each region. Both dictionaries are required. For mixed or ambiguous text the engine uses both. The default is `rus+eng`.

1. `capabilities` shows whether OCR is available and its languages. Without Tesseract read existing text only and never guess missing words.
2. `preview` with `recognize` writes nothing and returns the text line by line. Each line carries its `rect` and the address of its first word. For example, if `1/w10` is `Quantity: 4`, the number is `1/w11`. `warnings` lists the words Tesseract is unsure about. Compare them and every number with the user's data.
3. Correct a wrong word in the same request. Add `set_text` with the word address after `recognize`. To highlight a recognized line, add `annotate` with its `rect` to that request too. One `apply` writes everything.
4. To correct a saved scan, use `read` on the current page. For an item of kind `recognized`, preview a change such as `{"op":"set_text","at":"1/w2","text":"106"}` with the current revision. Check the image, the original digits and `changes[].doubts`. Apply to a new copy and read that word again. This works without Tesseract. Get the new address after a page move.
5. If only ordinary lines are available, report the warning. Older, foreign or ambiguous layers are read-only. Never overlay a second layer. Corrections leave the image visible and invalidate the signature on a rebuilt copy. Use `redact` for permanent removal only when requested.

## Image snapshots

Use `snapshot` with `image` from `read` for a single bitmap. Angled page images return visible pixels with transparent corners. Other objects may include cropped edges. For example, `rustoffice snapshot /input/report.pdf --image 3/i1 --json` returns the page image and `office_snapshot` with `{"path":"/input/report.pdf","image":"a1"}` reads a stamp. Omit `page`, `dpi` and `changes`. The PNG limit is 4 MiB. CLI returns Base64 in `data`, MCP returns an image block. Only request the full object when the user has authorized it.

## Pages, folders and open tabs

- `snapshot` with `path` and `page` shows a page as an image and writes nothing. Look at the finished copy before you report.
- `folder` does one job for every document of a folder: `match` picks names such as `*.docx`, `edits` or an export format say what to do, `output` is the folder for the new files. Without them it only lists the files.
- `tabs` lists documents the user has opened to you in the RustOffice window, unsaved changes included. Use their `path`, such as `tab:7`, in `inspect`, `read`, `search`, `snapshot` and `preview`. Edit them with `propose`: `path`, `revision`, `edits`, `key` and a short `note` for the user, who decides. On `waiting` repeat the same request, on `outdated` start from `inspect`, on `rejected` ask the user what to change.
