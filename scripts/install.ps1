[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidateScript({ Test-Path -LiteralPath $_ -PathType Leaf })]
    [string] $Artifact,

    [Parameter(Mandatory = $true)]
    [ValidateScript({ Test-Path -LiteralPath $_ -PathType Leaf })]
    [string] $Checksums,

    [string] $Prefix = (Join-Path $env:LOCALAPPDATA "CodexPilot"),
    [switch] $NoService
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Fail([string] $Message) {
    throw "install: $Message"
}

$artifactPath = (Resolve-Path -LiteralPath $Artifact).Path
$checksumPath = (Resolve-Path -LiteralPath $Checksums).Path
$artifactName = [IO.Path]::GetFileName($artifactPath)
if ($artifactName -notmatch '\.zip$') {
    Fail "Windows artifacts must be ZIP archives; refusing to run an unknown extractor"
}

$expected = Get-Content -LiteralPath $checksumPath | ForEach-Object {
    $fields = $_ -split '\s+', 2
    if ($fields.Count -eq 2 -and $fields[0] -match '^[0-9a-fA-F]{64}$' -and $fields[1].TrimStart('*') -eq $artifactName) {
        $fields[0]
    }
}
if ($null -eq $expected -or @($expected).Count -ne 1) {
    Fail "checksum manifest does not contain $artifactName"
}
$expectedHash = ([string]$expected[0]).ToLowerInvariant()
$actualHash = (Get-FileHash -LiteralPath $artifactPath -Algorithm SHA256).Hash.ToLowerInvariant()
if ($actualHash -ne $expectedHash) {
    Fail "checksum mismatch; refusing installation"
}

$root = [IO.Path]::GetFullPath($Prefix)
$parent = Split-Path -Parent $root
$stage = Join-Path $parent ("CodexPilot.stage." + [guid]::NewGuid().ToString("N"))
$backup = Join-Path $parent "CodexPilot.rollback"
New-Item -ItemType Directory -Force -Path $parent | Out-Null
try {
    Expand-Archive -LiteralPath $artifactPath -DestinationPath $stage -Force
    $binary = Get-ChildItem -LiteralPath $stage -Filter "codexpilot.exe" -File -Recurse | Select-Object -First 1
    if ($null -eq $binary) {
        Fail "archive does not contain codexpilot.exe"
    }
    $candidate = $binary.Directory.FullName
    if (Test-Path -LiteralPath $backup) {
        Fail "stale rollback directory exists: $backup"
    }
    if (Test-Path -LiteralPath $root) {
        Move-Item -LiteralPath $root -Destination $backup
    }
    Move-Item -LiteralPath $candidate -Destination $root
    if (Test-Path -LiteralPath $backup) {
        Remove-Item -LiteralPath $backup -Recurse -Force
    }
    Write-Output "Installed CodexPilot from verified artifact at $root"
    if ($NoService) {
        Write-Output "Service registration skipped (--NoService)."
    } else {
        Write-Warning "No Windows service is registered automatically. Start the user-owned binary explicitly after reviewing its configuration."
    }
}
catch {
    if ((Test-Path -LiteralPath $root) -and -not (Test-Path -LiteralPath $backup)) {
        Remove-Item -LiteralPath $root -Recurse -Force
    }
    if (Test-Path -LiteralPath $backup) {
        Move-Item -LiteralPath $backup -Destination $root
    }
    throw
}
finally {
    if (Test-Path -LiteralPath $stage) {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
}
