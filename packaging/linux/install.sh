#!/bin/sh
# Устанавливает RustOffice by dubr1k из распакованного архива.
#   sh install.sh                    — для текущего пользователя в ~/.local
#   sh install.sh --prefix /opt/ro   — в другой каталог
#   sh install.sh --uninstall        — удаляет установленные этим скриптом файлы
# Выбранные программы по умолчанию в mimeapps.list не меняются. Если для
# типа файла выбор не сделан, окружение может предложить RustOffice первым.
set -eu

fail() { printf '%s\n' "$*" >&2; exit 1; }
here=$(CDPATH='' cd "$(dirname "$0")" && pwd)
prefix="$HOME/.local"
action=install
while [ "$#" -gt 0 ]; do
    case "$1" in
        --prefix) [ "$#" -ge 2 ] || fail 'После --prefix нужен каталог.'; prefix=$2; shift 2 ;;
        --uninstall) action=uninstall; shift ;;
        *) fail "Неизвестный параметр — $1" ;;
    esac
done
# Знак % в Exec записывается как %%, но GLib ищет программу по пути из Exec до
# разбора кодов полей и не находит её. Такой пункт меню в GNOME не запустится.
case "$prefix" in
    *'
'*) fail 'Путь не должен содержать перевод строки.' ;;
    *%*) fail "Путь со знаком % не поддерживается файлами меню GNOME — $prefix" ;;
    /*) ;;
    *) fail "Нужен абсолютный путь — $prefix" ;;
esac
share="$prefix/share"
manifest="$share/rustoffice/installed.txt"

refresh() {
    if [ -d "$share/mime/packages" ]; then
        if command -v update-mime-database > /dev/null; then
            update-mime-database "$share/mime" ||
                printf 'Не удалось обновить кэш MIME — %s\n' "$share/mime" >&2
        else
            printf 'Для обновления значков документов нужна update-mime-database (shared-mime-info).\n' >&2
        fi
    fi
    command -v update-desktop-database > /dev/null &&
        update-desktop-database -q "$share/applications" 2> /dev/null || true
    command -v gtk-update-icon-cache > /dev/null &&
        gtk-update-icon-cache -q -t "$share/icons/hicolor" 2> /dev/null || true
    command -v kbuildsycoca6 > /dev/null && kbuildsycoca6 > /dev/null 2>&1 || true
}

# Строки Exec и TryExec получают полный путь: ~/.local/bin есть не в каждом PATH
# графического сеанса. По спецификации внутри кавычек Exec экранируются " ` $ \,
# затем вся строка как строковое значение удваивает каждую обратную косую черту.
write_desktop() {
    program="$prefix/bin/rustoffice-desktop"
    run=$(printf '%s' "$program" | sed 's/[\\"`$]/\\&/g; s/\\/\\\\/g')
    try=$(printf '%s' "$program" | sed 's/\\/\\\\/g')
    while IFS= read -r line; do
        case "$line" in
            'Exec=rustoffice-desktop '*) printf 'Exec="%s" %s\n' "$run" "${line#Exec=rustoffice-desktop }" ;;
            'TryExec=rustoffice-desktop') printf 'TryExec=%s\n' "$try" ;;
            *) printf '%s\n' "$line" ;;
        esac
    done < "$1"
}

if [ "$action" = uninstall ]; then
    [ -f "$manifest" ] || fail "Нет списка установленных файлов — $manifest"
    while IFS= read -r file; do
        rm -f "$file"
    done < "$manifest"
    rm -f "$manifest"
    rmdir "$share/rustoffice" 2> /dev/null || true
    refresh
    printf 'Удалено из %s\n' "$prefix"
    exit 0
fi

[ -x "$here/bin/rustoffice-desktop" ] || fail "Запустите скрипт из распакованного архива — $here"
# Файлы, которые этот скрипт не ставил, не перезаписываем.
known=''
[ -f "$manifest" ] && known=$(cat "$manifest")
files=$(cd "$here" && find bin share -type f | sort)
for file in $files; do
    dest="$prefix/$file"
    if [ -L "$dest" ] || { [ -e "$dest" ] && ! printf '%s\n' "$known" | grep -Fqx "$dest"; }; then
        fail "Файл уже есть и установлен не этим скриптом — $dest"
    fi
done

# Записывает список установленных файлов одним переименованием.
save_manifest() {
    list=$(mktemp "$share/rustoffice/.installed.XXXXXXXX")
    printf '%s\n' "$1" | grep -v '^$' | sort -u > "$list"
    mv "$list" "$manifest"
}

mkdir -p "$share/rustoffice"
wanted=$(for file in $files; do printf '%s\n' "$prefix/$file"; done)
# Список дополняется до копирования: прерванная установка не оставит файлов,
# о которых не знают повторная установка и удаление.
save_manifest "$(printf '%s\n%s\n' "$known" "$wanted")"
desktop=share/applications/rustoffice.desktop
for file in $files; do
    dest="$prefix/$file"
    mkdir -p "$(dirname "$dest")"
    case "$file" in
        bin/*) install -m 755 "$here/$file" "$dest" ;;
        "$desktop") write_desktop "$here/$file" > "$dest" && chmod 644 "$dest" ;;
        *) install -m 644 "$here/$file" "$dest" ;;
    esac
done
# Файлы прежней версии, которых нет в новой, удаляются.
printf '%s\n' "$known" | while IFS= read -r old; do
    [ -n "$old" ] || continue
    printf '%s\n' "$wanted" | grep -Fqx -- "$old" || rm -f "$old"
done
save_manifest "$wanted"
refresh
printf 'Установлено в %s\n' "$prefix"
case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *) printf 'Чтобы запускать rustoffice из терминала, добавьте %s в PATH.\n' "$prefix/bin" ;;
esac
