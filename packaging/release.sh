#!/usr/bin/env bash
# One-command release for macOS + GitHub (Linux/Windows are added by CI).
#   packaging/release.sh <version>
# Steps: bump Cargo.toml, commit, tag, push, build universal macOS binary and
# DMG (incremental, cached), install ~/Applications/Nucleon.app, open the
# GitHub release with the DMG. GitHub Actions adds the Linux AppImage and the
# Windows installer to the same release.
set -euo pipefail

VERSION="${1:?usage: packaging/release.sh <version>   e.g. packaging/release.sh 1.1.0}"
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "version must be X.Y.Z" >&2; exit 1; }
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
TAG="v$VERSION"
if git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
  echo "tag $TAG already exists" >&2
  exit 1
fi

# 1. Bump version and refresh the lockfile.
sed -i '' "0,/^version = \".*\"/s//version = \"$VERSION\"/" Cargo.toml
cargo check --quiet

# 2. Commit and push main + tag.
git add -A
if ! git diff --cached --quiet; then
  git commit -q -m "Release $TAG"
fi
git tag -a "$TAG" -m "Nucleon $TAG"
git push origin main
git push origin "$TAG"

# 3. Build the universal macOS app (incremental) and DMG.
cargo build --release --locked --target aarch64-apple-darwin
cargo build --release --locked --target x86_64-apple-darwin
mkdir -p target/universal dist
lipo -create \
  target/aarch64-apple-darwin/release/nucleon \
  target/x86_64-apple-darwin/release/nucleon \
  -output target/universal/nucleon
packaging/macos/bundle.sh target/universal/nucleon "$VERSION" dist macos-universal
DMG="dist/Nucleon-$VERSION-macos-universal.dmg"

# 4. Install for local use.
mkdir -p "$HOME/Applications"
rm -rf "$HOME/Applications/Nucleon.app" "$HOME/Applications/NUCLEON.app"
cp -R dist/Nucleon.app "$HOME/Applications/Nucleon.app"

# 5. Open the GitHub release; CI uploads Linux and Windows assets to it.
if gh release view "$TAG" >/dev/null 2>&1; then
  gh release upload "$TAG" "$DMG" --clobber
else
  gh release create "$TAG" "$DMG" --title "Nucleon $TAG" --generate-notes
fi
echo "released $TAG"
