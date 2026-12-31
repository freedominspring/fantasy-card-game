#!/usr/bin/env bash
# Convert the already-verified portable game into an offline, per-user installer.
set -euo pipefail

if [[ $# -ne 2 ]]; then
    echo "Usage: $0 portable.zip windows-setup.zip" >&2
    exit 2
fi
repo="$(cd "$(dirname "$0")/.." && pwd)"
version="$(grep -m1 '^version = ' "$repo/Cargo.toml" | cut -d'"' -f2)"
[[ "$version" =~ ^([0-9]+\.[0-9]+\.[0-9]+)([-+][0-9A-Za-z.+-]+)?$ ]]
product_version="${BASH_REMATCH[1]}.${FCG_BUILD_NUMBER:-0}"
if [[ -n "${FCG_BUILD_NUMBER:-}" ]]; then
    if [[ ! "$FCG_BUILD_NUMBER" =~ ^[1-9][0-9]{0,4}$ ]] || ((FCG_BUILD_NUMBER > 65535)); then
        echo "Windows build number must be between 1 and 65535" >&2
        exit 1
    fi
    version="$version-build.$FCG_BUILD_NUMBER"
fi
if [[ "$1" -ef "$2" ]]; then
    echo "Portable and installer paths must differ" >&2
    exit 2
fi
mkdir -p "$(dirname "$2")"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
cp "$repo/scripts/windows-setup.nsi" "$stage/"
python3 - "$1" "$stage" "$repo" "$version" <<'PY'
from hashlib import sha256
from pathlib import Path
from subprocess import check_output
from sys import argv
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

stage = Path(argv[2])
repo = Path(argv[3]).resolve()
payload = stage / "payload"
faces = {f"assets/cards/{i:04d}.webp" for i in range(1, 1001)}
hashes = {f"assets/cards/{name}": digest for digest, name in
          (line.split() for line in (repo / "art/SHA256SUMS").read_text().splitlines())}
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

# Package only project inputs. These narrow paths also work in a GitHub source
# archive without .git. Never walk the build output, local art or signing keys.
patterns = (
    ".gitignore", ".gitattributes", ".github/workflows/*.yml",
    "Cargo.toml", "Cargo.lock", "LICENSE", "README.md", "CONTRIBUTING.md", "CHANGELOG.md",
    "android/AndroidManifest.xml", "art/*.md", "art/*.mjs", "art/package.json",
    "art/package-lock.json", "art/SHA256SUMS", "crates/*/Cargo.toml", "crates/*/build.rs",
    "crates/*/src/**/*.rs", "crates/client/ui/*.ttf", "crates/client/ui/OFL-*.txt",
    "crates/client/ui/game.ico", "crates/client/ui/*.webp", "crates/client/ui/*.png", "data/cards.json",
    "data/credits.json", "data/sfx.json", "data/sfx/*.wav", "docs/*.md", "scripts/*.sh", "scripts/*.ps1",
    "scripts/*.mjs", "scripts/*.nsi",
)
sources = {p.relative_to(repo).as_posix() for pattern in patterns for p in repo.glob(pattern)}
if (repo / ".git").exists():
    paths = check_output(["git", "ls-files", "-z"], cwd=repo).decode().split("\0")
    tracked = set(filter(None, paths))
    if tracked - sources:
        raise ValueError(f"Review paths outside the setup source list: {sorted(tracked - sources)}")
    sources = tracked

# Store a versioned folder, fixed timestamps and executable script permissions.
# The game already supplies the 1,000 card faces under assets/cards.
with ZipFile(stage / "source.zip", "w") as source:
    for name in sorted(sources):
        path = repo / name
        if not path.is_file() or path.resolve() != path:
            raise ValueError(f"Invalid source path: {name}")
        entry = ZipInfo(f"fantasy-card-game-v{argv[4]}/{name}")
        entry.external_attr = (0o100755 if name.endswith(".sh") else 0o100644) << 16
        source.writestr(entry, path.read_bytes(), compress_type=ZIP_DEFLATED)
PY
node "$repo/scripts/setup-art.mjs" "$stage"
(
    cd "$stage"
    makensis -V2 -WX "-DGAME_VERSION=$version" "-DPRODUCT_VERSION=$product_version" windows-setup.nsi
    zip -q -0 windows-setup.zip FantasyCardGame-Setup.exe
)
mv "$stage/windows-setup.zip" "$2"
