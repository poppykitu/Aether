param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("Install", "Uninstall", "Status")]
    [string]$Action,

    [switch]$Silent,
    [switch]$Elevated
)

$ErrorActionPreference = "Stop"

$DriverRoot = Join-Path $env:ProgramData "Aether\drivers\vmulti"
$ZipPath = Join-Path $env:TEMP "Aether_VMulti_Driver.zip"
$VMultiHwIds = @("pentablet\hid", "djpnewton\vmulti")
$VMultiVidPid = "VID_00FF&PID_BACC"
$VMultiReleaseApi = "https://api.github.com/repos/X9VoiD/vmulti-bin/releases/latest"

function Write-Info([string]$msg) {
    if (-not $Silent) { Write-Host "[Aether VMulti] $msg" -ForegroundColor Cyan }
}

function Write-WarnMsg([string]$msg) {
    if (-not $Silent) { Write-Host "[Aether VMulti] $msg" -ForegroundColor Yellow }
}

function Test-IsAdmin {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($identity)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Ensure-AdminOnce {
    if (Test-IsAdmin) {
        return $true
    }
    if ($Elevated) {
        Write-WarnMsg "Không thể lấy quyền Administrator. Dừng để tránh lặp UAC."
        exit 5
    }
    Write-Info "Đang yêu cầu quyền Administrator (1 lần duy nhất)..."
    $argList = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File", "`"$PSCommandPath`"", "-Action", $Action, "-Elevated")
    if ($Silent) { $argList += "-Silent" }
    $proc = Start-Process -FilePath "powershell.exe" -ArgumentList $argList -Verb RunAs -Wait -PassThru
    exit $proc.ExitCode
}

function Get-VMultiDevices {
    try {
        Get-PnpDevice -PresentOnly:$false -ErrorAction SilentlyContinue | Where-Object {
            $_.InstanceId -like "*$VMultiVidPid*" -or
            $_.FriendlyName -like "*vmulti*" -or
            $_.FriendlyName -like "*Pentablet HID*" -or
            ($_.HardwareID -and ($_.HardwareID | Where-Object { $VMultiHwIds -contains $_ }))
        }
    } catch {
        @()
    }
}

function Get-BluetoothKeyboards {
    try {
        Get-PnpDevice -Class Keyboard -PresentOnly -ErrorAction SilentlyContinue | Where-Object {
            $_.InstanceId -like "BTHENUM*" -or $_.InstanceId -like "BTHLE*"
        }
    } catch {
        @()
    }
}

function Get-VMultiOemInfNames {
    $infs = @()
    $raw = & pnputil.exe /enum-drivers 2>$null
    $currentOem = $null
    foreach ($line in $raw) {
        if ($line -match "^\s*Published Name\s*:\s*(oem\d+\.inf)") {
            $currentOem = $Matches[1]
        } elseif ($currentOem -and $line -match "Original Name\s*:\s*vmulti\.inf") {
            $infs += $currentOem
            $currentOem = $null
        } elseif ($line -match "^\s*$") {
            $currentOem = $null
        }
    }
    return ($infs | Select-Object -Unique)
}

function Get-InstallHwId([string]$infPath) {
    $content = Get-Content -Path $infPath -Raw -ErrorAction SilentlyContinue
    if ($content -match "pentablet\\hid") { return "pentablet\hid" }
    if ($content -match "djpnewton\\vmulti") { return "djpnewton\vmulti" }
    return "pentablet\hid"
}

function Show-Status {
    $devs = @(Get-VMultiDevices)
    $btKb = @(Get-BluetoothKeyboards)
    $oems = @(Get-VMultiOemInfNames)

    Write-Host "VMulti devices found: $($devs.Count)"
    foreach ($d in $devs) {
        Write-Host "  - [$($d.Status)] $($d.FriendlyName) ($($d.InstanceId))"
    }
    Write-Host "VMulti OEM INF packages: $($oems -join ', ')"
    if ($btKb.Count -gt 0) {
        Write-Host "Bluetooth keyboards active: $($btKb.Count) (safe - Aether only sends mouse/touch via VMulti, never keyboard)"
    } else {
        Write-Host "Bluetooth keyboards active: 0"
    }
}

