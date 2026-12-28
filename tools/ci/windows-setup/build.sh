#!/usr/bin/env bash
# Упаковываем только проверенные программы из ZIP. Установщик и уведомления
# берём из текущей версии исходников, в том числе для первого выпуска 0.1.1.
set -euo pipefail
[[ $# == 2 ]] || { echo "Usage: bash $0 package.zip new-directory" >&2; exit 1; }
root=$(cd "$(dirname "$0")/../../.." && pwd)
version=$(sed -n 's/^version = "\([^"]*\)"[[:space:]]*$/\1/p' "$root/Cargo.toml" | head -n 1)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
name="RustOffice-$version-windows-x64"
out=$2
case "$(uname -s)" in
    MINGW*|MSYS*) python=python ;;
    *) python=python3 ;;
esac
mkdir -p "$(dirname "$out")"
work=$(mktemp -d "$(dirname "$out")/.ro-setup.XXXXXXXX")
trap 'rm -rf "${work:?}"' EXIT
mkdir "$work/files"
"$python" "$root/packaging/test-app-icons.py"
"$python" - "$1" "$work/files" "$name" "$root/packaging/windows/rustoffice.ico" <<'PY'
import pathlib, shutil, sys, zipfile

archive, dest, name, icon = sys.argv[1:]
with zipfile.ZipFile(archive) as z:
    path = f'{name}/rustoffice.ico'
    ink = pathlib.Path(icon).read_bytes()
    if z.namelist().count(path) != 1 or z.getinfo(path).file_size != len(ink) or z.read(path) != ink:
        sys.exit('Windows ZIP uses another application icon. Rebuild the desktop package.')
    for exe in ('rustoffice-desktop.exe', 'rustoffice.exe', 'rustoffice-mcp.exe'):
        path = f'{name}/{exe}'
        if z.namelist().count(path) != 1 or not 0 < z.getinfo(path).file_size <= 512 * 1024**2:
            sys.exit(f'Invalid or missing {path}')
        with z.open(path) as src, (pathlib.Path(dest) / exe).open('xb') as out:
            shutil.copyfileobj(src, out)
PY
cp "$root/packaging/windows/rustoffice.ico" "$work/files/"
sh "$root/packaging/document-icons.sh" windows "$work/files" "$version"
cp "$root/tools/ci/windows-setup/setup.nsi" "$work/"
(
    cd "$work"
    makensis -V3 -WX -INPUTCHARSET UTF8 "-DVERSION=$version" setup.nsi
)
exe="$name-Setup.exe"
test -s "$work/$exe"
mkdir "$out"
mv "$work/$exe" "$out/"
(
    cd "$out"
    if command -v sha256sum >/dev/null; then
        sha256sum "$exe"
    else
        shasum -a 256 "$exe"
    fi | tee "$exe.sha256"
)
