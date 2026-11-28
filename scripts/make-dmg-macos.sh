#!/usr/bin/env bash
# Crea una imagen .dmg con "Copiar de OneDrive.app" y un acceso directo a Aplicaciones para arrastrarla.
# Uso: scripts/make-dmg-macos.sh [salida.dmg]   (requiere haber ejecutado antes scripts/bundle-macos.sh)
set -euo pipefail

cd "$(dirname "$0")/.."
APP="dist/Copiar de OneDrive.app"
OUT=${1:-dist/OneDrive-Downloader.dmg}

if [ ! -d "$APP" ]; then
  echo "No existe $APP; ejecuta antes scripts/bundle-macos.sh" >&2
  exit 1
fi

STAGING=$(mktemp -d)
trap 'rm -rf "$STAGING"' EXIT
ditto "$APP" "$STAGING/Copiar de OneDrive.app"
ln -s /Applications "$STAGING/Aplicaciones"

rm -f "$OUT"
hdiutil create -volname "Copiar de OneDrive" -srcfolder "$STAGING" -fs HFS+ -format UDZO -ov "$OUT"

echo "Imagen creada en: $OUT"
