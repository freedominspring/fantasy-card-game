# Contributing to Fantasy Card Game

## Git Workflow & Etiquette
- **Branches:** Never commit feature work directly to `main`. Use short-lived branches named `feat/<topic>`, `fix/<topic>`, or `docs/<topic>`.
- **Commit style:** Use Conventional Commits:
  - `feat(core): ...`
  - `fix(ai): ...`
  - `test(progression): ...`
  - `docs: ...`
  - `ci: ...`
  - `chore: ...`
- **Merging & tagging:** Merge clean feature branches into `main` with `git merge --no-ff`, and tag milestones with annotated SemVer tags (`v0.1.0`, `v0.2.0`, `v0.3.0`, ...).
- **Never commit:**
  - Build artifacts (`target/`, `*.apk`, `*.exe`, `*.msi`, `*.db`).
  - Secrets, API keys, or local `.env` files.
  - Draft or un-audited AI art.

## Git LFS Rules for Card Art
- Only **final, audited** card illustrations are committed, compressed as **`.webp`** via Git LFS (`.gitattributes` already tracks `*.webp`).
- Commit each card's final art **once** — never store intermediate generations or duplicate PNG/JPG/WebP formats in Git history.

## Verification Before Opening a PR
Run the local CI script:
```bash
./scripts/ci-check.sh
```
Every PR must pass `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`.

## Safe Rollback Commands
- **Revert a merged milestone cleanly on `main`:**
  ```bash
  git revert -m 1 <merge-commit-sha>
  ```
- **Roll back a local unpushed commit:**
  ```bash
  git reset --soft HEAD~1
  ```
- **Check out a previous tagged release:**
  ```bash
  git checkout v0.2.0
  ```
