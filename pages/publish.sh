#!/bin/sh
# Puts pages/out on the gh-pages branch of origin, as its only commit.
set -eu
cd "$(dirname "$0")/.."
url="$(git remote get-url origin)"
from="$(git rev-parse --short HEAD)"
tmp="$(mktemp -d)"
cp -r pages/out/. "$tmp"
( cd "$tmp"
  git init -q
  git add -A
  git commit -qm "Site built from $from"
  git push -fq "$url" HEAD:gh-pages )
rm -rf "$tmp"
echo "pushed gh-pages"
