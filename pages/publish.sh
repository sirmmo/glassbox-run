#!/bin/sh
# Puts pages/out on the gh-pages branch and pushes it.
set -eu
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
git worktree add -q --detach "$tmp"
( cd "$tmp"
  git checkout -q --orphan gh-pages
  git rm -rfq .
  cp -r "$OLDPWD/pages/out/." .
  git add -A
  git commit -qm "Site built from $(git -C "$OLDPWD" rev-parse --short HEAD)"
  git push -fq origin gh-pages )
git worktree remove --force "$tmp"
git branch -Dq gh-pages
echo "pushed gh-pages"
