[CmdletBinding()]
param(
    [switch]$SkipFmt,
    [switch]$SkipClippy,
    [switch]$SkipTest,
    [switch]$SkipFrontend,
    [switch]$SkipGitNexus
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root

try {
    if (-not $SkipFmt) {
        Write-Host "==> cargo fmt --all -- --check" -ForegroundColor Cyan
        cargo fmt --all -- --check
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if (-not $SkipClippy) {
        Write-Host "==> cargo clippy --workspace --offline --all-targets -- -D warnings" -ForegroundColor Cyan
        cargo clippy --workspace --offline --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if (-not $SkipTest) {
        Write-Host "==> cargo test --workspace --offline" -ForegroundColor Cyan
        cargo test --workspace --offline
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if (-not $SkipFrontend) {
        Write-Host "==> npm.cmd --prefix apps/aether-windows run build" -ForegroundColor Cyan
        npm.cmd --prefix apps/aether-windows run build
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if (-not $SkipGitNexus) {
        Write-Host "==> gitnexus detect-changes --scope all" -ForegroundColor Cyan
        node .gitnexus/run.cjs detect-changes --scope all --repo .
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    Write-Host "==> All checks passed!" -ForegroundColor Green
} finally {
    Pop-Location
}
