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

## Bookmarks and links

- `inspect` lists bookmarks as `b1` with `level` and `to_page`. `read` also lists the links of a page as `2/l1` with `to_page` or `url`. `is_blocked` marks an action that is never run.
- `{"op":"add_pdf_link","page":1,"rect":[62,70,192,46],"to_page":3}` creates an internal link. `{"op":"set_pdf_link","at":"1/l1","url":"https://example.org/report"}` changes the destination. Use either `to_page` or an HTTP(S) `url`. You may change just the `rect`. Use `delete` with `at: "1/l1"` to remove it. Verify the destination by reading the copy without following any URL.
- `add_bookmark` needs `text` and `page`. `y` is the distance from the top of the page in points: take it from the `rect` of a heading. `parent` puts it inside another bookmark, `after` right after one, without both it goes to the end.
- A new bookmark gets the next free number, `changes` returns its address. To build a nested outline, add a parent first and use its address as `parent` in the same request.
- `set_bookmark` changes the place, `set_text` the title, `move_bookmark` moves it `up`, `down`, `inside` the previous one or one level `outside`.
- `delete` with a bookmark address also removes everything inside it. `changes` lists every removed title.

## Annotations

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

## Look, folders

- `snapshot` with `path` and `page` shows a page as an image and writes nothing. Look at the finished copy before you report.
- `folder` does one job for every document of a folder: `match` picks names such as `*.docx`, `edits` or an export format say what to do, `output` is the folder for the new files. Without them it only lists the files.
- `tabs` lists documents the user has opened to you in the RustOffice window, unsaved changes included. Use their `path`, such as `tab:7`, in `inspect`, `read`, `search`, `snapshot` and `preview`. Edit them with `propose`: `path`, `revision`, `edits`, `key` and a short `note` for the user, who decides. On `waiting` repeat the same request, on `outdated` start from `inspect`, on `rejected` ask the user what to change.
