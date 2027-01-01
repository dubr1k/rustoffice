#!/usr/bin/env bash
# Локальная проверка publish.sh. В PATH нет ни gh, ни curl из системы.
set -euo pipefail
script=$(cd "$(dirname "$0")" && pwd)/publish.sh
export sample
sample=$(mktemp -d)
trap 'rm -rf "$sample"' EXIT
cd "$sample"
mkdir bin
for cmd in bash mktemp jq cat wc cut tr sha256sum grep sed tail sort cmp mkdir rm; do
  ln -s "$(command -v "$cmd")" "bin/$cmd"
done
cat > bin/gh <<'MOCK'
#!/usr/bin/env bash
set -eu
case "$*" in
  'api repos/example/test/releases/1') cat "$sample/draft.json" ;;
  'api repos/example/test/git/ref/tags/'*) printf '%s\n' "$commit" ;;
  'api repos/example/test/actions/runs/2') cat "$sample/build.json" ;;
  'api repos/example/test/actions/runs/3') cat "$sample/windows-setup.json" ;;
  'api repos/example/test/actions/runs/2/artifacts') range='[0:4]' ;;
  'api repos/example/test/actions/runs/3/artifacts') range='[4:5]' ;;
  'api -H Accept: application/octet-stream repos/example/test/releases/assets/'*)
    cat "$sample/file-${4##*/}" ;;
  'run view 3 --repo example/test --log') cat "$sample/setup.log" ;;
  'api -X PATCH repos/example/test/releases/1 '*)
    echo updated >> "$sample/calls"
    jq '.draft=false' "$sample/draft.json" ;;
  *) exit 2 ;;
esac
if [[ -n ${range:-} ]]; then
  jq ".assets$range | {total_count:length,artifacts:map(. + {expired:false})}" "$sample/draft.json"
fi
MOCK
cat > bin/curl <<'MOCK'
#!/usr/bin/env bash
set -eu
case "$*" in
  *'https://api.github.com/repos/example/test/releases/latest -o latest.json')
    jq '.draft=false' "$sample/draft.json" > latest.json ;;
  *'/v0.1.4/SHA256SUMS -o SHA256SUMS') cat "$sample/file-6" > SHA256SUMS ;;
  *) exit 2 ;;
esac
MOCK
printf '#!/bin/sh\nexit 0\n' > bin/sleep
chmod +x bin/{gh,curl,sleep}
export PATH="$sample/bin"
export GITHUB_REPOSITORY=example/test DRAFT=1 BUILD=2 SETUP=3
export commit=1111111111111111111111111111111111111111
for workflow in build windows-setup; do
  jq -n --arg name "$workflow" --arg sha "$commit" '
    {head_repository:{full_name:"example/test"},head_branch:"main",head_sha:$sha,
     path:(".github/workflows/"+$name+".yml"),conclusion:"success",event:"workflow_run"}' > "$workflow.json"
done
packages=(RustOffice-0.1.4-macos-arm64.zip RustOffice-0.1.4-macos-x86_64.zip
  RustOffice-0.1.4-windows-x64.zip rustoffice-0.1.4-linux-x86_64.tar.gz RustOffice-0.1.4-windows-x64-Setup.exe)
for name in "${packages[@]}"; do printf '%s' "$name" > "$name"; done
sha256sum "${packages[@]}" > SHA256SUMS
printf 'notices' > THIRD-PARTY-NOTICES.txt
export METADATA
METADATA=$(printf 'notesnotices' | sha256sum | cut -d' ' -f1)
id=0
for name in "${packages[@]}" SHA256SUMS THIRD-PARTY-NOTICES.txt; do
  id=$((id+1))
  cat "$name" > "file-$id"
  jq -n --arg name "$name" --argjson id "$id" --argjson size "$(wc -c < "$name")" \
    --arg hash "$(sha256sum "$name" | cut -d' ' -f1)" '
    {name:$name,id:$id,digest:("sha256:"+$hash),size:$size,state:"uploaded"}' >> assets
done
jq -s --arg sha "$commit" '{assets:.,target_commitish:$sha,tag_name:"v0.1.4",name:"v0.1.4",
  draft:true,prerelease:false,body:"notes",id:1,html_url:"test"}' assets > initial.json
cat initial.json > draft.json
printf 'RUN_ID: 2\nSource %s / sha256:%s\nDIGEST: %s\n' "$commit" \
  "$(sed -n '3p' SHA256SUMS | cut -d' ' -f1)" "$(tail -1 SHA256SUMS | cut -d' ' -f1)" > setup.log
bash "$script"
test "$(cat calls)" = updated
for change in '.assets[0].size += 1' '.assets[5].digest = "wrong"' '.assets |= .[0:6]' \
              '.assets += [{name:"SHA256SUMS.sig"}]' '.name = "v0.1.2" | .tag_name = .name' '.body = "changed"'; do
  jq "$change" initial.json > draft.json
  if bash "$script" > error.log 2>&1; then echo "Пропущена ошибка $change"; exit 1; fi
  test "$(cat calls)" = updated
done
echo 'Семь файлов проверены. Изменённые комплекты отклонены.'
