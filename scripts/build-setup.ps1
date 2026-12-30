[CmdletBinding()]
param(
    [switch]$SkipAppBuild,
    [switch]$IncludeCli,
    [string]$Version = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root

try {
    if (-not $Version) {
        $cargoText = Get-Content (Join-Path $root "Cargo.toml") -Raw
        if ($cargoText -match '(?m)^version\s*=\s*"([^"]+)"') {
            $Version = $Matches[1]
        } else {
            $Version = "0.1.0"
        }
    }

    if (-not $SkipAppBuild) {
        Write-Host "==> Building aether-windows (release, bundled frontend)" -ForegroundColor Cyan
        npm.cmd --prefix apps/aether-windows run tauri -- build --no-bundle
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        if ($IncludeCli) {
            Write-Host "==> Building aether-host and aether-client (release)" -ForegroundColor Cyan
            cargo build --release --offline -p aether-host -p aether-client
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        }
    }

    Write-Host "==> Building aether-setup stub (release)" -ForegroundColor Cyan
    cargo build --release --offline -p aether-setup
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $releaseDir = Join-Path $root "target\release"
    $stubExe = Join-Path $releaseDir "aether-setup.exe"
    $winExe = Join-Path $releaseDir "aether-windows.exe"
    $vmultiPs1 = Join-Path $root "apps\aether-windows\src-tauri\resources\manage-vmulti.ps1"
    $vbcablePs1 = Join-Path $root "apps\aether-windows\src-tauri\resources\manage-vbcable.ps1"

    if (-not (Test-Path $winExe)) {
        throw "Missing $winExe. Run without -SkipAppBuild first."
    }

    $staging = Join-Path $root "target\setup-staging"
    if (Test-Path $staging) { Remove-Item -Recurse -Force $staging }
    New-Item -ItemType Directory -Force -Path (Join-Path $staging "resources") | Out-Null

    Copy-Item -Force $winExe (Join-Path $staging "aether-windows.exe")
    Copy-Item -Force $vmultiPs1 (Join-Path $staging "resources\manage-vmulti.ps1")
    Copy-Item -Force $vbcablePs1 (Join-Path $staging "resources\manage-vbcable.ps1")

    $baseBytes = (Get-Item $winExe).Length + (Get-Item $vmultiPs1).Length + (Get-Item $vbcablePs1).Length
    $baseSizeMb = [Math]::Max(1, [int][Math]::Ceiling($baseBytes / 1MB))

    $cliAvailable = $false
    $cliSizeMb = 0
    $cliFiles = @()
    if ($IncludeCli) {
        $hostExe = Join-Path $releaseDir "aether-host.exe"
        $clientExe = Join-Path $releaseDir "aether-client.exe"
        if ((Test-Path $hostExe) -and (Test-Path $clientExe)) {
            Copy-Item -Force $hostExe (Join-Path $staging "aether-host.exe")
            Copy-Item -Force $clientExe (Join-Path $staging "aether-client.exe")
            $cliBytes = (Get-Item $hostExe).Length + (Get-Item $clientExe).Length
            $cliSizeMb = [Math]::Max(1, [int][Math]::Ceiling($cliBytes / 1MB))
            $cliFiles = @("aether-host.exe", "aether-client.exe")
            $cliAvailable = $true
        }
    }

    $manifest = [ordered]@{
        product_name = "Aether"
        version = $Version
        build_date = (Get-Date -Format "yyyy-MM-dd")
        publisher = "Aether Project"
        architecture = "Windows x64 (64-bit)"
        base_size_mb = $baseSizeMb
        core_files = @("aether-windows.exe", "resources/manage-vmulti.ps1", "resources/manage-vbcable.ps1")
        components = @(
            [ordered]@{
                id = "vmulti"
                name = "VMulti Virtual HID Driver"
                description = "Mouse & multi-touch through UAC / Lock Screen (Win 10/11)"
                size_mb = 2
                default_checked = $false
                available = $true
                requires_elevation = $true
                files = @()
            },
            [ordered]@{
                id = "cli"
                name = "CLI tools in PATH"
                description = "Add aether-host & aether-client to PATH"
                size_mb = $cliSizeMb
                default_checked = $false
                available = $cliAvailable
                requires_elevation = $false
                files = $cliFiles
            },
            [ordered]@{
                id = "assoc"
                name = "Protocol handler (aether://)"
                description = "Open pairing and login links in Aether"
                size_mb = 1
                default_checked = $true
                available = $true
                requires_elevation = $false
                files = @()
            },
            [ordered]@{
                id = "shortcut"
                name = "Desktop shortcut"
                description = "Create a shortcut on your Desktop"
                size_mb = 1
                default_checked = $true
                available = $true
                requires_elevation = $false
                files = @()
            }
        )
        release_notes = @(
            "Unified PC-to-PC and Android-to-PC low-latency streaming."
            "Hardened host security with LAN PIN and approval modal."
            "System tray, background hosting, and multi-monitor privacy blanking."
        )
    }

    $manifestPath = Join-Path $staging "manifest.json"
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($manifestPath, ($manifest | ConvertTo-Json -Depth 6), $utf8NoBom)

    $bundleDir = Join-Path $releaseDir "bundle"
    if (-not (Test-Path $bundleDir)) { New-Item -ItemType Directory -Force -Path $bundleDir | Out-Null }
    $outExe = Join-Path $bundleDir "Aether-Setup.exe"
    Write-Host "==> Packing $outExe" -ForegroundColor Cyan
    $packArgs = @(
        "--pack",
        "--stub", "`"$stubExe`"",
        "--source", "`"$staging`"",
        "--manifest", "`"$manifestPath`"",
        "--out", "`"$outExe`""
    )
    $proc = Start-Process -FilePath $stubExe -ArgumentList $packArgs -Wait -PassThru -NoNewWindow
    if ($proc.ExitCode -ne 0) {
        throw "Packing failed with exit code $($proc.ExitCode)"
    }

    Remove-Item -Recurse -Force $staging

    $sizeMb = [Math]::Round((Get-Item $outExe).Length / 1MB, 2)
    $hash = (Get-FileHash -Algorithm SHA256 $outExe).Hash.ToLowerInvariant()
    Write-Host "==> Done! $outExe ($sizeMb MB)" -ForegroundColor Green
    Write-Host "    SHA-256: $hash" -ForegroundColor DarkGray
} finally {
    Pop-Location
}
