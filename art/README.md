# Card faces

The Windows installer, portable ZIP and APK carry their own assets. The separate card pack uses the same `assets/cards/0001.webp` through `assets/cards/1000.webp` paths as a desktop checkout. Each face measures 375 × 525 pixels. Git stores the composer, the audit notes and the SHA-256 manifest. Artwork is distributed in release assets.

## Install the pack

From the repository root, run `./scripts/install_card_art.sh` with GitHub CLI and Python 3. If you downloaded the matching pack yourself, run `./scripts/install_card_art.sh /path/to/fantasy-card-game-v0.8.0-cards.zip`. The script pins the published artwork independently of the game version. The installer checks the full pack before writing any files, preserves matching files and refuses to overwrite different art.

Run the desktop client from the repository root or point `FCG_ART_DIR` at the folder containing the WebP files. You can run without artwork to work on game logic.

## Recompose an illustration

Use Node 20 or later and install Liberation Serif. Run `npm ci --prefix art` from the repository root. The composer accepts a single painted illustration in `art/illustrations/<id>.png`, `.jpg` or `.webp`. The illustration should have a 4∶3 aspect ratio and leave room around the subject. The composer adds all text, using the active card database and the faction palette.

```sh
node art/compose.mjs 0788
node art/compose.mjs
node art/check.mjs art/cards
```

The first command rebuilds one face. Without arguments the composer renders every available source and leaves other faces alone. The checker requires all 1,000 files. To start from a distribution, copy the installed WebP files into `art/cards/` before composing replacements. Re-exporting the full set from paintings requires the original illustration files.

Batch input in `art/sheets/` supports four columns in reading order. Name a sheet after its first four-digit ID at a 16-card boundary, e.g. `0513.png`. The last sheet has two rows. A correction sheet has sixteen four-digit IDs separated by hyphens. Individual files take precedence. Raw illustrations, scratch sheets and local card exports are ignored by Git.

## Build a pre-release

Published packages use the native Windows MSVC client. Build on Windows with `cargo build --locked --release --target x86_64-pc-windows-msvc -p fcg-client --features gui --bin fantasy-card-game`. Run the executable with `--smoke-test` and transfer it unchanged to the packaging machine. Set `WINDOWS_EXE` to its full path there. GitHub Actions automates this and checks the installed executable against the original hash. The local MinGW fallback is for development. Passing a Wine test does not guarantee that a cross-compiled executable starts on Windows.

Install MinGW-w64 (only for the local fallback), NSIS 3.09 or later, zip, Java 17, Python 3, Node 20 or later, Liberation Serif, Android SDK platform 34, Build Tools 34.0.0, NDK 27.2.12479018 and both Rust targets. Export `ANDROID_HOME` and `ANDROID_NDK_HOME`. Use a Linux x64 machine. The build script generates a local debug key if one does not exist in the output directory. Keep that key private and outside the repository. A test APK signed by a different key cannot update an existing installation. Use another device or Android profile for testing if an upgrade is rejected. Removing the old app can erase its saves.

```sh
rustup target add x86_64-pc-windows-gnu aarch64-linux-android
npm ci --prefix art
./scripts/install_card_art.sh
ART_SRC_DIR="$PWD/assets/cards" ./scripts/package_release.sh
```

The script verifies and copies the finished files without recompression. It checks all 3,000 packaged face entries across the APK, Windows ZIP and standalone card pack, builds the per-user Windows installer from the portable package and writes checksums for all four files to `SHA256SUMS.txt`. Override the output folder with `OUT_DIR`. For separate Cargo caches use `WIN_TARGET` and `ANDROID_TARGET`.
