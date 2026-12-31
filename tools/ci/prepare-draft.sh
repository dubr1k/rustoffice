#!/usr/bin/env bash
# Только подготовка черновика. Тег и состояние публикации не меняются.
set -euo pipefail
for id in "$DRAFT" "$BUILD" "$SETUP"; do [[ $id =~ ^[0-9]+$ ]]; done
repo="repos/$GITHUB_REPOSITORY"
release="$repo/releases/$DRAFT"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
sha=$(gh api "$repo/actions/runs/$BUILD" | jq -er --arg repo "$GITHUB_REPOSITORY" '
  select(.head_repository.full_name == $repo and .head_branch == "main" and
    .path == ".github/workflows/build.yml" and .conclusion == "success") | .head_sha')
[[ $sha =~ ^[0-9a-f]{40}$ ]]
tag=$(gh api "$release" | jq -er 'select(.draft and .tag_name == .name) | .tag_name')
[[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]
version=${tag#v}
packages=("RustOffice-$version-macos-arm64.zip" "RustOffice-$version-macos-x86_64.zip"
          "RustOffice-$version-windows-x64.zip" "rustoffice-$version-linux-x86_64.tar.gz"
          "RustOffice-$version-windows-x64-Setup.exe")
draft() {
  gh api "$release" | jq -e --arg sha "$sha" --arg tag "$tag" '
    select(.draft and (.prerelease | not) and .target_commitish == $sha and
      .tag_name == $tag and .name == $tag and
      all(.assets[]; .name != "SHA256SUMS.sig" and .state == "uploaded"))' > draft.json
}
draft
gh api "$repo/actions/runs/$SETUP" | jq -e --arg repo "$GITHUB_REPOSITORY" '
  .head_repository.full_name == $repo and .head_branch == "main" and
  .path == ".github/workflows/windows-setup.yml" and .conclusion == "success"' >/dev/null
gh api "$repo/actions/runs/$BUILD/artifacts" > build.json
gh api "$repo/actions/runs/$SETUP/artifacts" > setup.json
jq -e '.total_count == 4' build.json >/dev/null
jq -e '.total_count == 1' setup.json >/dev/null
for name in "${packages[@]}"; do
  src=build.json
  if [[ $name == *-Setup.exe ]]; then src=setup.json; fi
  item=$(jq -ce --arg n "$name" '.artifacts[] | select(.name == $n and .expired == false)' "$src")
  id=$(jq -er .id <<< "$item")
  [[ $id =~ ^[0-9]+$ ]]
  gh api "$repo/actions/artifacts/$id/zip" > "$name"
  test "sha256:$(sha256sum "$name" | cut -d' ' -f1)" = "$(jq -er .digest <<< "$item")"
done
sha256sum "${packages[@]}" > SHA256SUMS
gh run view "$SETUP" --repo "$GITHUB_REPOSITORY" --log > setup.log
grep -Eq "RUN_ID: $BUILD[[:space:]]*$" setup.log
grep -Fq "Source $sha / sha256:$(sed -n '3p' SHA256SUMS | cut -d' ' -f1)" setup.log
grep -Fq "DIGEST: $(tail -1 SHA256SUMS | cut -d' ' -f1)" setup.log
for name in "${packages[@]}" SHA256SUMS; do
  draft
  digest="sha256:$(sha256sum "$name" | cut -d' ' -f1)"
  if jq -e --arg n "$name" 'any(.assets[]; .name == $n)' draft.json >/dev/null; then
    jq -e --arg n "$name" --arg d "$digest" 'any(.assets[]; .name == $n and .digest == $d)' draft.json >/dev/null
    continue
  fi
  gh api -X POST -H 'Content-Type: application/octet-stream' --input "$name" \
    "https://uploads.github.com/$release/assets?name=$name" |
    jq -e --arg n "$name" --arg d "$digest" 'select(.name == $n and .digest == $d and .state == "uploaded") | .name'
done
draft
echo "Draft $DRAFT · $tag · build $BUILD · Windows Setup $SETUP" >> "$GITHUB_STEP_SUMMARY"
echo "Packages and SHA256SUMS staged. No signature or publication." >> "$GITHUB_STEP_SUMMARY"
