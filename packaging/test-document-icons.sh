#!/bin/sh
# Проверяет ресурсы обоих архивов без сборки и запуска редактора.
set -eu
base=$(CDPATH='' cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/rustoffice-icons.XXXXXXXX")
trap 'rm -rf "${tmp:?}"' EXIT
trap 'exit 1' HUP INT TERM
win="$tmp/windows"
linux="$tmp/linux"
prefix="$tmp/Тест установки"
export HOME="$tmp" XDG_DATA_HOME="$prefix/share" XDG_CONFIG_HOME="$tmp/config"
mkdir -p "$win" "$linux/bin" "$linux/share/applications" "$prefix/share/applications"
sh "$base/document-icons.sh" windows "$win" 1.2.3
sh "$base/document-icons.sh" linux "$linux"
cp "$base/linux/install.sh" "$linux/"
cp "$base/linux/rustoffice.desktop" "$linux/share/applications/"
touch "$linux/bin/rustoffice-desktop"
chmod +x "$linux/bin/rustoffice-desktop"

# Только временный префикс. Не посылаем уведомления рабочему столу.
mkdir "$tmp/bin"
printf '#!/bin/sh\nexit 0\n' > "$tmp/bin/kbuildsycoca6"
chmod +x "$tmp/bin/kbuildsycoca6"
export PATH="$tmp/bin:$PATH"
defaults="$prefix/share/applications/mimeapps.list"
printf '[Default Applications]\napplication/pdf=other.desktop;\n' > "$defaults"
cp "$defaults" "$tmp/before"
run_install() { sh "$linux/install.sh" --prefix "$prefix" "$@"; }
conflict="$prefix/share/mime/packages/rustoffice-icons.xml"
mkdir -p "$(dirname "$conflict")"
echo foreign > "$conflict"
if run_install 2>/dev/null; then exit 1; fi
grep -qx foreign "$conflict"
[ ! -e "$prefix/bin/rustoffice-desktop" ]
rm "$conflict"
run_install
cp "$prefix/share/rustoffice/installed.txt" "$tmp/first"
run_install
cmp "$tmp/first" "$prefix/share/rustoffice/installed.txt"
formats="$base/document-icons.txt"
[ "$(awk '{print $1}' "$formats" | sort -u | wc -l)" -eq 13 ]
grep -Fq "'$(awk '{print $1}' "$formats" | paste -sd ' ' -)'" "$win/install.ps1"
grep -Fq "version = '1.2.3'" "$win/install.ps1"
desktop="$prefix/share/applications/rustoffice.desktop"
sed -n 's/^MimeType=//p' "$desktop" | tr ';' '\n' | grep -v '^$' | sort > "$tmp/actual"
{ awk '{print $2}' "$formats"; echo text/markdown; } | sort > "$tmp/expected"
diff -u "$tmp/expected" "$tmp/actual"
while read -r ext mime; do
    test -s "$base/macos/DocumentIcons/$ext.icns"
    cmp "$base/windows/DocumentIcons/$ext.ico" "$win/rustoffice-$ext.ico"
    grep -Fq "<mime-type type=\"$mime\"><icon name=\"rustoffice-$ext\"/></mime-type>" "$conflict"
    if command -v update-mime-database >/dev/null; then
        grep -Fxq "$mime:rustoffice-$ext" "$prefix/share/mime/icons"
    fi
    for size in 16 24 32 48 64 96 128 256 512; do
        cmp "$base/linux/DocumentIcons/$ext/$size.png" \
            "$prefix/share/icons/hicolor/${size}x$size/mimetypes/rustoffice-$ext.png"
    done
done < "$formats"
grep -Fq '<mime-type type="text/rtf"><icon name="rustoffice-rtf"/></mime-type>' "$conflict"
cmp "$win/SPACE-GROTESK-LICENSE.txt" "$prefix/share/rustoffice/SPACE-GROTESK-LICENSE.txt"
for file in LICENSE NOTICE; do
    cmp "$base/../$file" "$win/$file"
    cmp "$base/../$file" "$prefix/share/rustoffice/$file"
    grep -Fq "\$files += '$file'" "$win/install.ps1"
done
notices=AGENT-ICONS-NOTICES.txt
cmp "$base/../apps/desktop/assets/agents/$notices" "$win/$notices"
cmp "$win/$notices" "$prefix/share/rustoffice/$notices"
grep -Fq "\$files += '$notices'" "$win/install.ps1"
for locale in ru_RU en_US; do
    file="SPELLING-LICENSE_$locale.txt"
    cmp "$base/../crates/spelling/dictionaries/LICENSE_$locale.txt" "$win/$file"
    cmp "$win/$file" "$prefix/share/rustoffice/$file"
    grep -Fq "\$files += '$file'" "$win/install.ps1"
done
run_install --uninstall
while IFS= read -r file; do [ ! -e "$file" ]; done < "$tmp/first"
if grep -Fq ':rustoffice-' "$prefix/share/mime/icons" 2>/dev/null; then exit 1; fi
cmp "$defaults" "$tmp/before"
echo 'Проверены 13 форматов, повторная установка и удаление.'
