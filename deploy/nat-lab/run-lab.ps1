param(
    [switch]$Rebuild
)

$ErrorActionPreference = "Stop"
$composeFile = Join-Path $PSScriptRoot "docker-compose.yml"

Write-Host "=== Aether Symmetric NAT Lab ===" -ForegroundColor Cyan

if ($Rebuild) {
    docker compose -f $composeFile build
} else {
    docker compose -f $composeFile build
}

Write-Host "`n[1/3] Starting WAN (Signaling + STUN2), NAT routers, and Host behind Symmetric NAT..." -ForegroundColor Yellow
docker compose -f $composeFile up -d signaling stun2 nat-sym nat-cone host-sym
Start-Sleep -Seconds 3

Write-Host "`n[2/3] Scenario A: Cone NAT Client <-> Symmetric Random NAT Host (iptables --random-fully)..." -ForegroundColor Green
docker compose -f $composeFile run --rm client-cone
$coneExit = $LASTEXITCODE

Write-Host "`n[3/3] Scenario B: Symmetric NAT Client <-> Symmetric Random NAT Host..." -ForegroundColor Green
docker compose -f $composeFile run --rm client-sym2
$symExit = $LASTEXITCODE

Write-Host "`n=== Host NAT Log ===" -ForegroundColor Cyan
docker compose -f $composeFile logs --tail=25 host-sym

Write-Host "`n=== Summary ===" -ForegroundColor Cyan
Write-Host "Scenario A (Cone <-> Symmetric Random): exit=$coneExit"
Write-Host "Scenario B (Symmetric <-> Symmetric):   exit=$symExit"
