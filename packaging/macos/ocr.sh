# Переносим словари установленной версии только при локальной сборке.
# Явно пустое значение отключает перенос. Суммы проверяет build.sh.
ocr_data() {
    if [ -n "${RUSTOFFICE_OCR_DATA+x}" ]; then
        printf '%s' "$RUSTOFFICE_OCR_DATA"
    elif [ -z "${CI:-}" ] && [ -d "$1" ]; then
        printf '%s' "$1"
    fi
}
