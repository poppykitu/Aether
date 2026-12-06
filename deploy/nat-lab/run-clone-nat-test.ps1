$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
$sigExe = Join-Path $root "target\debug\aether-signaling.exe"
$probeExe = Join-Path $root "target\debug\examples\nat_probe.exe"

# Detect primary LAN IPv4 so both local peers and emulator-5554 can route directly
$lanIp = (Get-NetIPAddress -AddressFamily IPv4 | Where-Object {
    $_.InterfaceAlias -notmatch "Loopback|vEthernet" -and $_.IPAddress -notmatch "^169\.254\." -and $_.IPAddress -ne "127.0.0.1"
} | Select-Object -First 1 -ExpandProperty IPAddress)
if (-not $lanIp) { $lanIp = "127.0.0.1" }

Write-Host "Using IP: $lanIp | Signaling: 18443 | STUN1: 13478 | STUN2: 13479" -ForegroundColor Cyan

$env:AETHER_DEV_MODE = "1"
$env:AETHER_SIGNAL_ADDR = "0.0.0.0:18443"
$env:AETHER_STUN_ADDR = "0.0.0.0:13478"
$env:AETHER_SECONDARY_STUN = "${lanIp}:13479"

$sigProc = Start-Process -FilePath $sigExe -PassThru -WindowStyle Hidden
$stun2Proc = Start-Process -FilePath $probeExe -ArgumentList "stun", "0.0.0.0:13479" -PassThru -WindowStyle Hidden
Start-Sleep -Seconds 1

try {
    foreach ($mode in @("symmetric_seq", "symmetric_random")) {
        Write-Host "`n--- Testing Clone-NAT mode: $mode ---" -ForegroundColor Yellow
        $hostOut = Join-Path $env:TEMP "aether_host_$mode.log"
        $hostErr = Join-Path $env:TEMP "aether_host_$mode.err"
        $hostProc = Start-Process -FilePath $probeExe `
            -ArgumentList "clone-host", "ws://${lanIp}:18443/ws", "${lanIp}:13478", "${lanIp}:13479", "aether-clone-host", $mode, "41000", "4", $lanIp `
            -RedirectStandardOutput $hostOut -RedirectStandardError $hostErr -PassThru -WindowStyle Hidden
        Start-Sleep -Seconds 1

        & $probeExe client "ws://${lanIp}:18443/ws" "${lanIp}:13478" "aether-clone-host"
        $clientExit = $LASTEXITCODE

        Start-Sleep -Milliseconds 300
        if (-not $hostProc.HasExited) { Stop-Process -Id $hostProc.Id -Force }
        Write-Host "[HOST LOG ($mode)]:" -ForegroundColor DarkGray
        if (Test-Path $hostOut) { Get-Content $hostOut }
        Write-Host "Client exit=$clientExit" -ForegroundColor $(if ($clientExit -eq 0) { "Green" } else { "Red" })
    }
} finally {
    if ($sigProc -and -not $sigProc.HasExited) { Stop-Process -Id $sigProc.Id -Force }
    if ($stun2Proc -and -not $stun2Proc.HasExited) { Stop-Process -Id $stun2Proc.Id -Force }
}
