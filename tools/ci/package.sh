#!/usr/bin/env bash
# Из корня проекта. Проверяем именно распакованный архив перед загрузкой.
set -euo pipefail

out=${1:-artifacts/package}
case "$(uname -s)" in
    Darwin) platform=macos ;;
    Linux) platform=linux ;;
    MINGW*|MSYS*) platform=windows ;;
    *) echo "Unsupported build host" >&2; exit 1 ;;
esac
# Архив для распространения не зависит от установки на машине сборки.
RUSTOFFICE_OCR_DATA=${RUSTOFFICE_OCR_DATA:-} sh "packaging/$platform/build.sh" "$out"
id=$(cargo pkgid --locked --offline -p ro-desktop)
version=${id##*@}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
scratch=$(mktemp -d "$out/check.XXXXXXXX")
trap 'rm -rf "${scratch:?}"' EXIT

exe=
python=python3
native=yes
case "$platform" in
    macos)
        case "${CARGO_BUILD_TARGET:-}" in
            aarch64-apple-darwin) arch=arm64 ;;
            x86_64-apple-darwin) arch=x86_64 ;;
            *) arch=$(uname -m) ;;
        esac
        archive="$out/RustOffice-$version-macos-$arch.zip"
        ditto -c -k --keepParent --norsrc "$out/RustOffice.app" "$archive"
        ditto -x -k "$archive" "$scratch"
        app="$scratch/RustOffice.app"
        codesign --verify --deep --strict "$app"
        [[ $(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist") == "$version" ]]
        bin="$app/Contents/MacOS"
        notices="$app/Contents/Resources"
        if [[ $arch != "$(uname -m)" ]]; then native=no; fi
        ;;
    linux)
        name="rustoffice-$version-linux-$(uname -m)"
        archive="$out/$name.tar.gz"
        tar -xzf "$archive" -C "$scratch"
        # Отдельный профиль и префикс, даже при локальном запуске.
        HOME="$(cd "$scratch" && pwd)/home"
        export HOME
        prefix="$HOME/.local"
        export XDG_DATA_HOME="$prefix/share" XDG_CONFIG_HOME="$HOME/.config"
        installer="$scratch/$name/install.sh"
        sh "$installer"
        sh "$installer"
        bin="$prefix/bin"
        notices="$prefix/share/rustoffice"
        desktop-file-validate "$prefix/share/applications/rustoffice.desktop"
        for icon in packaging/linux/icons/*.png; do
            size=$(basename "$icon" .png)
            cmp "$icon" "$prefix/share/icons/hicolor/${size}x$size/apps/rustoffice.png"
        done
        if [[ ${GITHUB_ACTIONS:-} == true ]]; then
            export XDG_RUNTIME_DIR="$HOME/runtime" XDG_STATE_HOME="$HOME/state" XDG_CACHE_HOME="$HOME/cache"
            mkdir -m 700 "$XDG_RUNTIME_DIR"
            env -u WAYLAND_DISPLAY GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 RUSTOFFICE_NEW_WINDOW=1 \
                xvfb-run -a -s '-screen 0 1600x1000x24' /usr/bin/python3 tools/ci/linux-icon.py
        fi
        ldd "$bin/rustoffice-desktop" | tee "$scratch/libraries"
        if grep -F 'not found' "$scratch/libraries"; then exit 1; fi
        ;;
    windows)
        name="RustOffice-$version-windows-x64"
        archive="$out/$name.zip"
        python=python
        python -m zipfile -e "$archive" "$scratch"
        bin="$scratch/$name"
        notices="$bin"
        exe=.exe
        ;;
esac

for file in LICENSE NOTICE; do
    test -s "$file"
    cmp "$file" "$notices/$file"
done
for program in rustoffice-desktop rustoffice rustoffice-mcp; do
    test -s "$bin/$program$exe"
    if [[ $platform == macos ]]; then
        lipo "$bin/$program" -verify_arch "$arch"
    fi
done
if [[ $native == yes ]]; then
    "$bin/rustoffice$exe" --version | tr -d '\r' | grep -Fx "rustoffice $version (RustOffice by dubr1k)"
    "$bin/rustoffice-mcp$exe" --version | tr -d '\r' | grep -Fx "rustoffice-mcp $version"
    "$bin/rustoffice$exe" capabilities --json | "$python" -c '
import json, sys
info = json.load(sys.stdin.buffer)
if (info["product"], info["version"]) != ("RustOffice by dubr1k", sys.argv[1]):
    sys.exit("Unexpected CLI capabilities")
' "$version"
else
    # Intel не исполняет arm64. Проверяем версии сборки без запуска программ.
    for package in ro-cli ro-mcp; do
        pkg=$(cargo pkgid --locked --offline -p "$package")
        [[ ${pkg##*@} == "$version" ]]
    done
    echo "Cross-build for $arch. CLI and MCP execution requires a native Mac."
fi

if [[ $platform == linux || $platform == windows ]]; then
    "$python" packaging/test-app-icons.py
fi
if [[ $platform == linux ]]; then
    sh "$installer" --uninstall
    test ! -e "$bin/rustoffice-desktop"
    test ! -e "$prefix/share/icons/hicolor/256x256/apps/rustoffice.png"
elif [[ $platform == windows && ${GITHUB_ACTIONS:-} == true ]]; then
    # Меняет регистрацию в HKCU только в одноразовом профиле раннера.
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File packaging/windows/test-install-zone.ps1 -Package "$bin"
fi

if [[ $platform == macos ]]; then
    checksum=$(shasum -a 256 "$archive")
else
    checksum=$(sha256sum "$archive")
fi
echo "$checksum"
if [[ -n ${GITHUB_OUTPUT:-} ]]; then
    printf 'path=%s\nsha256=%s\n' "$archive" "${checksum%% *}" >> "$GITHUB_OUTPUT"
fi
