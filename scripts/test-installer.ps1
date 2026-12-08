[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$testRoot = Join-Path ([IO.Path]::GetTempPath()) ("codexpilot-installer." + [guid]::NewGuid().ToString("N"))
$artifactRoot = Join-Path $testRoot "artifact"
$payloadRoot = Join-Path $artifactRoot "codexpilot-test"
$archive = Join-Path $testRoot "codexpilot-test.zip"
$checksums = Join-Path $testRoot "SHA256SUMS"
$prefix = Join-Path $testRoot "install"
$installer = Join-Path $PSScriptRoot "install.ps1"

try {
    New-Item -ItemType Directory -Force -Path $payloadRoot | Out-Null
    Set-Content -LiteralPath (Join-Path $payloadRoot "codexpilot.exe") -Value "fixture" -NoNewline
    Set-Content -LiteralPath (Join-Path $payloadRoot "VERSION") -Value "fixture" -NoNewline
    Compress-Archive -LiteralPath $payloadRoot -DestinationPath $archive
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    Set-Content -LiteralPath $checksums -Value "$hash  $(Split-Path -Leaf $archive)"

    & $installer -Artifact $archive -Checksums $checksums -Prefix $prefix -NoService
    $installed = Join-Path $prefix "codexpilot.exe"
    if (-not (Test-Path -LiteralPath $installed -PathType Leaf)) {
        throw "fixture binary was not installed"
    }
    if ((Get-Content -LiteralPath $installed -Raw) -ne "fixture") {
        throw "installed fixture content differs"
    }

    & $installer -Artifact $archive -Checksums $checksums -Prefix $prefix -NoService
    if (-not (Test-Path -LiteralPath $installed -PathType Leaf)) {
        throw "repeat install removed the installed binary"
    }

    $badChecksums = Join-Path $testRoot "bad-SHA256SUMS"
    Set-Content -LiteralPath $badChecksums -Value ((("0" * 64) -join "") + "  " + (Split-Path -Leaf $archive))
    $rejected = $false
    try {
        & $installer -Artifact $archive -Checksums $badChecksums -Prefix (Join-Path $testRoot "bad") -NoService
    } catch {
        $rejected = $true
    }
    if (-not $rejected) {
        throw "invalid checksum was accepted"
    }

    $rollback = Join-Path $testRoot "CodexPilot.rollback"
    New-Item -ItemType Directory -Force -Path $rollback | Out-Null
    $blocked = $false
    try {
        & $installer -Artifact $archive -Checksums $checksums -Prefix $prefix -NoService
    } catch {
        $blocked = $true
    }
    if (-not $blocked -or -not (Test-Path -LiteralPath $installed -PathType Leaf)) {
        throw "stale rollback guard did not preserve the current install"
    }

    Write-Output "PowerShell installer fixture, repeat, checksum rejection and rollback guard passed"
} finally {
    if (Test-Path -LiteralPath $testRoot) {
        Remove-Item -LiteralPath $testRoot -Recurse -Force
    }
}
