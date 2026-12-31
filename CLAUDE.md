<!-- gitnexus:start -->
# GitNexus — Code Intelligence

This project is indexed by GitNexus as **Aether** (661 symbols, 1168 relationships, 11 execution flows).

> Index stale? Run `node .gitnexus/run.cjs analyze --index-only` from the project root — it auto-selects an available runner. No `.gitnexus/run.cjs` yet? Bootstrap with `npx`, `bunx`, or `pnpm dlx` — e.g. `bunx gitnexus@latest analyze` (npm 11 npx crash; #1939).

## Always Do

- **MUST run impact before editing.** Use `impact({target: "symbolName", direction: "upstream"})` or `node .gitnexus/run.cjs impact "symbolName" --direction upstream --repo .`; report callers, processes, and risk. Never substitute grep for graph analysis.
- **MUST analyze graph changes before committing.** Use `detect_changes({scope: "all"})` (MCP) or `node .gitnexus/run.cjs detect-changes --scope all --repo .` (CLI fallback). `partial: true` or `truncated: true` is not a clean check — a zero means unseen, not unaffected; re-run it. For regression review: `detect_changes({scope: "compare", base_ref: "main"})` or `node .gitnexus/run.cjs detect-changes --scope compare --base-ref "main" --repo .`.
- MUST warn on HIGH/CRITICAL `risk` pre-edit; never use `riskSharedAxes` to waive a HIGH/CRITICAL `risk` warning. Compare File/symbol: MCP File omits axes; Graph-RAG expands File.
- **MUST treat `risk: UNKNOWN` as unresolved, not as low.** An empty caller set is not evidence the symbol is unused — it can also mean the callers are not resolvable by the index (plain-object property access, dynamic dispatch, cross-language calls). `impact` pairs `UNKNOWN` with a `riskNote` saying so. Confirm with a text search before treating the symbol as safe to change or delete; do not proceed on the strength of a zero.
- **MUST use `query({search_query: "concept"})` for concepts/flows, `context({name: "symbolName"})` for a named symbol, or `impact` for blast radius, on read-only callers, dependencies, imports, or execution flow.** Graph first; text search only for empty/`UNKNOWN`/literals.
- For security review, `explain({target: "fileOrSymbol"})` lists taint findings (source→sink flows; needs `analyze --pdg`).

## Never Do

- NEVER edit a function, class, or method before MCP/CLI impact analysis.
- NEVER ignore HIGH or CRITICAL risk warnings from impact analysis, and never read `UNKNOWN` as an all-clear — it means the walk could not answer, which is the one verdict that requires confirming by other means.
- NEVER rename symbols with find-and-replace — use `rename` which understands the call graph.
- NEVER commit before MCP/CLI graph change analysis.

## Resources

| Resource | Use for |
| --- | --- |
| `gitnexus://repo/Aether/context` | Codebase overview, check index freshness |
| `gitnexus://repo/Aether/clusters` | All functional areas |
| `gitnexus://repo/Aether/processes` | All execution flows |
| `gitnexus://repo/Aether/process/{name}` | Step-by-step execution trace |

## CLI

| Task | Read this skill file |
| --- | --- |
| Understand architecture / "How does X work?" | `.claude/skills/gitnexus-exploring/SKILL.md` |
| Blast radius / "What breaks if I change X?" | `.claude/skills/gitnexus-impact-analysis/SKILL.md` |
| Trace bugs / "Why is X failing?" | `.claude/skills/gitnexus-debugging/SKILL.md` |
| Rename / extract / split / refactor | `.claude/skills/gitnexus-refactoring/SKILL.md` |
| Tools, resources, schema reference | `.claude/skills/gitnexus-guide/SKILL.md` |
| Index, status, clean, wiki CLI commands | `.claude/skills/gitnexus-cli/SKILL.md` |

<!-- gitnexus:end -->

# Aether — Project Map, Build & Release Workflow

Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for module boundaries/rules and [style.md](style.md) for UI/UX guidelines before larger changes.

## Key Paths

| Area | Path |
| --- | --- |
| Protocol, settings, IPC | `crates/aether-proto/src/` |
| STUN, UPnP, ICE, UDP hole punch, Supabase signaling | `crates/aether-nat/src/` (`stun.rs`, `lib.rs`, `upnp.rs`, `signaling_client.rs`) |
| Shared client connect, handshake, `StreamSession` | `crates/aether-client-core/src/` (`connect.rs`, `lib.rs`, `session.rs`) |
| Windows host runtime, signaling, capture/session | `crates/aether-host/src/` (`runtime.rs`, `signaling.rs`, `session.rs`) |
| Windows FFI (DXGI, NVENC, VDD, WASAPI, Input) | `crates/aether-win-native/` |
| Windows client window | `crates/aether-client/src/` |
| Android JNI bridge | `crates/aether-android-jni/src/` (`session.rs`, `signaling.rs`) |
| Windows desktop app (Tauri v2 + React) | `apps/aether-windows/` |
| Android app (Kotlin/Compose) | `apps/aether-android/` |
| Custom installer stub | `crates/aether-setup/` |
| NAT lab scripts | `deploy/nat-lab/` |
| Quality check & pack scripts | `scripts/check.ps1`, `scripts/build-setup.ps1` |

## Release Outputs (Where Builds Go)

- **Windows installer (primary release output):** `target/release/bundle/Aether-Setup.exe`
  - Built by `scripts/build-setup.ps1` (packs `aether-windows.exe`, `resources/*.ps1`, and optional `aether-host.exe`/`aether-client.exe` when `-IncludeCli` is passed).
  - Note: `target/release/bundle/msi/` and `target/release/bundle/nsis/` hold older Tauri bundles; the canonical installer is `target/release/bundle/Aether-Setup.exe`.
- **Windows raw release binaries:** `target/release/` (`aether-windows.exe`, `aether-host.exe`, `aether-client.exe`, `aether-setup.exe`).
- **Android release APK:** `apps/aether-android/app/build/outputs/apk/release/app-release.apk` (installed via `install-android-apk.bat`).

## Standard Commands (Windows PowerShell 5.1)

- **Quality gate (after edits):**
  `powershell -ExecutionPolicy Bypass -File .\scripts\check.ps1`
  (runs `cargo fmt --all -- --check`, `cargo clippy --workspace --offline --all-targets -- -D warnings`, `cargo test --workspace --offline`, `npm.cmd --prefix apps/aether-windows run build`, and `node .gitnexus/run.cjs detect-changes --scope all --repo .`).
- **Build Windows release installer into `target/release/bundle/Aether-Setup.exe`:**
  `powershell -ExecutionPolicy Bypass -File .\scripts\build-setup.ps1 -IncludeCli`
  (whenever Rust/frontend changes affect Windows Host or Client, rebuild this installer if the user asks for release/testing).
- **Build Host/Client CLI binaries only:**
  `cargo build --release --offline -p aether-host -p aether-client`
- **Build Android release APK (JNI + Gradle):**
  `$env:ANDROID_NDK_HOME = "$env:LOCALAPPDATA\Android\Sdk\ndk\27.3.13750724"; cargo ndk -t arm64-v8a -o apps\aether-android\app\src\main\jniLibs build --release --offline -p aether-android-jni; Push-Location apps\aether-android; .\gradlew.bat assembleRelease --offline; Pop-Location`
  (then run `.\install-android-apk.bat` to install via ADB).
- **Refresh GitNexus index (when behind):**
  `node .gitnexus/run.cjs analyze --index-only`

## Workflow Rules

- Signaling default is Supabase (`https://bwfoyyxgiqpsdjkfniml.supabase.co`), not legacy `*.run.app`.
- STUN default is `stun.l.google.com:19302` (+ Cloudflare secondary); keep DNS cached and `delta` ordered by STUN request send index (not arrival order).
- Do **not** add `.unwrap()`/`.expect()` outside `#[cfg(test)]` or new `#[allow(...)]` without a clear comment.
- Do **not** use `&&` / `||` chaining in PowerShell 5.1 commands; use `;` and check `$LASTEXITCODE`.
- Always report exact `[PERF]` log lines when tuning connection/hole-punching latency.
- Note known pre-existing clippy errors if running workspace clippy without fixing them: `crates/aether-win-native/src/lib.rs` (`new_scaled` `too_many_arguments`) and `crates/aether-host/src/session.rs` (`buf` unused, `chunks_exact(2)`).