function Install-VMulti {
    [void](Ensure-AdminOnce)

    # Clean up any leftover getadmin.vbs from old batch-based runs
    $oldVbs = Join-Path $env:TEMP "getadmin.vbs"
    if (Test-Path $oldVbs) {
        Remove-Item -Path $oldVbs -Force -ErrorAction SilentlyContinue
    }

    $btKb = @(Get-BluetoothKeyboards)
    if ($btKb.Count -gt 0) {
        Write-Info "Phát hiện $($btKb.Count) bàn phím Bluetooth đang hoạt động. Aether chỉ gửi chuột và cảm ứng qua VMulti (bàn phím vẫn đi riêng), đảm bảo không xung đột."
    }

    $existing = @(Get-VMultiDevices | Where-Object { $_.Status -eq "OK" })
    if ($existing.Count -gt 0) {
        Write-Info "Driver ảo VMulti đã được cài đặt và đang hoạt động sẵn."
        return
    }

    New-Item -ItemType Directory -Path $DriverRoot -Force | Out-Null

    # Use local bundled folder next to script or already extracted DriverRoot if present
    $localDir = Join-Path $PSScriptRoot "vmulti"
    if (Test-Path (Join-Path $localDir "vmulti.inf")) {
        Write-Info "Đang sao chép driver VMulti từ gói cục bộ..."
        Copy-Item -Path (Join-Path $localDir "*") -Destination $DriverRoot -Recurse -Force
    } elseif (-not (Test-Path (Join-Path $DriverRoot "vmulti.inf"))) {
        Write-Info "Đang tải driver ảo VMulti từ GitHub (X9VoiD/vmulti-bin)..."
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        $release = Invoke-RestMethod -Uri $VMultiReleaseApi -Headers @{ "User-Agent" = "Aether-Installer" } -TimeoutSec 20
        $asset = $release.assets | Where-Object { $_.name -like "*.zip" } | Select-Object -First 1
        if (-not $asset) {
            throw "Không tìm thấy gói ZIP trong bản phát hành mới nhất của X9VoiD/vmulti-bin."
        }
        Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $ZipPath -TimeoutSec 60
        Expand-Archive -Path $ZipPath -DestinationPath $DriverRoot -Force
        Remove-Item -Path $ZipPath -Force -ErrorAction SilentlyContinue
    }

    $devcon = Get-ChildItem -Path $DriverRoot -Recurse -Filter "devcon.exe" | Select-Object -First 1
    $inf = Get-ChildItem -Path $DriverRoot -Recurse -Filter "vmulti.inf" | Select-Object -First 1

    if (-not $inf) {
        throw "Không tìm thấy vmulti.inf trong gói driver."
    }

    # IMPORTANT: Never run install_hiddriver.bat — it uses legacy cacls.exe + getadmin.vbs
    # which triggers an infinite CMD/UAC loop on Windows 11.
    $hwId = Get-InstallHwId $inf.FullName
    if ($devcon) {
        Write-Info "Đang cài đặt trực tiếp bằng devcon.exe ($hwId)..."
        Push-Location $inf.DirectoryName
        try {
            & $devcon.FullName /r install $inf.Name $hwId 2>&1 | Out-Host
        } finally {
            Pop-Location
        }
    } else {
        Write-Info "Đang cài đặt INF bằng pnputil..."
        & pnputil.exe /add-driver $inf.FullName /install 2>&1 | Out-Host
    }

    $after = @(Get-VMultiDevices | Where-Object { $_.Status -eq "OK" })
    if ($after.Count -gt 0) {
        Write-Info "Cài đặt driver ảo VMulti thành công!"
    } else {
        Write-WarnMsg "Driver đã được thêm nhưng chưa kích hoạt (thường gặp trên Windows 11 mới chưa bật Test Signing). Bạn có thể tham khảo https://github.com/xaviersykora/vmulti-win11."
    }
}

function Uninstall-VMulti {
    [void](Ensure-AdminOnce)

    Write-Info "Đang gỡ đúng driver ảo VMulti (không ảnh hưởng bàn phím/chuột thật hay Bluetooth)..."

    $devcon = Get-ChildItem -Path $DriverRoot -Recurse -Filter "devcon.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($devcon) {
        foreach ($hwId in $VMultiHwIds) {
            & $devcon.FullName remove $hwId 2>&1 | Out-Host
        }
    }

    # Remove only devices matching VMulti HWID / VID_00FF&PID_BACC
    $devs = @(Get-VMultiDevices)
    foreach ($d in $devs) {
        Write-Info "Đang gỡ thiết bị: $($d.FriendlyName) ($($d.InstanceId))"
        & pnputil.exe /remove-device "$($d.InstanceId)" 2>&1 | Out-Host
    }

    # Remove only OEM INF packages whose original name is vmulti.inf
    $oems = @(Get-VMultiOemInfNames)
    foreach ($oem in $oems) {
        Write-Info "Đang xóa gói driver: $oem (vmulti.inf)"
        & pnputil.exe /delete-driver $oem /uninstall /force 2>&1 | Out-Host
    }

    if (Test-Path $DriverRoot) {
        Remove-Item -Path $DriverRoot -Recurse -Force -ErrorAction SilentlyContinue
    }

    Write-Info "Hoàn tất gỡ driver ảo VMulti."
}

switch ($Action) {
    "Install"   { Install-VMulti }
    "Uninstall" { Uninstall-VMulti }
    "Status"    { Show-Status }
}
