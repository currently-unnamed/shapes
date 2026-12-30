#!/usr/bin/env bash
# A release cut from this machine, for when GitHub Actions cannot run the Release
# workflow (.github/workflows/release.yml). It does that workflow's steps with the same
# tool, dist: builds the artifacts, creates the GitHub release, and commits the formula
# to the tap.
#
#   scripts/release-local.sh             # test, build, and say what would be published
#   scripts/release-local.sh --publish   # the same, then publish
#   scripts/release-local.sh --no-test   # skip cargo test
#
# The version is Cargo.toml's and the tag is v<version>: commit the version, tag it and
# push both first, as for any release. This script makes no commit and no tag here.
#
# It builds for this machine's own target and no other — there is no cross toolchain
# here — and dist writes a formula for exactly what was built. So a release cut on an
# Apple Silicon Mac installs by brew on Apple Silicon Macs only: on an Intel Mac or on
# Linux `brew upgrade` has nothing to install until the workflow has run, and the shell
# installer and shapes-update find no archive for those platforms or for Windows.
#
# When Actions is back, put the full release in its place:
#
#   gh release delete v<version> --yes     # the tag stays
#   gh run rerun <the Release run's id>    # or push the tag again
#
# The workflow then builds every platform and writes the formula over this one. Until
# then, cancel the run that is queued (gh run cancel <id>): it fails on a release that
# is already there.
set -euo pipefail

publish=false
test=true
for arg in "$@"; do
  case "$arg" in
    --publish) publish=true ;;
    --no-test) test=false ;;
    *) echo "usage: scripts/release-local.sh [--publish] [--no-test]" >&2; exit 2 ;;
  esac
done

cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"

for tool in cargo dist gh git python3; do
  command -v "$tool" >/dev/null 2>&1 || { echo "$tool is not installed" >&2; exit 1; }
done

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
tag="v$version"
target=$(rustc -vV | sed -n 's/^host: //p')
# The tap is dist's to name, as it is for the workflow and for the update check.
tap=$(sed -n 's/^tap = "\(.*\)"$/\1/p' dist-workspace.toml)
formula=$(sed -n 's/^formula = "\(.*\)"$/\1/p' dist-workspace.toml)
out=target/distrib

# A release is built from its own commit: the tag, pushed, with nothing else in the tree.
# A file git does not track is not in the build or in the source archive, and is passed by.
if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
  echo "the working tree has changes: commit or stash them, a release is built from its tag" >&2
  exit 1
fi
if [ "$(git rev-parse -q --verify "refs/tags/$tag^{commit}" || true)" != "$(git rev-parse HEAD)" ]; then
  echo "$tag is not a tag of the commit checked out: tag the commit of version $version, or check the tag out" >&2
  exit 1
fi
if ! git ls-remote --exit-code --tags origin "refs/tags/$tag" >/dev/null 2>&1; then
  echo "$tag is not on origin: git push origin main $tag" >&2
  exit 1
fi

if $test; then
  echo "== cargo test"
  cargo test --quiet
fi

echo "== dist build: $tag for $target"
rm -rf "$out"
dist build --tag="$tag" --artifacts=all --target="$target" --output-format=json > target/dist-manifest.json

# What the workflow uploads: every artifact of the manifest, and nothing else in the folder.
files=()
while IFS= read -r name; do
  files+=("$out/$name")
done < <(python3 -c 'import json, sys; print("\n".join(sorted(json.load(open(sys.argv[1]))["artifacts"])))' target/dist-manifest.json)
python3 -c 'import json, sys; m = json.load(open(sys.argv[1])); open(sys.argv[2], "w").write(m["announcement_github_body"]); open(sys.argv[3], "w").write(m["announcement_title"])' \
  target/dist-manifest.json target/release-notes.md target/release-title.txt

echo "== built"
printf '  %s\n' "${files[@]}"
echo "  formula: $out/$formula.rb, for $target only"

if ! $publish; then
  echo "nothing published. To publish: scripts/release-local.sh --publish"
  exit 0
fi

if gh release view "$tag" >/dev/null 2>&1; then
  echo "the release $tag is already on GitHub: gh release delete $tag --yes takes it down, and the tag stays" >&2
  exit 1
fi

echo "== GitHub release $tag"
gh release create --target "$(git rev-parse HEAD)" --title "$(cat target/release-title.txt)" --notes-file target/release-notes.md -- "$tag" "${files[@]}"

# The formula goes to a fresh clone of the tap, so that a clone kept on this machine and
# whatever is in it are left alone.
echo "== formula to $tap"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git clone --quiet --depth 1 "git@github.com:$tap.git" "$work/tap"
mkdir -p "$work/tap/Formula"
cp "$out/$formula.rb" "$work/tap/Formula/$formula.rb"
# As the workflow does: the description and the homepage are the project's own words.
brew style --except-cops FormulaAudit/Homepage,FormulaAudit/Desc,FormulaAuditStrict --fix "$work/tap/Formula/$formula.rb" >/dev/null 2>&1 || true
git -C "$work/tap" add "Formula/$formula.rb"
if git -C "$work/tap" diff --cached --quiet; then
  echo "the tap already has this formula"
else
  git -C "$work/tap" commit --quiet -m "$formula $version"
  git -C "$work/tap" push --quiet
fi

echo "== published $tag for $target"
# brew names a tap without the homebrew- of its repository.
echo "  brew update && brew upgrade ${tap/homebrew-/}/$formula"
queued=$(gh run list --workflow Release --json databaseId,status,headBranch --jq ".[] | select(.headBranch == \"$tag\" and .status != \"completed\") | .databaseId" 2>/dev/null || true)
if [ -n "$queued" ]; then
  echo "  the Release workflow is still waiting for $tag; cancel it, it fails on a release that is there:"
  for id in $queued; do echo "    gh run cancel $id"; done
fi
