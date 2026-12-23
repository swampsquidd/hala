# Builds release\HalaBrowser-0.1.0-alpha and its zip from alpha-bundle\ and the engine folder. Windows PowerShell 5.1.
[CmdletBinding()]
param(
    [string]$EngineSource,
    [string]$BundleSource,
    [string]$StagingDir,
    [string]$OutputZip,
    [switch]$IncludeFetchedHosts,
    [switch]$Force
)
$ErrorActionPreference = 'Stop'
trap { [Console]::Error.WriteLine("Package-Alpha: $($_.Exception.Message)"); exit 1 }

$repoRoot = Split-Path $PSScriptRoot -Parent
$releaseRoot = [IO.Path]::GetFullPath((Join-Path $repoRoot 'release')) + '\'

function Get-FullPath([string]$Path) { [IO.Path]::GetFullPath($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Path)).TrimEnd('\') }

function Copy-Tree([string]$From, [string]$To, [scriptblock]$Skip) {
    foreach ($file in Get-ChildItem -LiteralPath $From -Recurse -File -Force) {
        $relative = $file.FullName.Substring($From.Length + 1)
        if (& $Skip $relative $file) { continue }
        $target = Join-Path $To $relative
        [void][IO.Directory]::CreateDirectory((Split-Path $target -Parent))
        Copy-Item -LiteralPath $file.FullName -Destination $target
        $file
    }
}

function Assert-Exit([string]$What) { if ($LASTEXITCODE -ne 0) { throw "$What failed (exit code $LASTEXITCODE)." }; "OK: $What" }

if (-not $EngineSource) {
    $EngineSource = @('dist\HalaBrowser\engine', 'HalaBrowser\dist\HalaBrowser\engine') | ForEach-Object { Join-Path $repoRoot $_ } |
        Where-Object { Test-Path -LiteralPath (Join-Path $_ 'HalaEngine.exe') } | Select-Object -First 1
    if (-not $EngineSource) { throw 'Engine folder not found. Pass -EngineSource.' }
}
if (-not $BundleSource) { $BundleSource = Join-Path $repoRoot 'alpha-bundle' }
if (-not $StagingDir) { $StagingDir = Join-Path $repoRoot 'release\HalaBrowser-0.1.0-alpha' }
if (-not $OutputZip) { $OutputZip = Join-Path $repoRoot 'release\HalaBrowser-0.1.0-alpha-win64.zip' }
$EngineSource = Get-FullPath $EngineSource; $BundleSource = Get-FullPath $BundleSource
$StagingDir = Get-FullPath $StagingDir; $OutputZip = Get-FullPath $OutputZip

if (-not (Test-Path -LiteralPath (Join-Path $EngineSource 'HalaEngine.exe') -PathType Leaf)) { throw 'HalaEngine.exe is missing from the engine source.' }
if (-not (Test-Path -LiteralPath (Join-Path $BundleSource 'Start-HalaBrowser.ps1') -PathType Leaf)) { throw 'The alpha-bundle source is missing.' }
if (-not "$StagingDir\".StartsWith($releaseRoot, [StringComparison]::OrdinalIgnoreCase) -or "$StagingDir\" -eq $releaseRoot) { throw 'StagingDir must be a folder inside release\.' }
foreach ($source in $EngineSource, $BundleSource) { if ("$source\".StartsWith("$StagingDir\", [StringComparison]::OrdinalIgnoreCase)) { throw 'A source folder must not be inside StagingDir.' } }
if ([IO.Path]::GetExtension($OutputZip) -ne '.zip' -or $OutputZip.StartsWith("$StagingDir\", [StringComparison]::OrdinalIgnoreCase)) { throw 'OutputZip must be a .zip file outside StagingDir.' }
if (-not $Force -and ((Test-Path -LiteralPath $StagingDir) -or (Test-Path -LiteralPath $OutputZip))) { throw 'Output already exists. Use -Force to rebuild it.' }
$docs = 'README.md', 'ROADMAP.md', 'MOONSHOTS.md', 'FLOOR_PROOF.md', 'THIRD_PARTY_NOTICES.md'
foreach ($doc in $docs) { if (-not (Test-Path -LiteralPath (Join-Path $repoRoot $doc))) { throw "$doc is missing." } }

if (Test-Path -LiteralPath $StagingDir) {
    if ((Get-Item -LiteralPath $StagingDir -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'StagingDir is a link; refusing to clear it.' }
    Remove-Item -LiteralPath $StagingDir -Recurse -Force
}
[void][IO.Directory]::CreateDirectory($StagingDir)

$hostsIncluded = $IncludeFetchedHosts -and (Test-Path -LiteralPath (Join-Path $BundleSource 'shield\hosts.txt'))
$null = Copy-Tree $BundleSource $StagingDir {
    param($relative)
    $relative -match '^(runtime|engine)\\' -or $relative -like 'shield\*.tmp' -or ($relative -eq 'shield\hosts.txt' -and -not $hostsIncluded)
}
if ($hostsIncluded) { Write-Warning 'shield\hosts.txt is included. Its upstream lists carry their own licenses: see THIRD_PARTY_NOTICES.md.' }
elseif ($IncludeFetchedHosts) { Write-Warning 'shield\hosts.txt was not found, so no block list is included. Run alpha-bundle\shield\Fetch-Hosts.ps1 first.' }

$excluded = New-Object Collections.Generic.List[object]
$copied = @(Copy-Tree $EngineSource (Join-Path $StagingDir 'engine') {
        param($relative, $file)
        $skip = '.pdb', '.lib', '.exp', '.tmp', '.log' -contains $file.Extension
        if ($skip) { $excluded.Add([pscustomobject]@{ path = $relative; bytes = $file.Length }) }
        $skip
    })
foreach ($item in $excluded) { "Excluded: engine\$($item.path) ($($item.bytes) B)" }
"Excluded engine files: $($excluded.Count)"
$engineBytes = [long]($copied | Measure-Object Length -Sum).Sum
"Engine: $($copied.Count) files, $engineBytes B ($([math]::Round($engineBytes / 1MB, 2)) MiB)"

foreach ($doc in $docs) { Copy-Item -LiteralPath (Join-Path $repoRoot $doc) -Destination $StagingDir }
[void][IO.Directory]::CreateDirectory((Join-Path $StagingDir 'tools'))
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'Prove-Floor.ps1') -Destination (Join-Path $StagingDir 'tools')
# The license texts ship next to the engine folder, not inside it.
$licenses = @(Get-ChildItem -LiteralPath (Split-Path $EngineSource -Parent) -File | Where-Object { $_.Name -match '^(LICENSE|THIRD-PARTY)' })
foreach ($file in $licenses) {
    [void][IO.Directory]::CreateDirectory((Join-Path $StagingDir 'licenses'))
    Copy-Item -LiteralPath $file.FullName -Destination (Join-Path $StagingDir 'licenses')
}
if (-not @($licenses | Where-Object { $_.Name -like 'LICENSE*' }).Count) { Write-Warning 'No LICENSE file was found next to the engine. Add the MPL-2.0 text before you publish.' }

$version = & (Join-Path $StagingDir 'engine\HalaEngine.exe') --version
Assert-Exit "HalaEngine.exe --version ($version)"
if ("$version" -notmatch '\b0\.9\.0\b') { throw 'The engine is not Servo 0.9.0.' }
$null = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $StagingDir 'Start-HalaBrowser.ps1') -DryRun
Assert-Exit 'Start-HalaBrowser.ps1 -DryRun'
$null = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $StagingDir 'tools\Prove-Floor.ps1') -DryRun
Assert-Exit 'Prove-Floor.ps1 -DryRun'

if (Test-Path -LiteralPath $OutputZip) { Remove-Item -LiteralPath $OutputZip -Force }
[void][IO.Directory]::CreateDirectory((Split-Path $OutputZip -Parent))
$ProgressPreference = 'SilentlyContinue'
Compress-Archive -LiteralPath $StagingDir -DestinationPath $OutputZip
$zipBytes = (Get-Item -LiteralPath $OutputZip).Length
$status = 'FAIL'
if ($zipBytes -le 10MB) { $status = 'PASS' }
"Zip: $OutputZip"
"Size: $zipBytes B ($([math]::Round($zipBytes / 1MB, 2)) MiB)"
"Moonshot 10.0 MiB: $status, gap $($zipBytes - 10MB) B, $([math]::Round($zipBytes / 10MB, 2))x"
exit 0
