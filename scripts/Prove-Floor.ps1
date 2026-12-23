# Measures the memory, thread and CPU floor of HalaEngine.exe on this computer. Windows PowerShell 5.1.
# It opens a real browser window for each run and closes only the processes it started.
#   .\Prove-Floor.ps1 [-RunMatrix] [-HeavyUrl <https address>] [-DryRun]
# Exit 0 = every run was measured (a missed target is still a result). Exit 1 = at least one ERROR.
[CmdletBinding()]
param(
    [string]$EnginePath,
    [ValidateRange(0, 300)][int]$WarmupSeconds = 15,
    [ValidateRange(1, 120)][int]$SampleSeconds = 5,
    [switch]$RunMatrix,
    [string]$HeavyUrl,
    [switch]$NoModules,
    [string]$OutDir,
    [switch]$DryRun
)
$ErrorActionPreference = 'Stop'
trap { [Console]::Error.WriteLine("Prove-Floor: $($_.Exception.Message)"); exit 1 }

$base = Split-Path $PSScriptRoot -Parent
$firefoxUserAgent = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:162.0) Gecko/20100101 Firefox/162.0'
$thresholds = @(
    @{ name = 'Moonshot 2 MB'; metric = 'pWS'; limit = 2000000 },
    @{ name = 'Moonshot 2 MiB'; metric = 'pWS'; limit = 2097152 },
    @{ name = 'Astra 100x'; metric = 'pWS'; limit = 3064217 },
    @{ name = 'Interim 50 MB'; metric = 'pWS'; limit = 50000000 },
    @{ name = 'Interim 50 MiB'; metric = 'pWS'; limit = 52428800 },
    @{ name = 'Astra 100x'; metric = 'commit'; limit = 4267868 }
)
$metrics = 'pWS', 'commit', 'gpuTotalCommitted', 'workingSet', 'threads'
$times = [string][char]0x00D7
$windowLabel = 'launch-to-window proxy ms (NOT true first-pixel paint)'
$moduleLabel = "mapped virtual/shared image span $([char]0x2014) NOT private RAM (pWS)"

# CommandLineToArgvW quoting: double the backslashes before a quote or before the closing quote.
function Format-WindowsArg([string]$Value) {
    if ($Value -ne '' -and $Value -notmatch '[\s"]') { return $Value }
    $escaped = [regex]::Replace($Value, '(\\*)"', '$1$1\"')
    '"' + [regex]::Replace($escaped, '(\\+)\z', '$1$1') + '"'
}

function Format-Number($Value, [int]$Digits = 0) {
    if ($null -eq $Value -or $Value -is [string]) { return "$Value" }
    ([double]$Value).ToString("F$Digits", [Globalization.CultureInfo]::InvariantCulture)
}

function Format-MiB($Value) { if ($Value -is [string]) { $Value } else { Format-Number ($Value / 1MB) 2 } }

