#!/bin/sh
# Print a checksum of everything the built page is made from. `npm run build` saves it in dist.sum,
# and play.sh compares the two to see if the page needs rebuilding. File dates wouldn't work,
# because git doesn't keep them.
cd "$(dirname "$0")" || exit 1
find index.html package.json package-lock.json tsconfig.json vite.config.ts public src \
  -type f ! -name '.*' -exec cksum {} + | LC_ALL=C sort | cksum
