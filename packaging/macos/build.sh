#!/bin/sh
# Сборка на Mac. Подпись ad hoc, без публикации.
set -eu

fail() { printf '%s\n' "$*" >&2; exit 1; }
[ "$(uname -s)" = Darwin ] || fail 'Для сборки пакета нужен Mac.'
[ "$#" -le 1 ] || fail 'Укажите один новый каталог для результата.'
here=$(CDPATH='' cd "$(dirname "$0")" && pwd)
cd "$here/../.."
out=${1:-artifacts/macos}
case "$out" in
    /*) ;;
    *) out="$PWD/$out" ;;
esac
[ ! -e "$out" ] && [ ! -L "$out" ] || fail "Каталог уже занят, выберите другой — $out"

. "$here/ocr.sh"
data=$(ocr_data /Applications/RustOffice.app/Contents/Resources/tessdata)
if [ -n "$data" ]; then
    (cd "$data" && shasum -a 256 -c "$here/tessdata.sha256") ||
        fail 'Нужны проверенные словари, лицензия и конфигурация TSV.'
fi

case "${CARGO_BUILD_TARGET:-}" in
    ''|aarch64-apple-darwin|x86_64-apple-darwin) ;;
    *) fail "Для пакета macOS не подходит цель $CARGO_BUILD_TARGET." ;;
esac
cargo build --locked --release -p ro-desktop -p ro-cli -p ro-mcp
target=$(cargo metadata --locked --offline --format-version 1 --no-deps |
    plutil -extract target_directory raw -o - -)
# При явном выборе архитектуры Cargo добавляет цель перед именем профиля.
if [ -n "${CARGO_BUILD_TARGET:-}" ]; then target="$target/$CARGO_BUILD_TARGET"; fi
id=$(cargo pkgid --locked --offline -p ro-desktop)
version=${id##*@}
name='RustOffice.app'
parent=$(dirname "$out")
mkdir -p "$parent"
stage=$(mktemp -d "$parent/.rustoffice-macos.XXXXXXXX")
# Убираем только созданный этим запуском каталог, включая незавершённый
# пакет при ошибке iconutil или подписи. Каталог выдачи в очистку не входит.
trap 'rm -rf "${stage:?}"' EXIT
trap 'exit 1' HUP INT TERM
app="$stage/$name"
bin="$app/Contents/MacOS"
assets="$app/Contents/Resources"
mkdir -p "$bin" "$assets" "$stage/bin"
for exe in rustoffice-desktop rustoffice rustoffice-mcp; do
    install -m 755 "$target/release/$exe" "$bin/$exe"
    if [ "$exe" != rustoffice-desktop ]; then
        codesign --force -s - -i "ru.dubr1k.rustoffice.$exe" "$bin/$exe"
        ln -s "../$name/Contents/MacOS/$exe" "$stage/bin/$exe"
    fi
done

info="$app/Contents/Info.plist"
cp "$here/Info.plist" "$info"
plutil -insert CFBundleVersion -string "$version" "$info"
plutil -insert CFBundleShortVersionString -string "$version" "$info"
plutil -lint "$info"

# Проверяем обычные и Retina-размеры. В пакет кладём исходный ICNS.
install_icon() {
    icons="$stage/$(basename "$1" .icns).iconset"
    iconutil -c iconset "$1" -o "$icons"
    for points in 16 32 128 256 512; do
        for suffix in '' '@2x'; do
            [ -s "$icons/icon_${points}x${points}$suffix.png" ] || fail "В $1 нет значка $points$suffix"
        done
    done
    cp "$1" "$assets/"
}
[ "$(plutil -extract CFBundleIconFile raw -o - "$info")" = RustOffice.icns ] ||
    fail 'Info.plist должен указывать на RustOffice.icns'
install_icon "$here/RustOffice.icns"
cmp "$stage/RustOffice.iconset/icon_256x256.png" "$here/Dock.png" || fail 'Значок Dock отличается от RustOffice.icns'
count=$(plutil -extract CFBundleDocumentTypes raw -o - "$info")
i=0
while [ "$i" -lt "$count" ]; do
    key="CFBundleDocumentTypes.$i.CFBundleTypeIconFile"
    if icon=$(plutil -extract "$key" raw -o - "$info" 2>/dev/null); then
        install_icon "$here/DocumentIcons/$icon"
    fi
    i=$((i + 1))
done
sh "$here/../notices.sh" "$assets"

if [ -n "$data" ]; then
    dest="$assets/tessdata"
    mkdir -p "$dest/configs"
    cp "$data/eng.traineddata" "$data/rus.traineddata" "$data/LICENSE" "$dest/"
    cp "$data/configs/tsv" "$dest/configs/"
    (cd "$dest" && shasum -a 256 -c "$here/tessdata.sha256")
fi
codesign --force -s - "$app"
codesign --verify --deep --strict --verbose=2 "$app"

# Только после проверки занимаем новое имя. Чужой каталог не заменяем.
mkdir "$out"
mv "$app" "$stage/bin" "$out/"
printf '%s\n' "$out/$name" "$out/bin/rustoffice" "$out/bin/rustoffice-mcp"