function Protect-Text([string]$Text) {
    foreach ($pair in @($base, '<ROOT>'), @($engineDir, '<ENGINE_DIR>'), @($env:USERPROFILE, '<USERPROFILE>')) {
        $path = "$($pair[0])".TrimEnd('\')
        if ($path.Length -lt 4) { continue }
        # Matches \, \\ (JSON) and / separators, then the percent-encoded file:/// form.
        $plain = ($path.Split('\') | ForEach-Object { [regex]::Escape($_) }) -join '[\\/]+'
        $encoded = [regex]::Escape([Uri]::new($path).AbsoluteUri.Substring(8))
        $Text = $Text -replace "(?:$plain|$encoded)(?![A-Za-z0-9])", $pair[1]
    }
    $Text = $Text -replace '[a-z]:[\\/]+Users[\\/]+[^\\/"''\s]+', '<USERPROFILE>' -replace '\\+Users\\+[^\\/"''\s]+', '\<USERPROFILE>'
    $computer = $env:COMPUTERNAME
    if ($computer.Length -ge 4 -and $computer -notmatch 'HalaBrowser|HalaEngine|HalaCapture') { $Text = $Text -replace "\b$([regex]::Escape($computer))\b", '<COMPUTER>' }
    $Text
}

function Get-EngineVersion {
    $psi = New-Object Diagnostics.ProcessStartInfo
    $psi.FileName = $engine; $psi.Arguments = '--version'; $psi.UseShellExecute = $false; $psi.RedirectStandardOutput = $true
    $p = [Diagnostics.Process]::Start($psi)
    $text = $p.StandardOutput.ReadToEndAsync()
    if (-not $p.WaitForExit(15000)) { $p.Kill(); return 'UNAVAILABLE (timeout)' }
    if ($p.ExitCode -ne 0) { return "UNAVAILABLE (exit code $($p.ExitCode))" }
    Protect-Text $text.Result.Trim()
}

# Root first, then children. The creation time rejects processes that reused a parent PID.
function Get-Tree([int]$RootId, [datetime]$RootStart) {
    $all = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, CreationDate)
    $found = @($all | Where-Object { $_.ProcessId -eq $RootId -and [math]::Abs(($_.CreationDate - $RootStart).TotalSeconds) -lt 1 })
    $queue = New-Object Collections.Queue
    $queue.Enqueue($RootId)
    while ($queue.Count) {
        $parent = $queue.Dequeue()
        foreach ($p in $all | Where-Object { $_.ParentProcessId -eq $parent -and $_.ProcessId -ne $parent -and $_.CreationDate -ge $RootStart.AddSeconds(-1) }) {
            if ($found.ProcessId -notcontains $p.ProcessId) { $found += $p; $queue.Enqueue([int]$p.ProcessId) }
        }
    }
    $found
}

function Get-Reading($Process, [datetime]$Start, $Seen) {
    for ($attempt = 0; $attempt -lt 2; $attempt++) {
        if ($attempt) { Start-Sleep -Milliseconds 500 }
        $ids = @(Get-Tree $Process.Id $Start | ForEach-Object { $Seen[[int]$_.ProcessId] = $_.CreationDate; [int]$_.ProcessId })
        $rows = @{}
        foreach ($row in Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Property IDProcess, WorkingSetPrivate, PrivateBytes, WorkingSet, ThreadCount) {
            if ($ids -contains [int]$row.IDProcess -and $row.WorkingSetPrivate -gt 0) { $rows[[int]$row.IDProcess] = $row }
        }
        if ($ids.Count -and $rows.Count -eq $ids.Count) { break }
    }
    $gpu = $null; $gpuError = $null
    try {
        $gpu = @(Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUProcessMemory -Property Name, TotalCommitted | Where-Object { $_.Name -like 'pid_*' })
        if (-not $gpu.Count) { throw 'counter set returned no process instances' }
    } catch { $gpuError = Protect-Text "GPU: $($_.Exception.Message)" }
    $reading = @{ gpuError = $gpuError; processes = $ids.Count }
    foreach ($scope in 'engine', 'tree') {
        $wanted = $ids
        if ($scope -eq 'engine') { $wanted = @($Process.Id) }
        $picked = @($wanted | Where-Object { $rows.ContainsKey($_) } | ForEach-Object { $rows[$_] })
        $values = @{}
        foreach ($name in $metrics) { $values[$name] = 'UNAVAILABLE' }
        if ($wanted.Count -and $picked.Count -eq $wanted.Count) {
            $values.pWS = [long]($picked | Measure-Object WorkingSetPrivate -Sum).Sum
            $values.commit = [long]($picked | Measure-Object PrivateBytes -Sum).Sum
            $values.workingSet = [long]($picked | Measure-Object WorkingSet -Sum).Sum
            $values.threads = [long]($picked | Measure-Object ThreadCount -Sum).Sum
            if (-not $gpuError) {
                $values.gpuTotalCommitted = [long]($gpu | Where-Object { $wanted -contains [int]$_.Name.Split('_')[1] } | Measure-Object TotalCommitted -Sum).Sum
            }
        }
        $reading[$scope] = $values
    }
    $reading
}

# Even counts use the upper middle sample. One unavailable sample makes the whole figure unavailable.
function Get-Stats($Readings, [string]$Scope) {
    $stats = [ordered]@{}
    foreach ($name in $metrics) {
        $values = @($Readings | ForEach-Object { $_[$Scope][$name] })
        $stats[$name] = [ordered]@{ median = 'UNAVAILABLE'; peak = 'UNAVAILABLE' }
        if ($values.Count -and -not @($values | Where-Object { $_ -is [string] }).Count) {
            $sorted = @($values | Sort-Object)
            $stats[$name].median = $sorted[[math]::Floor($sorted.Count / 2)]
            $stats[$name].peak = $sorted[-1]
        }
    }
    $stats
}

function Get-Score($Value, $Threshold) {
    $score = [ordered]@{ bytes = $Value; status = 'ERROR'; gapBytes = $null; multiplier = $null }
    if ($Value -isnot [string] -and $Value -gt 0) {
        $score.status = 'FAIL'
        if ($Value -le $Threshold.limit) { $score.status = 'PASS' }
        $score.gapBytes = $Value - $Threshold.limit
        $score.multiplier = [math]::Round($Value / $Threshold.limit, 2)
    }
    $score
}

function Get-CpuSnapshot($Process, [datetime]$Start) {
    $snapshot = @{}
    foreach ($entry in Get-Tree $Process.Id $Start) {
        try {
            $live = Get-Process -Id $entry.ProcessId
            $snapshot[[int]$entry.ProcessId] = $live.TotalProcessorTime.TotalMilliseconds
        } catch { }
    }
    $snapshot
}

function Get-EngineFiles {
    @(Get-ChildItem -LiteralPath $engineDir -Recurse -File -Force)
}

function Get-FileSignature($Files) {
    @($Files | ForEach-Object { "$($_.FullName)|$($_.Length)|$($_.LastWriteTimeUtc.Ticks)" } | Sort-Object) -join "`n"
}

function Get-ModuleAudit($Process) {
    if ($NoModules) { return 'skipped (-NoModules)' }
    if (-not [Environment]::Is64BitProcess) { return 'skipped (32-bit PowerShell host)' }
    try {
        $Process.Refresh()
        $modules = @($Process.Modules)
        [ordered]@{
            totalModules         = $modules.Count
            mappedBytes          = [long]($modules | Measure-Object ModuleMemorySize -Sum).Sum
            mappedBytesMeaning   = $moduleLabel
            largest              = @($modules | Sort-Object ModuleMemorySize -Descending | Select-Object -First 15 | ForEach-Object { [ordered]@{ name = $_.ModuleName; mappedBytes = $_.ModuleMemorySize } })
            engineFolderModules  = @($modules | Where-Object { $_.FileName -like "$([WildcardPattern]::Escape($engineDir))\*" } | ForEach-Object { $_.ModuleName } | Sort-Object)
            mediaModules         = @($modules | Where-Object { $_.ModuleName -match '^(gst|avcodec|avformat|avfilter|avutil|swresample|swscale|opus|theora|libvorbis|libogg|nice-)' } | ForEach-Object { $_.ModuleName } | Sort-Object)
        }
    } catch { Protect-Text "UNAVAILABLE: $($_.Exception.Message)" }
}

function Invoke-Run($Run) {
    $result = [ordered]@{
        name = $Run.name; status = 'ERROR'; error = $null; exitCode = $null
        commandLine = Protect-Text ('HalaEngine.exe ' + $Run.commandLine)
        functionalCheck = 'NOT VERIFIED BY SCRIPT: confirm by eye that the page rendered'
    }
    if ($Run.error) { $result.error = $Run.error; return $result }
    $psi = New-Object Diagnostics.ProcessStartInfo
    $psi.FileName = $engine
    $psi.Arguments = $Run.commandLine
    $psi.WorkingDirectory = $engineDir
    $psi.UseShellExecute = $false
    $psi.EnvironmentVariables.Remove('HOST_FILE')
    $process = $null; $seen = @{}
    try {
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $process = [Diagnostics.Process]::Start($psi)
        $start = $process.StartTime
        $windowMs = $null
        while ($null -eq $windowMs -and -not $process.HasExited -and $clock.Elapsed.TotalSeconds -lt 30) {
            $process.Refresh()
            if ($process.MainWindowHandle -ne [IntPtr]::Zero) { $windowMs = $clock.ElapsedMilliseconds } else { Start-Sleep -Milliseconds 25 }
        }
        $result.windowProxyMs = $windowMs
        $result.windowProxyMeaning = $windowLabel
        while (-not $process.HasExited -and $clock.Elapsed.TotalSeconds -lt $WarmupSeconds) { Start-Sleep -Milliseconds 50 }
        if ($process.HasExited) { throw 'The engine exited before sampling.' }
        if ($null -eq $windowMs) { throw 'No main window appeared within 30 seconds.' }

        $cpu0 = Get-CpuSnapshot $process $start
        $window = [Diagnostics.Stopwatch]::StartNew()
        $readings = @()
        do {
            $next = $window.ElapsedMilliseconds + 1000
            $readings += Get-Reading $process $start $seen
            if ($process.HasExited) { throw 'The engine exited during sampling.' }
            $wait = [math]::Min($next, $SampleSeconds * 1000) - $window.ElapsedMilliseconds
            if ($wait -gt 0) { Start-Sleep -Milliseconds $wait }
        } while ($window.Elapsed.TotalSeconds -lt $SampleSeconds)
        $elapsedMs = $window.Elapsed.TotalMilliseconds
        $cpu1 = Get-CpuSnapshot $process $start
        if ($process.HasExited) { throw 'The engine exited during sampling.' }
        $process.Refresh()
        if (-not $process.Responding) { throw 'The engine window stopped responding.' }

        $result.samples = $readings.Count
        $result.processCount = $readings[-1].processes
        $result.engineOnly = Get-Stats $readings 'engine'
        $result.processTree = Get-Stats $readings 'tree'
        $result.gpuError = @($readings | ForEach-Object { $_.gpuError } | Where-Object { $_ } | Select-Object -First 1) -join ''
        $result.engineLifetimePeakCommitBytes = $process.PeakPagedMemorySize64

        $both = @($cpu0.Keys | Where-Object { $cpu1.ContainsKey($_) })
        $result.cpu = [ordered]@{ singleCorePercent = 'UNAVAILABLE'; systemPercent = 'UNAVAILABLE'; logicalProcessors = [Environment]::ProcessorCount; exitedDuringWindow = @($cpu0.Keys | Where-Object { -not $cpu1.ContainsKey($_) }).Count; startedDuringWindow = @($cpu1.Keys | Where-Object { -not $cpu0.ContainsKey($_) }).Count }
        if ($both -contains $process.Id) {
            $busyMs = 0.0
            foreach ($id in $both) { $busyMs += $cpu1[$id] - $cpu0[$id] }
            $result.cpu.singleCorePercent = [math]::Round(100 * $busyMs / $elapsedMs, 3)
            $result.cpu.systemPercent = [math]::Round(100 * $busyMs / $elapsedMs / [Environment]::ProcessorCount, 3)
        }
        $result.modules = Get-ModuleAudit $process
        $result.scores = @(foreach ($t in $thresholds) {
                [ordered]@{ target = $t.name; metric = $t.metric; limitBytes = $t.limit; median = Get-Score $result.processTree[$t.metric].median $t; peak = Get-Score $result.processTree[$t.metric].peak $t }
            })
        if (@($result.scores | Where-Object { $_.median.status -eq 'ERROR' }).Count) { throw 'A memory counter was unavailable, so the run is not scored as complete.' }
        $result.status = 'MEASURED'
    } catch {
        $result.error = Protect-Text $_.Exception.Message
        if ($process -and $process.HasExited) { $result.exitCode = $process.ExitCode }
    } finally {
        if ($process) {
            try { foreach ($entry in Get-Tree $process.Id $start) { $seen[[int]$entry.ProcessId] = $entry.CreationDate } } catch { Write-Warning 'Could not list child processes during cleanup.' }
            # Newest first, so children stop before their parents.
            foreach ($id in @($seen.Keys | Where-Object { $_ -ne $process.Id } | Sort-Object { $seen[$_] } -Descending)) {
                $child = Get-Process -Id $id -ErrorAction SilentlyContinue
                if ($child -and $child.StartTime -and [math]::Abs(($child.StartTime - $seen[$id]).TotalSeconds) -lt 1) { Stop-Process -Id $id -Force -ErrorAction SilentlyContinue }
            }
            try { if (-not $process.HasExited) { $process.Kill() } } catch { }
            if (-not $process.WaitForExit(10000)) { $result.status = 'ERROR'; $result.error = 'The engine did not stop after the run.' }
        }
    }
    $result
}

# --- resolve paths and validate input
if ($HeavyUrl) {
    $uri = $null
    if ($HeavyUrl -notmatch '^https?://' -or -not [Uri]::TryCreate($HeavyUrl, [UriKind]::Absolute, [ref]$uri) -or -not $uri.Host -or $uri.UserInfo) { throw 'HeavyUrl must be an absolute http:// or https:// address without a user name.' }
} elseif ($PSBoundParameters.ContainsKey('HeavyUrl')) { throw 'HeavyUrl must not be empty.' }

$bundled = Join-Path $base 'engine\HalaEngine.exe'
if ($EnginePath) { $candidates = @($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($EnginePath)) }
else { $candidates = @($bundled, (Join-Path $base 'dist\HalaBrowser\engine\HalaEngine.exe'), (Join-Path $base 'HalaBrowser\dist\HalaBrowser\engine\HalaEngine.exe')) }
$engine = $candidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
if (-not $engine -and -not $DryRun) { throw 'HalaEngine.exe not found. Pass -EnginePath.' }
$engineDir = $null
if ($engine) { $engineDir = Split-Path $engine -Parent }

if ($OutDir) { $OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir) }
elseif (Test-Path -LiteralPath $bundled) { $OutDir = Join-Path $base 'floor-proof' }
else { $OutDir = Join-Path $base 'release\floor-proof' }

$lean = '-y', '1', '--zealous-gc', '--temporary-storage'
$compat = '--enable-experimental-web-platform-features', '--temporary-storage', '-u', $firefoxUserAgent
$runs = @(@{ name = 'lean'; arguments = $lean + 'about:blank' })
if ($RunMatrix) {
    $newtab = @((Join-Path $base 'assets\newtab.html'), (Join-Path $base 'alpha-bundle\assets\newtab.html')) | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
    $local = @{ name = 'local-newtab'; arguments = $lean; error = 'newtab.html was not found.' }
    if ($newtab) { $local = @{ name = 'local-newtab'; arguments = $lean + [Uri]::new([IO.Path]::GetFullPath($newtab)).AbsoluteUri } }
    $runs = @(@{ name = 'baseline'; arguments = @('about:blank') }) + $runs + @{ name = 'compat'; arguments = $compat + 'about:blank' } + $local
}
if ($HeavyUrl) { $runs += @{ name = 'heavy-url'; arguments = $compat + $HeavyUrl } }
foreach ($run in $runs) { $run.commandLine = @($run.arguments | ForEach-Object { Format-WindowsArg $_ }) -join ' ' }

$jsonPath = Join-Path $OutDir 'floor-proof.json'
$mdPath = Join-Path $OutDir 'floor-proof.md'
if ($DryRun) {
    if ($engine) { "Engine: $engine" } else { $engine = 'HalaEngine.exe'; 'NOTICE: HalaEngine.exe was not found. A real run needs it or -EnginePath.' }
    "Warmup: $WarmupSeconds s from launch, then $SampleSeconds s of sampling per run"
    'Runs:'
    foreach ($run in $runs) { "  $($run.name): $(Format-WindowsArg $engine) $($run.commandLine)"; if ($run.error) { "    NOTICE: $($run.error)" } }
    'Targets (process-tree total):'
    foreach ($t in $thresholds) { "  $($t.name) $($t.metric): $($t.limit) B" }
    "Output: $jsonPath"
    "        $mdPath"
    'HOST_FILE: would be removed from the engine environment only.'
    'Dry run: nothing was started or written.'
    exit 0
}

# --- measure
$filesBefore = Get-EngineFiles
$signature = Get-FileSignature $filesBefore
$footprint = [ordered]@{}
foreach ($group in $filesBefore | Group-Object { if ('.dll', '.exe' -contains $_.Extension) { $_.Extension.ToLowerInvariant() } else { 'other' } } | Sort-Object Name) {
    $footprint[$group.Name] = [ordered]@{ files = $group.Count; bytes = [long]($group.Group | Measure-Object Length -Sum).Sum }
}
# The first WMI counter query is slow; do it before a browser is waiting to be sampled.
$null = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$PID"

$report = [ordered]@{
    timestamp = [DateTimeOffset]::Now.ToString('o')
    os = [Environment]::OSVersion.VersionString
    powershell = $PSVersionTable.PSVersion.ToString()
    engineVersion = Get-EngineVersion
    engineSha256 = (Get-FileHash -LiteralPath $engine -Algorithm SHA256).Hash
    warmupSeconds = $WarmupSeconds; sampleSeconds = $SampleSeconds
    scoring = 'Process-tree private working set or commit, in exact bytes. CPU memory and GPU TotalCommitted are never added together. Peaks cover the sampling window, not startup.'
    engineFolder = $footprint
    runs = @(foreach ($run in $runs) { Write-Host "Running $($run.name)..."; Invoke-Run $run; Start-Sleep -Seconds 1 })
}
$report.engineFolderUnchanged = (Get-FileSignature (Get-EngineFiles)) -ceq $signature

# --- write reports
$cell = { param($value) "$value".Replace('|', '\|') }
$md = New-Object Collections.Generic.List[string]
$md.Add('# HalaBrowser floor proof'); $md.Add('')
$md.Add("- Time: $($report.timestamp)")
$md.Add("- OS: $($report.os)")
$md.Add("- Engine: $($report.engineVersion)")
$md.Add("- Engine SHA-256: ``$($report.engineSha256)``")
$md.Add("- Warmup: $WarmupSeconds s from launch; sampling: $SampleSeconds s")
$md.Add("- Engine folder unchanged by the runs: $($report.engineFolderUnchanged)"); $md.Add('')
$md.Add('## Scorecard'); $md.Add('')
$md.Add('Median of the sampling window. CPU private memory, commit and GPU memory are separate figures and must not be added together.'); $md.Add('')
$md.Add("| Run | Status | Engine pWS MiB | Tree pWS MiB | Tree commit MiB | Tree GPU committed MiB | Tree threads | $windowLabel | CPU % (system) | CPU % (one core) |")
$md.Add('|---|---|---:|---:|---:|---:|---:|---:|---:|---:|')
foreach ($r in $report.runs) {
    if ($r.status -ne 'MEASURED') { $md.Add("| $($r.name) | ERROR: $(& $cell $r.error) | | | | | | | | |"); continue }
    $tree = $r.processTree
    $md.Add("| $($r.name) | $($r.status) | $(Format-MiB $r.engineOnly.pWS.median) | $(Format-MiB $tree.pWS.median) | $(Format-MiB $tree.commit.median) | $(Format-MiB $tree.gpuTotalCommitted.median) | $($tree.threads.median) | $($r.windowProxyMs) | $(Format-Number $r.cpu.systemPercent 3) | $(Format-Number $r.cpu.singleCorePercent 3) |")
}
$md.Add(''); $md.Add('## Targets'); $md.Add('')
$md.Add('| Run | Target | Limit (B) | Median (B) | Gap (B) | Multiplier | Status | Peak (B) | Peak status |')
$md.Add('|---|---|---:|---:|---:|---:|---|---:|---|')
foreach ($r in $report.runs | Where-Object { $_.status -eq 'MEASURED' }) {
    foreach ($s in $r.scores) { $md.Add("| $($r.name) | $($s.target) $($s.metric) | $($s.limitBytes) | $($s.median.bytes) | $($s.median.gapBytes) | $(Format-Number $s.median.multiplier 2)$times | $($s.median.status) | $($s.peak.bytes) | $($s.peak.status) |") }
}
$md.Add(''); $md.Add('## Loaded modules'); $md.Add(''); $md.Add("Module sizes are $moduleLabel."); $md.Add('')
foreach ($r in $report.runs | Where-Object { $_.status -eq 'MEASURED' }) {
    if ($r.modules -is [string]) { $md.Add("- $($r.name): $($r.modules)"); continue }
    $md.Add("- $($r.name): $($r.modules.totalModules) modules, $($r.modules.engineFolderModules.Count) from the engine folder, $($r.modules.mediaModules.Count) media libraries, $(Format-MiB $r.modules.mappedBytes) MiB mapped")
}
$md.Add(''); $md.Add('## Engine folder on disk'); $md.Add(''); $md.Add('| Type | Files | Bytes | MiB |'); $md.Add('|---|---:|---:|---:|')
foreach ($key in $footprint.Keys) { $md.Add("| $key | $($footprint[$key].files) | $($footprint[$key].bytes) | $(Format-MiB $footprint[$key].bytes) |") }
$md.Add(''); $md.Add('## Commands'); $md.Add('')
foreach ($r in $report.runs) { $md.Add("- $($r.name): ``$($r.commandLine)``") }
$md.Add(''); $md.Add('The script does not check page content. Confirm by eye that each page rendered before you quote a result.'); $md.Add('')

[void][IO.Directory]::CreateDirectory($OutDir)
$utf8 = New-Object Text.UTF8Encoding $false
[IO.File]::WriteAllText($jsonPath, (Protect-Text (ConvertTo-Json $report -Depth 8)), $utf8)
[IO.File]::WriteAllText($mdPath, (Protect-Text ($md -join "`r`n")), $utf8)
foreach ($r in $report.runs) { "$($r.name): $($r.status) $($r.error)" }
"Report: $mdPath"
if (-not $report.engineFolderUnchanged) { Write-Warning 'Files in the engine folder changed during the runs.' }
if (@($report.runs | Where-Object { $_.status -ne 'MEASURED' }).Count -or -not $report.engineFolderUnchanged) { exit 1 }
exit 0
