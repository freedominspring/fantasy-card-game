#!/usr/bin/env bash
# Convert the already-verified portable game into an offline, per-user installer.
set -euo pipefail

if [[ $# -ne 2 ]]; then
    echo "Usage: $0 portable.zip windows-setup.zip" >&2
    exit 2
fi
repo="$(cd "$(dirname "$0")/.." && pwd)"
version="$(grep -m1 '^version = ' "$repo/Cargo.toml" | cut -d'"' -f2)"
if [[ -n "${FCG_BUILD_NUMBER:-}" ]]; then
    version="$version-build.$FCG_BUILD_NUMBER"
fi
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.+-]+)?$ ]]
if [[ "$1" -ef "$2" ]]; then
    echo "Portable and installer paths must differ" >&2
    exit 2
fi
mkdir -p "$(dirname "$2")"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
cp "$repo/scripts/windows-setup.nsi" "$stage/"
python3 - "$1" "$stage" "$repo/art/SHA256SUMS" "$version" <<'PY'
from hashlib import sha256
from pathlib import Path
from sys import argv
from zipfile import ZipFile

stage = Path(argv[2])
payload = stage / "payload"
faces = {f"assets/cards/{i:04d}.webp" for i in range(1, 1001)}
hashes = {f"assets/cards/{name}": digest for digest, name in
          (line.split() for line in Path(argv[3]).read_text().splitlines())}
if hashes.keys() != faces:
    raise ValueError("Incomplete card manifest")
files = faces | {"LICENSE", "OFL-lato.txt", "OFL-marcellus.txt", "README.txt",
                 "data/sfx.json", "data/credits.json", "fantasy-card-game.exe"}
with ZipFile(argv[1]) as package:
    names = [entry.filename for entry in package.infolist() if not entry.is_dir()]
    if sorted(names) != sorted(files):
        raise ValueError("Unexpected or missing files in portable Windows ZIP")
    if not package.read("README.txt").startswith(f"Fantasy Card Game v{argv[4]} ".encode()):
        raise ValueError("Portable game and installer versions must agree")
    for name in sorted(files):
        data = package.read(name)
        if name in hashes and sha256(data).hexdigest() != hashes[name]:
            raise ValueError(f"Unexpected card face {name}")
        path = payload / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)

# Delete only the files we installed. Never glob a player's directory.
with (stage / "remove-files.nsh").open("w") as out:
    for name in sorted(files):
        print('Delete "$INSTDIR\\' + name.replace("/", "\\") + '"', file=out)
PY
(
    cd "$stage"
    makensis -V2 -WX "-DGAME_VERSION=$version" windows-setup.nsi
    zip -q -0 windows-setup.zip FantasyCardGame-Setup.exe
)
mv "$stage/windows-setup.zip" "$2"
