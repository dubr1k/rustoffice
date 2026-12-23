#!/bin/bash
# Запускает тестовые программы для Windows под Wine. Аргумент — папка, которую
# подготовил tools/ci/windows-tests.py. Итог — summary.tsv и журналы там же.
set -u
folder=${1:?папка с tests.tsv}
results=$folder/results
if [ ! -s "$folder/tests.tsv" ]; then
  echo "Нет списка тестов $folder/tests.tsv: задание windows-build этого конвейера не выполнено или его папку удалили"
  exit 1
fi
mkdir -p "$results"
Xvfb :9 -screen 0 1600x1000x24 > /dev/null 2>&1 &
export DISPLAY=:9
# Падение завершает процесс, а не ждёт окна отладчика.
wine reg add 'HKLM\Software\Microsoft\Windows NT\CurrentVersion\AeDebug' /v Auto /t REG_SZ /d 1 /f > /dev/null 2>&1
wine reg add 'HKLM\Software\Microsoft\Windows NT\CurrentVersion\AeDebug' /v Debugger /t REG_SZ /d 'cmd /c exit 1' /f > /dev/null 2>&1
: > "$results/summary.tsv"
while IFS=$'\t' read -r package name kind exe manifest; do
  log="$results/$package-$name-$kind.txt"
  # В dwrite из Wine гонка при параллельном освобождении системной коллекции
  # шрифтов, поэтому тесты окна идут по одному. В Windows их гоняют параллельно.
  threads=4
  [ "$package/$name" = ro-desktop/window ] && threads=1
  start=$(date +%s)
  (cd "$manifest" && CARGO_MANIFEST_DIR="$manifest" CARGO_PKG_NAME="$package" \
     timeout 900 wine "$exe" --test-threads=$threads > "$log" 2>&1)
  code=$?
  read -r passed failed ignored < <(awk '/^test result/ {p+=$4; f+=$6; i+=$8} END {print p+0, f+0, i+0}' "$log")
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$package" "$name" "$kind" "$code" "$passed" "$failed" "$ignored" \
    "$(( $(date +%s) - start ))" >> "$results/summary.tsv"
  if [ "$code" != 0 ]; then
    echo "== $package/$name ($kind): код $code"
    grep -E 'panicked|page fault|left:|right:' "$log" | head -6
  fi
done < "$folder/tests.tsv"
wineserver -k 2> /dev/null
awk -F'\t' '{p+=$5; f+=$6; i+=$7; if ($4 != 0) bad++}
  END {printf "программ %d, с ошибкой %d, тестов прошло %d, упало %d, пропущено %d\n", NR, bad, p, f, i; exit (bad > 0 || NR == 0)}' \
  "$results/summary.tsv"
