#!/usr/bin/env bash
# Download the Chromium 99 snapshot (revision 961656) used for e2e checks.
set -euo pipefail

DEST="${DEST:-/tmp/chrome99}"
REV="${CHROME99_REV:-961656}"
URL="https://storage.googleapis.com/chromium-browser-snapshots/Linux_x64/${REV}/chrome-linux.zip"

if [ -x "$DEST/chrome-linux/chrome" ]; then
  echo "Chromium 99 already present at $DEST/chrome-linux/chrome"
  "$DEST/chrome-linux/chrome" --version
  exit 0
fi

rm -rf "$DEST" /tmp/chrome99.zip
mkdir -p "$DEST"
curl -fSL --retry 3 -o /tmp/chrome99.zip "$URL"
unzip -q /tmp/chrome99.zip -d "$DEST"
rm -f /tmp/chrome99.zip
"$DEST/chrome-linux/chrome" --version || true

cat <<'EOF'
Chromium 99 extracted. On Debian/Ubuntu you may need:
  apt-get install -y libnss3 libatk1.0-0 libatk-bridge2.0-0 libcups2 libdrm2 \
    libxkbcommon0 libxcomposite1 libxdamage1 libxfixes3 libxrandr2 libgbm1 \
    libasound2 libpango-1.0-0 libcairo2 libx11-6 libxcb1 libxext6 libxi6 libxtst6 fonts-liberation
EOF
