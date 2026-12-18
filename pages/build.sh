#!/bin/sh
# Builds the GitHub Pages site from README.md and docs/FORMAT.md into the directory given
# (default: pages/out). Needs pandoc 3.
#     pages/build.sh && pages/publish.sh
set -eu
cd "$(dirname "$0")/.."
out="${1:-pages/out}"
blob=https://github.com/sirmmo/glassbox-run/blob/main
mkdir -p "$out"
touch "$out/.nojekyll"
# Tables are wrapped so that wide ones scroll by themselves on a narrow screen.
wrap='s|<table|<div class="table"><table|g; s|</table>|</table></div>|g'
sed -e "s|(docs/FORMAT.md)|(format.html)|g" -e "s|(examples/valley.scn)|($blob/examples/valley.scn)|g" README.md |
  pandoc -f gfm -t html5 --template pages/template.html -M pagetitle="glassbox-run" -M home=1 |
  sed "$wrap" > "$out/index.html"
# The format has its own list of contents in the text; the side one replaces it here.
awk '/^1\. \[Files\]/{skip=1} skip&&/^## /{skip=0} !skip' docs/FORMAT.md |
  pandoc -f gfm -t html5 --toc --toc-depth=2 --template pages/template.html \
    -M pagetitle="The GlassBox format" -M format=1 |
  sed "$wrap" > "$out/format.html"
echo "built $out"
