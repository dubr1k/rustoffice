#!/bin/sh
# Один перечень форматов для обоих архивов. Запускается до их публикации.
set -eu
base=$(CDPATH='' cd "$(dirname "$0")" && pwd)
formats="$base/document-icons.txt"
root=$2
license=SPACE-GROTESK-LICENSE.txt
case "$1" in
    windows)
        extensions=''
        while read -r ext mime; do
            install -m 644 "$base/windows/DocumentIcons/$ext.ico" "$root/rustoffice-$ext.ico"
            extensions="${extensions:+$extensions }$ext"
        done < "$formats"
        # Windows PowerShell 5.1 читает сценарий без BOM в кодировке ANSI.
        {
            printf '\357\273\277'
            sed -e "s/@VERSION@/$3/g" -e "s/@FORMATS@/$extensions/g" "$base/windows/install.ps1"
        } > "$root/install.ps1"
        ;;
    linux)
        hicolor="$root/share/icons/hicolor"
        packages="$root/share/mime/packages"
        mkdir -p "$packages" "$root/share/rustoffice"
        {
            echo '<?xml version="1.0" encoding="UTF-8"?>'
            echo '<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">'
            while read -r ext mime; do
                icon="rustoffice-$ext"
                for size in 16 24 32 48 64 96 128 256 512; do
                    dir="$hicolor/${size}x$size/mimetypes"
                    mkdir -p "$dir"
                    install -m 644 "$base/linux/DocumentIcons/$ext/$size.png" "$dir/$icon.png"
                done
                printf '  <mime-type type="%s"><icon name="%s"/></mime-type>\n' "$mime" "$icon"
                # Часть клиентов ищет значок по псевдониму без перехода к application/rtf.
                if [ "$ext" = rtf ]; then
                    echo '  <mime-type type="text/rtf"><icon name="rustoffice-rtf"/></mime-type>'
                fi
            done < "$formats"
            echo '</mime-info>'
        } > "$packages/rustoffice-icons.xml"
        root="$root/share/rustoffice"
        ;;
    *) exit 1 ;;
esac
install -m 644 "$base/macos/DocumentIcons/$license" "$root/$license"
install -m 644 "$base/../apps/desktop/assets/agents/AGENT-ICONS-NOTICES.txt" "$root/"
