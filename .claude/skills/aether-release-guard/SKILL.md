---
name: aether-release-guard
description: Standing release & changelog discipline for the Aether repository. ALWAYS trigger whenever making any code/UI/config/build change in Aether, logging to UNRELEASED.md, preparing a commit or push, bumping versions across Cargo/Tauri/npm/scripts, or creating a GitHub Release so releases never stay stuck at 0.1.0.
---

# Aether Release Guard

Standing workflow for **every update** in `/Users/vanh/Documents/Aether`.

## Language
- Write `UNRELEASED.md` bullets concisely in Vietnamese (keep technical identifiers, filenames, flags, and code in English).
- Keep version numbers, git tags, and commit messages in English semver format.

## Rule 1 — Always record changes in `UNRELEASED.md`
Whenever you complete any functional change, bug fix, UI change, performance optimization, or CI/build update:
1. Read `UNRELEASED.md` at repository root (create it if missing).
2. Add a concise bullet under `### Tính năng mới`, `### Sửa lỗi`, `### Tối ưu`, or `### Thay đổi khác`.
3. Only log verified changes; avoid duplicates.

## Rule 2 — Never stay stuck at `0.1.0` when pushing a release to GitHub
Every time you publish a new GitHub Release or release tag:
1. **Bump semver version**:
   - Patch (`0.1.0` -> `0.1.1`): bug fixes, small tweaks.
   - Minor (`0.1.x` -> `0.2.0`): new features.
   - Major (`0.x.y` -> `1.0.0`): breaking protocol or stable milestone (confirm with user first).
2. Update the version consistently in:
   - `Cargo.toml` (`[workspace.package] version`)
   - `apps/aether-windows/src-tauri/Cargo.toml`
   - `apps/aether-windows/package.json`
   - `apps/aether-windows/src-tauri/tauri.conf.json`
   - `scripts/build-macos.sh` (use `Aether_${VERSION}_aarch64.dmg`)
3. Copy `UNRELEASED.md` entries into the GitHub Release notes, then reset `UNRELEASED.md` to empty headings for the next cycle.
4. Tag `vX.Y.Z` matching the bumped version and push so GitHub Actions uploads all 4 Windows `.exe` assets alongside the macOS `.dmg`.
5. Keep GitHub Release titles short, matching the original style: **`Aether vX.Y.Z`** (e.g., `Aether v0.1.1`, no long feature lists in the title).

## Rule 3 — Protect base settings & cross-platform compatibility
- Never silently mutate `apps/aether-windows` base `StreamSettings` / `aether-config.json` schema in a way that breaks Windows or Android.
- macOS Menu Bar settings should inherit from the in-app base settings (`StreamSettings`) rather than overwriting or breaking them. Store macOS-only menu/HUD prefs separately when persistence is requested.
- Combine with `smart-solve` (GitNexus impact check before edits, `detect-changes` before commit, verify tests & build).
