#!/usr/bin/env bash
# Install the matching release pack locally without changing an existing collection.
set -euo pipefail
cd "$(dirname "$0")/.."
# Fetch a published, immutable input even when building a newer game version.
# Change this pin and art/SHA256SUMS together when the artwork changes.
version="${FCG_ART_VERSION:-0.8.0}"
name="fantasy-card-game-v$version-cards.zip"
mkdir -p assets
stage="$(mktemp -d assets/.art-XXXXXXXX)"
trap 'rm -rf "$stage"' EXIT
if [[ $# -eq 0 ]]; then
    gh release download "v$version" --repo freedominspring/fantasy-card-game --pattern "$name" --dir "$stage"
    pack="$stage/$name"
else
    pack="$1"
fi
python3 - "$pack" "$stage" <<'PY'
from pathlib import Path
from hashlib import sha256
from sys import argv
from zipfile import ZipFile

stage = Path(argv[2]) / 'cards'
stage.mkdir()
dest = Path('assets/cards')
entries = Path('art/SHA256SUMS').read_text().splitlines()
if len(entries) != 1000:
    raise ValueError('Expected a manifest with 1,000 card faces')
with ZipFile(argv[1]) as pack:
    for index, line in enumerate(entries, 1):
        digest, name = line.split()
        if name != f'{index:04}.webp':
            raise ValueError(f'Unexpected filename {name}')
        entry = pack.getinfo(f'assets/cards/{name}')
        if entry.file_size > 1_000_000:
            raise ValueError(f'Oversized card {name}')
        data = pack.read(entry)
        if sha256(data).hexdigest() != digest:
            raise ValueError(f'Incorrect card {name}')
        if (dest / name).exists():
            if (dest / name).read_bytes() != data:
                raise FileExistsError(f'Back up the existing file {dest / name} first')
        else:
            (stage / name).write_bytes(data)

dest.mkdir(exist_ok=True)
for path in stage.iterdir():
    path.rename(dest / path.name)
print("Verified 1,000 card faces in assets/cards.")
PY
