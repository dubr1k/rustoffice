#!/bin/sh
# При сборке значка возвращаем ошибку и проверяем очистку рабочего каталога.
set -eu

here=$(CDPATH='' cd "$(dirname "$0")" && pwd)
root=$(mktemp -d "${TMPDIR:-/tmp}/rustoffice-test.XXXXXXXX")
trap 'rm -rf "${root:?}"' EXIT
trap 'exit 1' HUP INT TERM

# Каждый значок принадлежит ровно одному типу. Шаблоны и макросы
# не должны получать метку другого расширения.
types="$here/Info.plist"
count=$(plutil -extract CFBundleDocumentTypes raw -o - "$types")
i=0
while [ "$i" -lt "$count" ]; do
    key="CFBundleDocumentTypes.$i"
    if icon=$(plutil -extract "$key.CFBundleTypeIconFile" raw -o - "$types" 2>/dev/null); then
        [ -s "$here/DocumentIcons/$icon" ]
        [ "$(plutil -extract "$key.LSItemContentTypes" raw -o - "$types")" = 1 ]
        uti=$(plutil -extract "$key.LSItemContentTypes.0" raw -o - "$types")
        printf '%s %s\n' "$icon" "$uti" >> "$root/icons"
    fi
    i=$((i + 1))
done
LC_ALL=C sort "$root/icons" > "$root/sorted"
diff -u - "$root/sorted" <<'ICONS'
csv.icns public.comma-separated-values-text
doc.icns com.microsoft.word.doc
docx.icns org.openxmlformats.wordprocessingml.document
odp.icns org.oasis-open.opendocument.presentation
ods.icns org.oasis-open.opendocument.spreadsheet
odt.icns org.oasis-open.opendocument.text
pdf.icns com.adobe.pdf
ppt.icns com.microsoft.powerpoint.ppt
pptx.icns org.openxmlformats.presentationml.presentation
rtf.icns public.rtf
txt.icns public.plain-text
xls.icns com.microsoft.excel.xls
xlsx.icns org.openxmlformats.spreadsheetml.sheet
ICONS

mkdir "$root/bin" "$root/Проверка пакета"
. "$here/ocr.sh"
(
    unset CI RUSTOFFICE_OCR_DATA
    installed="$root/Проверка пакета"
    [ "$(ocr_data "$root/нет")" = "" ]
    [ "$(ocr_data "$installed")" = "$installed" ]
    [ "$(RUSTOFFICE_OCR_DATA='' ocr_data "$installed")" = "" ]
    [ "$(CI=true ocr_data "$installed")" = "" ]
    [ "$(CI=true RUSTOFFICE_OCR_DATA="$root" ocr_data "$installed")" = "$root" ]
)
export RUSTOFFICE_OCR_DATA=''
cat > "$root/bin/iconutil" <<'STUB'
#!/bin/sh
exit 76
STUB
chmod +x "$root/bin/iconutil"
out="$root/Проверка пакета/сборка"
status=0
PATH="$root/bin:$PATH" sh "$here/build.sh" "$out" >"$root/log" 2>&1 || status=$?
if [ "$status" -ne 76 ]; then
    cat "$root/log" >&2
    printf 'Ожидали ошибку iconutil 76, получили %s\n' "$status" >&2
    exit 1
fi
if ! rmdir "$root/Проверка пакета"; then
    printf 'После сбоя упаковки остались файлы\n' >&2
    exit 1
fi
printf 'После сбоя пакет и временный каталог отсутствуют\n'
