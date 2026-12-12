[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [ValidateScript({ Test-Path -LiteralPath $_ -PathType Leaf })]
    [string] $Artifact,

    [Parameter(Mandatory = $true)]
    [ValidateScript({ Test-Path -LiteralPath $_ -PathType Leaf })]
    [string] $Checksums,

    [string] $Prefix = (Join-Path $env:LOCALAPPDATA "Programs\CodexPilot"),
    [switch] $NoService
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Fail([string] $Message) {
    throw "install: $Message"
}

$taskName = "CodexPilot"

function Install-UserTask([string] $Executable, [string] $WorkingDirectory) {
    $action = New-ScheduledTaskAction -Execute $Executable -Argument "serve" -WorkingDirectory $WorkingDirectory
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME
    $principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive -RunLevel Limited
    Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Principal $principal -Description "CodexPilot user-level service" -Force | Out-Null
    Start-ScheduledTask -TaskName $taskName
}

function Remove-UserTask {
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
}

$artifactPath = (Resolve-Path -LiteralPath $Artifact).Path
$checksumPath = (Resolve-Path -LiteralPath $Checksums).Path
$artifactName = [IO.Path]::GetFileName($artifactPath)
if ($artifactName -notmatch '\.zip$') {
    Fail "Windows artifacts must be ZIP archives; refusing to run an unknown extractor"
}
$architecture = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64' -or $env:PROCESSOR_ARCHITEW6432 -eq 'ARM64') { 'Arm64' } elseif ($env:PROCESSOR_ARCHITECTURE -eq 'AMD64' -or $env:PROCESSOR_ARCHITEW6432 -eq 'AMD64') { 'X64' } else { $env:PROCESSOR_ARCHITECTURE }
if ($artifactName -match 'windows-(x86_64|arm64)') {
    $expectedArchitecture = if ($architecture -eq 'X64') { 'x86_64' } elseif ($architecture -eq 'Arm64') { 'arm64' } else { '' }
    if ($expectedArchitecture -eq '' -or $Matches[1] -ne $expectedArchitecture) {
        Fail "artifact architecture does not match this Windows host ($architecture)"
    }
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
$expectedHash = ([string]$expected).ToLowerInvariant()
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
    if (-not $NoService) {
        Stop-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
    }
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
    if (-not $NoService) {
        Install-UserTask -Executable (Join-Path $root "codexpilot.exe") -WorkingDirectory $root
    }
    Write-Output "Installed CodexPilot from verified artifact at $root"
    if ($NoService) {
        Write-Output "Service registration skipped (--NoService)."
    } else {
        Write-Output "Registered and started per-user Scheduled Task '$taskName'."
    }
}
catch {
    if (-not $NoService) { Remove-UserTask }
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
