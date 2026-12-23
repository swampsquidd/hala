# Starts HalaEngine.exe (stock Servo 0.9.0) from config\hala.config.json. Windows PowerShell 5.1.
#   .\Start-HalaBrowser.ps1 [-Url <address>] [-Profile compat|lean] [-EnginePath <exe>] [-DryRun]
[CmdletBinding()]
param(
    [string]$Url,
    [Alias('Profile')][string]$LaunchProfile,
    [string]$EnginePath,
    [switch]$DryRun
)
$ErrorActionPreference = 'Stop'
trap { [Console]::Error.WriteLine("HalaBrowser: $($_.Exception.Message)"); exit 1 }

$firefoxUserAgent = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:162.0) Gecko/20100101 Firefox/162.0'
$profiles = @{
    compat = @{ experimentalFeatures = $true; firefoxUA = $true; ephemeral = $true; layoutThreads = $null; zealousGc = $false }
    lean   = @{ experimentalFeatures = $false; firefoxUA = $true; ephemeral = $true; layoutThreads = 1; zealousGc = $true }
}
$defaults = @{
    profile = 'compat'; userAgent = $null; adShield = $true; hidePopups = $true; darkMode = $false; borderless = $false
    windowSize = $null; proxyUri = ''; proxyPrefKey = ''; devtools = $null; useUserscripts = $false; startPage = 'assets/newtab.html'
}
$utf8 = New-Object Text.UTF8Encoding $false
$runtimeDir = Join-Path $PSScriptRoot 'runtime'

function Read-JsonObject([string]$Path) {
    $name = Split-Path $Path -Leaf
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { throw "$name is missing." }
    $text = [IO.File]::ReadAllText($Path)
    if ([string]::IsNullOrWhiteSpace($text)) { throw "$name is empty." }
    # ConvertFrom-Json in PS 5.1 accepts some non-JSON, so check what is left outside the strings.
    $outside = $text -replace '"(?:\\.|[^"\\])*"', '""' -replace '\b(?:true|false|null)\b', ''
    if ($outside -match '[^\s{}\[\]:,"0-9eE+.\-]' -or $outside -match ',\s*[}\]]') { throw "$name is not strict JSON (no comments, single quotes, bare words or trailing commas)." }
    try { $value = $text | ConvertFrom-Json } catch { throw "$name is not valid JSON: $($_.Exception.Message)" }
    if (-not $text.TrimStart().StartsWith('{') -or $value -isnot [Management.Automation.PSCustomObject]) { throw "$name must contain a JSON object." }
    $value
}

function Get-Setting([string]$Name) {
    $property = $config.PSObject.Properties[$Name]
    if ($property -and $null -ne $property.Value) { return $property.Value }
    if ($profileDefaults.ContainsKey($Name)) { return $profileDefaults[$Name] }
    $defaults[$Name]
}

function Get-Flag([string]$Name) {
    $value = Get-Setting $Name
    if ($value -isnot [bool]) { throw "config '$Name' must be true or false." }
    $value
}

function Get-Text([string]$Name) {
    $value = Get-Setting $Name
    if ($null -ne $value -and $value -isnot [string]) { throw "config '$Name' must be a string." }
    if ($value -match '[\x00-\x1F\x7F]') { throw "config '$Name' contains control characters." }
    "$value".Trim()
}

