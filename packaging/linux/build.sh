#!/bin/sh
# Сборка архива RustOffice by dubr1k для Linux на текущей машине. Без публикации.
set -eu

fail() { printf '%s\n' "$*" >&2; exit 1; }
[ "$(uname -s)" = Linux ] || fail 'Для сборки архива нужен Linux.'
[ "$#" -le 1 ] || fail 'Укажите один новый каталог для результата.'
here=$(CDPATH='' cd "$(dirname "$0")" && pwd)
cd "$here/../.."
out=${1:-artifacts/linux}
case "$out" in
    /*) ;;
    *) out="$PWD/$out" ;;
esac
[ ! -e "$out" ] && [ ! -L "$out" ] || fail "Каталог уже занят, выберите другой — $out"

cargo build --locked --release -p ro-desktop -p ro-cli -p ro-mcp
target=$(cargo metadata --locked --offline --format-version 1 --no-deps |
    sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
[ -d "$target/release" ] || fail "Не найден каталог сборки — $target"
id=$(cargo pkgid --locked --offline -p ro-desktop)
version=${id##*@}
name="rustoffice-$version-linux-$(uname -m)"
parent=$(dirname "$out")
mkdir -p "$parent"
stage=$(mktemp -d "$parent/.rustoffice-linux.XXXXXXXX")
# Убираем только каталог этого запуска. Каталог выдачи в очистку не входит.
trap 'rm -rf "${stage:?}"' EXIT
trap 'exit 1' HUP INT TERM
root="$stage/$name"
mkdir -p "$root/bin" "$root/share/applications"
for exe in rustoffice-desktop rustoffice rustoffice-mcp; do
    install -m 755 "$target/release/$exe" "$root/bin/$exe"
done
install -m 644 "$here/rustoffice.desktop" "$root/share/applications/rustoffice.desktop"
for icon in "$here"/icons/*.png; do
    size=$(basename "$icon" .png)
    dest="$root/share/icons/hicolor/${size}x$size/apps"
    mkdir -p "$dest"
    install -m 644 "$icon" "$dest/rustoffice.png"
done
sh "$here/../document-icons.sh" linux "$root"
install -m 755 "$here/install.sh" "$root/install.sh"
if command -v desktop-file-validate > /dev/null; then
    desktop-file-validate "$root/share/applications/rustoffice.desktop"
fi
"$root/bin/rustoffice" capabilities --json > /dev/null
(cd "$stage" && tar -czf "$name.tar.gz" --owner=0 --group=0 "$name")

# Только после проверки занимаем новое имя. Чужой каталог не заменяем.
mkdir "$out"
mv "$root" "$stage/$name.tar.gz" "$out/"
printf '%s\n' "$out/$name" "$out/$name.tar.gz"
