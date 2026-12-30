param(
    [ValidateSet("Status", "OpenDownload")]
    [string]$Action = "Status"
)

$ErrorActionPreference = "Stop"

if ($Action -eq "OpenDownload") {
    Start-Process "https://vb-audio.com/Cable/"
    exit 0
}

$endpoints = Get-PnpDevice -Class AudioEndpoint -Status OK -ErrorAction SilentlyContinue |
    Select-Object -ExpandProperty FriendlyName

$vbcableRender = $endpoints | Where-Object { $_ -match "CABLE Input|VB-Audio" } | Select-Object -First 1
$vbcableCapture = $endpoints | Where-Object { $_ -match "CABLE Output" } | Select-Object -First 1
$virtualCables = @($endpoints | Where-Object {
    $_ -match "CABLE Input|VB-Audio|Virtual Audio Cable|Virtual Speakers for AudioRelay|Virtual Audio Driver"
})

$result = [ordered]@{
    vbcable_installed = [bool]($vbcableRender -or $vbcableCapture)
    render_endpoint   = if ($vbcableRender) { $vbcableRender } else { "" }
    capture_endpoint  = if ($vbcableCapture) { $vbcableCapture } else { "" }
    active_cables     = $virtualCables
    download_url      = "https://vb-audio.com/Cable/"
}

$result | ConvertTo-Json -Depth 4
