#!/bin/sh
# Общие уведомления для установленных копий на трёх ОС.
set -eu
base=$(CDPATH='' cd "$(dirname "$0")" && pwd)
dest=$1
for file in LICENSE NOTICE; do
    install -m 644 "$base/../$file" "$dest/"
done
install -m 644 "$base/macos/DocumentIcons/SPACE-GROTESK-LICENSE.txt" "$dest/"
install -m 644 "$base/../apps/desktop/assets/agents/AGENT-ICONS-NOTICES.txt" "$dest/"
for locale in ru_RU en_US; do
    install -m 644 "$base/../crates/spelling/dictionaries/LICENSE_$locale.txt" \
        "$dest/SPELLING-LICENSE_$locale.txt"
done