function Resolve-Page([string]$Value, [bool]$AllowLocal) {
    $page = $Value.Trim()
    if ($page.StartsWith('-')) { throw 'A page address must not start with "-".' }
    if ($page -match '[\x00-\x1F\x7F]') { throw 'A page address must not contain control characters.' }
    if ($page -eq 'about:blank') { return 'about:blank' }
    $uri = $null
    if ($page -match '^https?://') {
        if (-not [Uri]::TryCreate($page, [UriKind]::Absolute, [ref]$uri) -or -not $uri.Host) { throw "Not a valid web address: $page" }
        return $page
    }
    if ($page -match '^file:///') {
        if (-not [Uri]::TryCreate($page, [UriKind]::Absolute, [ref]$uri) -or -not $uri.IsFile) { throw "Not a valid file address: $page" }
        return $page
    }
    if (-not $AllowLocal) { throw 'Use an address that starts with http://, https:// or file:///, or about:blank.' }
    if ($page -match '^[A-Za-z][A-Za-z0-9+.\-]+:') { throw "startPage uses an unsupported scheme: $page" }
    $root = [IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\') + '\'
    $full = [IO.Path]::GetFullPath([IO.Path]::Combine($root, $page))
    if (-not $full.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { throw 'startPage must stay inside the HalaBrowser folder.' }
    if (-not (Test-Path -LiteralPath $full -PathType Leaf)) { throw "startPage not found: $page" }
    [Uri]::new($full).AbsoluteUri
}

# CommandLineToArgvW quoting: double the backslashes before a quote or before the closing quote.
function Format-WindowsArg([string]$Value) {
    if ($Value -ne '' -and $Value -notmatch '[\s"]') { return $Value }
    $escaped = [regex]::Replace($Value, '(\\*)"', '$1$1\"')
    '"' + [regex]::Replace($escaped, '(\\+)\z', '$1$1') + '"'
}

function Save-Runtime([string]$Name, [string]$Text) {
    $path = Join-Path $runtimeDir $Name
    if (-not $DryRun) {
        [void][IO.Directory]::CreateDirectory($runtimeDir)
        [IO.File]::WriteAllText($path, $Text, $utf8)
    }
    $path
}

# --help describes --user-stylesheet as a space- or comma-separated list, so the path itself must contain neither.
function Get-StylesheetPath([string]$Path) {
    $relative = [Uri]::new($engineDir.TrimEnd('\') + '\').MakeRelativeUri([Uri]::new($Path))
    if (-not $relative.IsAbsoluteUri) { $Path = [Uri]::UnescapeDataString($relative.ToString()).Replace('/', '\') }
    if ($Path -match '[\s,]') { return $null }
    $Path
}

# --- settings
$config = Read-JsonObject (Join-Path $PSScriptRoot 'config\hala.config.json')
$known = @($defaults.Keys) + @($profiles.compat.Keys)
foreach ($property in $config.PSObject.Properties) { if ($known -notcontains $property.Name) { Write-Warning "Unknown config key ignored: $($property.Name)" } }
$profileDefaults = @{}
$profileName = Get-Text 'profile'
if ($PSBoundParameters.ContainsKey('LaunchProfile')) { $profileName = $LaunchProfile }
if (-not $profileName -or -not $profiles.ContainsKey($profileName)) { throw 'profile must be "compat" or "lean".' }
$profileDefaults = $profiles[$profileName]

# --- engine
if ($EnginePath) {
    $candidates = @($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($EnginePath))
} else {
    $repoRoot = Split-Path $PSScriptRoot -Parent
    $candidates = @(
        (Join-Path $PSScriptRoot 'engine\HalaEngine.exe'),
        (Join-Path $repoRoot 'dist\HalaBrowser\engine\HalaEngine.exe'),
        (Join-Path $repoRoot 'HalaBrowser\dist\HalaBrowser\engine\HalaEngine.exe')
    )
}
$engine = $candidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
if (-not $engine) { throw 'HalaEngine.exe not found. Put the engine in the "engine" folder or pass -EnginePath.' }
$engineDir = Split-Path $engine -Parent

# --- arguments
$list = New-Object Collections.Generic.List[string]
if (Get-Flag 'ephemeral') { $list.Add('--temporary-storage') }
if (Get-Flag 'experimentalFeatures') { $list.Add('--enable-experimental-web-platform-features') }

$userAgent = Get-Text 'userAgent'
if (-not $userAgent -and (Get-Flag 'firefoxUA')) { $userAgent = $firefoxUserAgent }
if ($userAgent.StartsWith('-')) { throw "config 'userAgent' must not start with '-'." }
if ($userAgent) { $list.AddRange([string[]]('-u', $userAgent)) }

$layoutThreads = Get-Setting 'layoutThreads'
if ($null -ne $layoutThreads) {
    if ($layoutThreads -isnot [int] -or $layoutThreads -lt 1 -or $layoutThreads -gt 64) { throw "config 'layoutThreads' must be a whole number from 1 to 64, or null." }
    $list.AddRange([string[]]('-y', "$layoutThreads"))
}
if (Get-Flag 'zealousGc') { $list.Add('--zealous-gc') }
if (Get-Flag 'borderless') { $list.Add('-b') }

$windowSize = Get-Text 'windowSize'
if ($windowSize) {
    if ($windowSize -notmatch '^\d{3,5}x\d{3,5}$') { throw "config 'windowSize' must look like 1280x720." }
    $width, $height = $windowSize.Split('x') | ForEach-Object { [int]$_ }
    if ($width -lt 200 -or $width -gt 16384 -or $height -lt 150 -or $height -gt 16384) { throw "config 'windowSize' is out of range (200-16384 x 150-16384)." }
    $list.AddRange([string[]]('--window-size', $windowSize))
}

$proxyUri = Get-Text 'proxyUri'
$proxyPrefKey = Get-Text 'proxyPrefKey'
if ($proxyUri) {
    $uri = $null
    if ($proxyUri -notmatch '^https?://' -or -not [Uri]::TryCreate($proxyUri, [UriKind]::Absolute, [ref]$uri) -or -not $uri.Host) { throw "config 'proxyUri' must be an absolute http:// or https:// address." }
    if ($uri.UserInfo) { throw "config 'proxyUri' must not contain a user name or password: other programs can read the command line." }
}
if ($proxyPrefKey -and $proxyPrefKey -notmatch '^[A-Za-z0-9_.-]+$') { throw "config 'proxyPrefKey' contains invalid characters." }
if ($proxyUri -and $proxyPrefKey) {
    Write-Warning 'Servo 0.9.0 proxy preference keys are unverified. Confirm that traffic really uses the proxy before relying on it.'
    $list.AddRange([string[]]('--pref', "$proxyPrefKey=$proxyUri"))
} elseif ($proxyUri -or $proxyPrefKey) {
    Write-Warning 'Proxy NOT applied: set both proxyUri and proxyPrefKey.'
}

$devtools = Get-Setting 'devtools'
if ($null -ne $devtools -and $devtools -isnot [bool] -and "$devtools".Trim()) {
    $address = "$devtools".Trim()
    if ($address -notmatch '^(?:(\d{1,3}(?:\.\d{1,3}){3}):)?(\d{1,5})$') { throw "config 'devtools' must be a port or IPv4:port." }
    $hostPart = $Matches[1]; $port = [int]$Matches[2]; $ip = $null
    if ($port -lt 1 -or $port -gt 65535) { throw "config 'devtools' port must be 1-65535." }
    if ($hostPart) {
        if (-not [Net.IPAddress]::TryParse($hostPart, [ref]$ip) -or $ip.AddressFamily -ne [Net.Sockets.AddressFamily]::InterNetwork) { throw "config 'devtools' has an invalid IPv4 address." }
        if (-not [Net.IPAddress]::IsLoopback($ip)) { Write-Warning 'devtools will listen beyond this computer. Use 127.0.0.1 unless you need remote access.' }
    }
    $list.AddRange([string[]]('--devtools', $address))
} elseif ($devtools -is [bool] -and $devtools) { throw "config 'devtools' must be a port or IPv4:port, not true." }

if (Get-Flag 'adShield') {
    $rules = New-Object Collections.Generic.List[string]
    if (-not (Test-Path -LiteralPath (Join-Path $PSScriptRoot 'shield\hosts.txt'))) { Write-Warning 'shield\hosts.txt is missing, so only custom rules apply. Run shield\Fetch-Hosts.ps1 to download the block list.' }
    foreach ($name in 'hosts.txt', 'custom-hosts.txt') {
        $file = Join-Path $PSScriptRoot "shield\$name"
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { continue }
        foreach ($line in [IO.File]::ReadLines($file)) {
            $rule = ($line -replace '#.*$', '').Trim()
            if ($rule -match '^\S+\s+\S') { $rules.Add($rule) }
        }
    }
    if ($rules.Count) { $list.AddRange([string[]]('--host-file', (Save-Runtime 'merged-hosts.txt' (($rules -join "`n") + "`n")))) }
}

$sheets = @()
if (Get-Flag 'hidePopups') { $sheets += 'clean.css' }
if (Get-Flag 'darkMode') { $sheets += 'dark.css' }
$css = @(foreach ($name in $sheets + 'custom.css') {
        $file = Join-Path $PSScriptRoot "styles\$name"
        if (Test-Path -LiteralPath $file -PathType Leaf) { [IO.File]::ReadAllText($file) } else { Write-Warning "styles\$name is missing." }
    }) -join "`n"
if (($css -replace '(?s)/\*.*?\*/', '').Trim()) {
    $sheet = Get-StylesheetPath (Join-Path $runtimeDir 'merged-user.css')
    if ($sheet) {
        [void](Save-Runtime 'merged-user.css' $css)
        $list.AddRange([string[]]('--user-stylesheet', $sheet))
    } else { Write-Warning 'Styles NOT applied: the engine cannot take a stylesheet path with spaces or commas. Keep the engine inside the HalaBrowser folder.' }
}

$prefsFile = Join-Path $PSScriptRoot 'config\prefs.json'
if (Test-Path -LiteralPath $prefsFile -PathType Leaf) {
    $prefs = Read-JsonObject $prefsFile
    if (@($prefs.PSObject.Properties).Count -gt 0) { $list.AddRange([string[]]('--prefs-file', $prefsFile)) }
}

if (Get-Flag 'useUserscripts') {
    $scripts = Join-Path $PSScriptRoot 'userscripts'
    if (@(Get-ChildItem -LiteralPath $scripts -File -ErrorAction SilentlyContinue | Where-Object { $_.Extension -eq '.js' }).Count) { $list.AddRange([string[]]('--userscripts', $scripts)) }
    else { Write-Warning 'useUserscripts is on, but userscripts\ has no .js file.' }
}

if ($Url) { $list.Add((Resolve-Page $Url $false)) } else { $list.Add((Resolve-Page (Get-Text 'startPage') $true)) }
$commandLine = @($list | ForEach-Object { Format-WindowsArg $_ }) -join ' '

if ($DryRun) {
    "Profile: $($profileName.ToLowerInvariant())"
    "Engine:  $engine"
    'Arguments:'
    for ($i = 0; $i -lt $list.Count; $i++) { "  [$i] $($list[$i])" }
    "Command: $(Format-WindowsArg $engine) $commandLine"
    'HOST_FILE: would be removed from the engine environment only; this session is not changed.'
    'Dry run: nothing was started and no runtime file was written.'
    exit 0
}

$psi = New-Object Diagnostics.ProcessStartInfo
$psi.FileName = $engine
$psi.Arguments = $commandLine
$psi.WorkingDirectory = $engineDir
$psi.UseShellExecute = $false
# HalaEngine.exe is a console program; without this the .bat window would stay open with the browser.
$psi.CreateNoWindow = $true
# The engine ignores --host-file when HOST_FILE is set.
$psi.EnvironmentVariables.Remove('HOST_FILE')
$process = [Diagnostics.Process]::Start($psi)
if ($process.WaitForExit(1500) -and $process.ExitCode -ne 0) { throw "The engine stopped at startup (exit code $($process.ExitCode)). Run again with -DryRun to see its arguments." }
exit 0
