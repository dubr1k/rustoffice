"""Собирает тестовые программы для Windows в одну папку.

Вход — вывод `cargo xwin test --no-run --message-format=json`. Программы
копируются в папку назначения, рядом пишется tests.tsv: пакет, цель, вид,
путь к программе и папка пакета. Папка пакета нужна тестам как рабочая.

    python3 tools/ci/windows-tests.py cargo.json /ci-cache/windows-tests/123
"""

import json
import shutil
import sys
from pathlib import Path


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    source, destination = Path(sys.argv[1]), Path(sys.argv[2])
    destination.mkdir(parents=True, exist_ok=True)
    rows = []
    for line in source.read_text(encoding="utf-8").splitlines():
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if message.get("reason") != "compiler-artifact" or not message.get("executable"):
            continue
        if not message["profile"]["test"]:
            continue
        executable = Path(message["executable"])
        package = message["package_id"].split("#")[-1].split("@")[0].split("/")[-1]
        target, kind = message["target"]["name"], message["target"]["kind"][0]
        copy = destination / f"{package}-{target}-{kind}.exe"
        shutil.copy2(executable, copy)
        folder = str(Path(message["manifest_path"]).parent)
        rows.append("\t".join([package, target, kind, str(copy), folder]))
    if not rows:
        print("тестовые программы не найдены", file=sys.stderr)
        return 1
    (destination / "tests.tsv").write_text("\n".join(rows) + "\n", encoding="utf-8")
    print(f"{len(rows)} тестовых программ в {destination}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
