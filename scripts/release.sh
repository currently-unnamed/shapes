#!/usr/bin/env bash
# Cut a release: bump Cargo.toml's version, commit everything, tag it, push.
# Pushing a tag shaped like a version (see .github/workflows/release.yml) is what
# kicks off the actual GitHub release build — so this is the point of no easy return.
#
# The same from GitHub, with no checkout: Actions → Cut release → Run workflow
# (.github/workflows/cut-release.yml).
set -euo pipefail
# From the repository's top, wherever this is run from: the script is in scripts/, and
# Cargo.toml — which it reads and rewrites — is not. As release-local.sh finds it.
cd "$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)"

branch=$(git rev-parse --abbrev-ref HEAD)
if [[ "$branch" != "main" ]]; then
    echo "On branch '$branch', not main — releases go out from main. Aborting." >&2
    exit 1
fi

current=$(grep -m1 '^version = ' Cargo.toml | sed -E 's/version = "(.*)"/\1/')
IFS='.' read -r major minor patch <<< "$current"

read -rp "Commit message (empty: the version, as the tag has it): " message

read -rp "Version bump (major/minor/patch): " bump
bump=$(printf '%s' "$bump" | tr '[:upper:]' '[:lower:]')
case "$bump" in
    major) major=$((major + 1)); minor=0; patch=0 ;;
    minor) minor=$((minor + 1)); patch=0 ;;
    patch) patch=$((patch + 1)) ;;
    *) echo "Bump must be major, minor or patch, not '$bump'." >&2; exit 1 ;;
esac

new="$major.$minor.$patch"
tag="v$new"

# No message typed: the commit is named for the release it is, as the tag is — "v0.1.6".
if [[ -z "$message" ]]; then
    message="$tag"
fi

if git rev-parse "$tag" >/dev/null 2>&1; then
    echo "Tag $tag already exists." >&2
    exit 1
fi

echo "$current -> $new"
sed -i.bak -E "s/^version = \".*\"/version = \"$new\"/" Cargo.toml
rm -f Cargo.toml.bak

# Cargo.lock carries this crate's own version too, and cargo only rewrites it on a
# real build — skip this and the lock silently drifts from Cargo.toml (see 8222519).
cargo build

git add -A
git commit -m "$message"
git tag "$tag"
git push
git push origin "$tag"

echo "Released $tag"
