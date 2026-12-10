#!/usr/bin/env bash
# Assemble l'archive d'une release de MC-RS : exécutable, scripts de lancement, notice, packs, menus,
# plugin d'exemple et licence. Lancé par .github/workflows/release.yml, ou à la main depuis la racine du dépôt.
#
# Usage : scripts/release/package.sh <windows|linux> <exécutable mc-rs-server compilé> <dossier de sortie>
# Écrit <sortie>/mc-rs-<os>-x64.zip (Windows) ou .tar.gz (Linux), et son .sha256 à côté. Le nom de l'archive ne
# porte pas la version : https://github.com/pedrokarim/mc-rs/releases/latest/download/<archive> mène ainsi
# toujours à la dernière release (lien du site de documentation). Le dossier qu'elle contient la porte.
# Procédure de release : dev-docs/43-VERSIONS.md.
set -euo pipefail

os="$1"
binary="$2"
out="$3"
root="$(cd "$(dirname "$0")/../.." && pwd)"
here="$root/scripts/release"

# python3 sur Linux, python sur les machines Windows (où python3 peut n'être que le raccourci du Store).
if python3 -c "" 2>/dev/null; then py=python3; else py=python; fi

version="$("$py" "$here/release_info.py" version)"
minecraft="$("$py" "$here/release_info.py" minecraft)"
protocol="$("$py" "$here/release_info.py" protocol)"
name="mc-rs-$version-$os-x64"
archive_name="mc-rs-$os-x64"

mkdir -p "$out"
stage="$(mktemp -d)"
dir="$stage/$name"
mkdir -p "$dir/plugins" "$dir/menu_forge"

case "$os" in
  windows)
    cp "$binary" "$dir/mc-rs-server.exe"
    cp "$here/start.bat" "$dir/start.bat"
    ;;
  linux)
    cp "$binary" "$dir/mc-rs-server"
    cp "$here/start.sh" "$dir/start.sh"
    chmod 755 "$dir/mc-rs-server" "$dir/start.sh"
    ;;
  *)
    echo "système inconnu : $os (windows ou linux)" >&2
    exit 1
    ;;
esac

sed -e "s/{VERSION}/$version/g" -e "s/{MINECRAFT}/$minecraft/g" -e "s/{PROTOCOL}/$protocol/g" \
  "$here/LISEZMOI.txt" > "$dir/LISEZMOI.txt"
cp "$root/LICENSE" "$dir/LICENSE"
cp -R "$root/resource_packs" "$dir/resource_packs"
cp -R "$root/menu_forge/export" "$dir/menu_forge/export"
cp "$root/plugins/README.md" "$dir/plugins/README.md"
cp -R "$root/plugins/example-lua" "$dir/plugins/example-lua"

# Les .gitattributes du dépôt imposent LF ; cmd.exe et le Bloc-notes attendent CRLF.
if [ "$os" = windows ]; then
  for f in "$dir/start.bat" "$dir/LISEZMOI.txt" "$dir/LICENSE"; do
    "$py" -c 'import sys; p=sys.argv[1]; b=open(p,"rb").read().replace(b"\r\n",b"\n"); open(p,"wb").write(b.replace(b"\n",b"\r\n"))' "$f"
  done
fi

if [ "$os" = windows ]; then
  archive="$out/$archive_name.zip"
  "$py" - "$stage" "$name" "$archive" <<'EOF'
import os, sys, zipfile
stage, name, archive = sys.argv[1:4]
with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for base, _, files in os.walk(os.path.join(stage, name)):
        for f in sorted(files):
            path = os.path.join(base, f)
            z.write(path, os.path.relpath(path, stage))
EOF
else
  archive="$out/$archive_name.tar.gz"
  tar -C "$stage" -czf "$archive" "$name"
fi

(cd "$out" && sha256sum "$(basename "$archive")" > "$(basename "$archive").sha256")
echo "$archive"
