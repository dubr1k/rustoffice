#!/bin/sh
# ZIP RustOffice by dubr1k для Windows x64. Git Bash на Windows или кросс-сборка.
# Без подписи и публикации.
set -eu

fail() { printf '%s\n' "$*" >&2; exit 1; }
[ "$#" -le 1 ] || fail 'Укажите один новый каталог для результата.'
case "$(uname -s)" in
    MINGW*|MSYS*) native=yes; python=python ;;
    *) native=no; python=python3 ;;
esac
command -v "$python" > /dev/null || fail 'Для упаковки ZIP нужен Python 3.'
here=$(CDPATH='' cd "$(dirname "$0")" && pwd)
cd "$here/../.."
root=$PWD
out=${1:-artifacts/windows}
case "$out" in
    /*) ;;
    *) out="$root/$out" ;;
esac
[ ! -e "$out" ] && [ ! -L "$out" ] || fail "Каталог уже занят, выберите другой — $out"

image=rustoffice-windows-build:1.100.1-xwin0.25.0
build='cargo xwin build --locked --release --target x86_64-pc-windows-msvc -p ro-desktop -p ro-cli -p ro-mcp'
if [ "$native" = yes ]; then
    # На штатном раннере Windows уже есть MSVC, SDK и LLVM.
    PATH="$PATH:/c/Program Files/LLVM/bin"
    command -v llvm-objdump > /dev/null || fail 'Для проверки библиотек нужен llvm-objdump.'
    target=${CARGO_TARGET_DIR:-$root/target}
    cargo build --locked --release --target x86_64-pc-windows-msvc -p ro-desktop -p ro-cli -p ro-mcp
elif cargo xwin --version > /dev/null 2>&1; then
    # Внутри образа сборки, например в CI, или при установленном cargo-xwin.
    target=${CARGO_TARGET_DIR:-$root/target}
    $build
else
    command -v docker > /dev/null || fail 'Для кросс-сборки нужен Docker или cargo-xwin.'
    docker image inspect "$image" > /dev/null 2>&1 || docker build -t "$image" "$here"
    # Кэш зависимостей и SDK живёт между запусками, результаты — в своём каталоге.
    cache=${RUSTOFFICE_WINDOWS_CACHE:-$root/target/windows-cache}
    target=${RUSTOFFICE_WINDOWS_TARGET:-$root/target/windows}
    mkdir -p "$cache" "$target"
    docker run --rm --user "$(id -u):$(id -g)" \
        -v "$root:/src:ro" -v "$target:/target" -v "$cache:/cargo-home" \
        -e CARGO_HOME=/cargo-home -e CARGO_TARGET_DIR=/target -e HOME=/cargo-home \
        "$image" $build
fi

# Чистая Windows не содержит VCRUNTIME140.dll. Среда C должна войти в
# программы, см. .cargo/config.toml. Проверяем таблицу импорта каждой.
release="$target/x86_64-pc-windows-msvc/release"
imports() {
    if command -v llvm-objdump > /dev/null; then
        llvm-objdump -p "$1"
    else
        docker run --rm -v "$release:/release:ro" "$image" llvm-objdump -p "/release/$(basename "$1")"
    fi
}
for exe in rustoffice-desktop rustoffice rustoffice-mcp; do
    table=$(imports "$release/$exe.exe") || fail "Не удалось проверить импорт $exe.exe."
    printf '%s\n' "$table" | grep -qi 'DLL Name:' || fail "Пустая таблица импорта $exe.exe."
    if printf '%s\n' "$table" | grep -i -E 'DLL Name: (vcruntime|msvcp|api-ms-win-crt)'; then
        fail "$exe.exe зависит от библиотек Visual C++, которых нет в чистой Windows."
    fi
done

version=$(sed -n 's/^version = "\([^"]*\)"[[:space:]]*$/\1/p' Cargo.toml | head -n 1)
[ -n "$version" ] || fail 'Не найдена версия в Cargo.toml.'
name="RustOffice-$version-windows-x64"
parent=$(dirname "$out")
mkdir -p "$parent"
stage=$(mktemp -d "$parent/.rustoffice-windows.XXXXXXXX")
# Убираем только каталог этого запуска. Каталог выдачи в очистку не входит.
trap 'rm -rf "${stage:?}"' EXIT
trap 'exit 1' HUP INT TERM
dest="$stage/$name"
mkdir -p "$dest"
for exe in rustoffice-desktop rustoffice rustoffice-mcp; do
    install -m 644 "$release/$exe.exe" "$dest/$exe.exe"
done
install -m 644 "$here/rustoffice.ico" "$dest/rustoffice.ico"
sh "$here/../document-icons.sh" windows "$dest" "$version"
grep -Eq '@(VERSION|FORMATS)@' "$dest/install.ps1" && fail 'Не заполнен шаблон install.ps1.'
(cd "$stage" && "$python" -m zipfile -c "$name.zip" "$name")

# Только после проверки занимаем новое имя. Чужой каталог не заменяем.
mkdir "$out"
mv "$dest" "$stage/$name.zip" "$out/"
printf '%s\n' "$out/$name" "$out/$name.zip"
