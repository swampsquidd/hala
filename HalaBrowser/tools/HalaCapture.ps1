# Measures a direct HalaEngine.exe launch (Windows PowerShell 5.1). See docs/PRODUCTION_RULES.md.
#   Memory:       powershell.exe -NoProfile -File tools\HalaCapture.ps1 -Url about:blank -WorkloadName idle
#   Capabilities: powershell.exe -NoProfile -File tools\HalaCapture.ps1 -CapabilityProbe -OutDir staging\V01-run1
#   Self-check:   powershell.exe -NoProfile -File tools\HalaCapture.ps1 -SelfTest
# Exit 0 = valid run and dist/ untouched. A missed memory target is a result, not a harness error.
param(
    [ValidatePattern('^(about:|servo:|https?://)[^\s"]*$')][string]$Url = 'about:blank',
    [ValidateRange(0, 3600)][int]$SettleSeconds = 15,
    [ValidateRange(1, 10000)][int]$SampleCount = 15,
    [ValidateRange(0, 60000)][int]$IntervalMs = 1000,
    [string]$OutDir,
    [ValidatePattern('^[\w.-]+$')][string]$WorkloadName = 'about-blank-idle',
    [switch]$CapabilityProbe,
    [switch]$SelfTest
)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
$repoRoot = Split-Path $projectRoot -Parent
$dist = Join-Path $projectRoot 'dist'
$engine = Join-Path $dist 'HalaBrowser\engine\HalaEngine.exe'
$windowSize = '1280x720'
$targets = @(
    @{ name = 'Decimal 2 MB'; metric = 'pWS'; limit = 2000000 },
    @{ name = 'Binary 2 MiB'; metric = 'pWS'; limit = 2097152 },
    @{ name = 'Astra 100x pWS'; metric = 'pWS'; limit = 3064217 },
    @{ name = 'Astra 100x commit'; metric = 'commit'; limit = 4267868 }
)

function Protect-Text([string]$Text) {
    $pairs = @(
        @($repoRoot, '<REPO_ROOT>'), @($env:TEMP, '<TEMP>'),
        @([IO.Path]::GetTempPath().TrimEnd('\'), '<TEMP>'), @($env:USERPROFILE, '<USERPROFILE>')
    )
    foreach ($pair in $pairs) {
        # Matches \, \\ (JSON-escaped) and / separators.
        $pattern = ($pair[0].Split('\') | ForEach-Object { [regex]::Escape($_) }) -join '[\\/]+'
        $Text = $Text -replace $pattern, $pair[1]
    }
    $Text = $Text -replace '(?i)[a-z]:[\\/]+Users[\\/]+[^\\/"\s]+', '<USERPROFILE>'
    # Whole word only: the username can be a substring of product names. JSON and URL escapes end in
    # letters or digits, so they are listed as boundaries. The two shipped file names are kept as is.
    $keep = ('hala-32.png', 'hala-logo.png' | ForEach-Object { [regex]::Escape($_) }) -join '|'
    $pattern = '(?<keep>(?<![\w.-])(?-i:' + $keep + ')(?![\w-]|\.\w))|' +
        '(?:(?<![A-Za-z0-9])|(?<=\\u[0-9a-fA-F]{4}|\\[nrtbf"\\/]|%[0-9a-fA-F]{2}))' + [regex]::Escape($env:USERNAME) + '(?![A-Za-z0-9])'
    [regex]::Replace($Text, $pattern, { param($m) if ($m.Groups['keep'].Success) { $m.Value } else { '<USER>' } }, 'IgnoreCase')
}

# Redacts every string value in a copy, before ConvertTo-Json escapes the text around it.
function Protect-Object($Value) {
    if ($Value -is [string]) { return Protect-Text $Value }
    if ($Value -is [Collections.IDictionary]) {
        $copy = [ordered]@{}
        foreach ($key in $Value.Keys) { $copy[$key] = Protect-Object $Value[$key] }
        return $copy
    }
    if ($Value -is [Management.Automation.PSCustomObject]) {
        $copy = [ordered]@{}
        foreach ($property in $Value.PSObject.Properties) { $copy[$property.Name] = Protect-Object $property.Value }
        return $copy
    }
    if ($Value -is [Collections.IEnumerable]) { return , @(foreach ($item in $Value) { Protect-Object $item }) }
    $Value
}

function Save-Text([string]$Name, [string]$Text) {
    [IO.File]::WriteAllText((Join-Path $OutDir $Name), (Protect-Text $Text), (New-Object Text.UTF8Encoding $false))
}

function Save-Json([string]$Name, $Value) { Save-Text $Name (ConvertTo-Json (Protect-Object $Value) -Depth 8) }

function Get-Snapshot([string]$Path) {
    $map = @{}
    # Directories are included: their write time also exposes files created and then deleted.
    foreach ($item in Get-ChildItem -LiteralPath $Path -Recurse -Force) {
        $entry = [ordered]@{ path = $item.FullName.Substring($Path.Length + 1); size = $null; lastWriteUtc = $item.LastWriteTimeUtc.ToString('o'); sha256 = $null }
        if (-not $item.PSIsContainer) {
            $entry.size = $item.Length
            $entry.sha256 = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash
        }
        $map[$entry.path] = $entry
    }
    $map
}

function Compare-Snapshot($Before, $After) {
    [ordered]@{
        added    = @($After.Keys | Where-Object { -not $Before.ContainsKey($_) } | Sort-Object)
        deleted  = @($Before.Keys | Where-Object { -not $After.ContainsKey($_) } | Sort-Object)
        modified = @($Before.Keys | Where-Object {
                $After.ContainsKey($_) -and (($Before[$_].Values -join '|') -ne ($After[$_].Values -join '|'))
            } | Sort-Object)
    }
}

# Even counts use the upper middle sample, so the score is always an observed integer.
function Get-Median($Values) { $s = @($Values | Sort-Object); $s[[math]::Floor($s.Count / 2)] }

function Get-Score($Value, [long]$Limit, [bool]$Valid) {
    $known = $Value -isnot [string]
    $status = 'FAIL'
    if (-not $Valid) { $status = 'INVALID' } elseif (-not $known) { $status = 'UNAVAILABLE' } elseif ($Value -le $Limit) { $status = 'PASS' }
    $delta = $null; $mib = $null
    if ($known) { $delta = $Value - $Limit; $mib = [math]::Round($Value / 1MB, 4) }
    [ordered]@{ bytes = $Value; mib = $mib; deltaBytes = $delta; status = $status }
}

function Get-Tree([int]$RootId, [datetime]$RootStart) {
    $all = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name, CreationDate)
    $found = @($all | Where-Object { $_.ProcessId -eq $RootId -and [math]::Abs(($_.CreationDate - $RootStart).TotalSeconds) -lt 1 })
    $queue = New-Object Collections.Queue
    $queue.Enqueue($RootId)
    while ($queue.Count) {
        $parent = $queue.Dequeue()
        # The creation-time check rejects processes whose parent PID was reused.
        foreach ($p in $all | Where-Object { $_.ParentProcessId -eq $parent -and $_.ProcessId -ne $parent -and $_.CreationDate -ge $RootStart.AddSeconds(-1) }) {
            if ($found.ProcessId -notcontains $p.ProcessId) { $found += $p; $queue.Enqueue([int]$p.ProcessId) }
        }
    }
    $found
}

function Get-Total($Rows, [string]$Column) {
    if (-not @($Rows).Count -or @($Rows | Where-Object { $_.$Column -is [string] }).Count) { return 'UNAVAILABLE' }
    [long]($Rows | Measure-Object $Column -Sum).Sum
}

function Get-Sample([string]$Phase, [int]$Index) {
    $utc = [datetime]::UtcNow.ToString('o')
    $tree = @(Get-Tree $root.Id $rootStart)
    $perf = $null; $gpu = $null; $perfError = ''; $gpuError = ''
    try { $perf = @(Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Property IDProcess, WorkingSetPrivate) } catch { $perfError = "pWS: $($_.Exception.Message)" }
    # WMI view of the \GPU Process Memory(*)\Total Committed counter set.
    try {
        $gpu = @(Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUProcessMemory -Property Name, TotalCommitted | Where-Object { $_.Name -like 'pid_*' })
        if (-not $gpu.Count) { throw 'counter set returned no process instances' }
    } catch { $gpuError = "GPU: $($_.Exception.Message)" }
    $rows = @(foreach ($p in $tree) {
            $id = [int]$p.ProcessId
            $seen[$id] = $p.CreationDate
            $errors = @($perfError, $gpuError | Where-Object { $_ })
            $pws = 'UNAVAILABLE'; $commit = 'UNAVAILABLE'; $threads = 'UNAVAILABLE'; $gpuBytes = 'UNAVAILABLE'; $gpuInstances = 'UNAVAILABLE'
            $hit = @($perf | Where-Object { $_.IDProcess -eq $id })
            if ($hit.Count -eq 1) { $pws = [long]$hit[0].WorkingSetPrivate } elseif (-not $perfError) { $errors += "pWS: $($hit.Count) counter instances for PID" }
            $live = $null
            try { $live = Get-Process -Id $id; $commit = [long]$live.PrivateMemorySize64; $threads = [long]$live.Threads.Count } catch { $errors += "process: $($_.Exception.Message)" }
            if ($live -and -not $gpuError) {
                $adapters = @($gpu | Where-Object { $_.Name -like "pid_${id}_*" })
                $gpuInstances = $adapters.Count
                $gpuBytes = [long]($adapters | Measure-Object TotalCommitted -Sum).Sum
            }
            [pscustomobject][ordered]@{
                utc = $utc; phase = $Phase; sample = $Index; scope = 'process'; pid = $id; parentPid = $p.ParentProcessId; name = $p.Name
                pWS = $pws; commit = $commit; gpuTotalCommitted = $gpuBytes; gpuInstances = $gpuInstances; threads = $threads; error = ($errors -join '; ')
            }
        })
    $rows
    $treeErrors = @($rows.error | Where-Object { $_ })
    if (-not $rows.Count) { $treeErrors = @('root process not found') }
    [pscustomobject][ordered]@{
        utc = $utc; phase = $Phase; sample = $Index; scope = 'tree'; pid = $root.Id; parentPid = ''; name = "$($rows.Count) process(es)"
        pWS = (Get-Total $rows 'pWS'); commit = (Get-Total $rows 'commit'); gpuTotalCommitted = (Get-Total $rows 'gpuTotalCommitted')
        gpuInstances = (Get-Total $rows 'gpuInstances'); threads = (Get-Total $rows 'threads'); error = ($treeErrors -join '; ')
    }
}

# Splits private resident pages by region type with VirtualQueryEx + QueryWorkingSetEx (read-only).
function Get-Attribution([int]$Id) {
    Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.ComponentModel; using System.Runtime.InteropServices;
public static class HalaPages {
  [StructLayout(LayoutKind.Sequential)] struct Region { public IntPtr Base, Alloc; public uint AllocProtect; public UIntPtr Size; public uint State, Protect, Type; }
  [StructLayout(LayoutKind.Sequential)] struct Page { public IntPtr Address; public ulong Flags; }
  [DllImport("kernel32", SetLastError=true)] static extern IntPtr OpenProcess(uint access, bool inherit, int id);
  [DllImport("kernel32")] static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32")] static extern UIntPtr VirtualQueryEx(IntPtr h, IntPtr at, out Region r, UIntPtr size);
  [DllImport("psapi", SetLastError=true)] static extern bool QueryWorkingSetEx(IntPtr h, [In, Out] Page[] pages, uint bytes);
  public class Block { public long Base, Resident, Committed; public uint Type; public bool Guard; }
  public static List<Block> Read(int id) {
    var blocks = new Dictionary<long, Block>();
    IntPtr h = OpenProcess(0x0410, false, id);
    if (h == IntPtr.Zero) throw new Win32Exception();
    try {
      Region r; long at = 0; var size = (UIntPtr)Marshal.SizeOf(typeof(Region));
      while (VirtualQueryEx(h, (IntPtr)at, out r, size) != UIntPtr.Zero) {
        long length = (long)r.Size;
        if (r.State == 0x1000) {
          Block b; long key = (long)r.Alloc;
          if (!blocks.TryGetValue(key, out b)) blocks[key] = b = new Block { Base = key, Type = r.Type };
          b.Committed += length; b.Guard |= (r.Protect & 0x100) != 0;
          for (long done = 0; done < length; ) {
            var pages = new Page[(int)Math.Min(65536, (length - done) / 4096)];
            for (int i = 0; i < pages.Length; i++) pages[i].Address = (IntPtr)((long)r.Base + done + i * 4096L);
            if (!QueryWorkingSetEx(h, pages, (uint)(pages.Length * 16))) throw new Win32Exception();
            foreach (var p in pages) if ((p.Flags & 1) != 0 && (p.Flags & 0x8000) == 0) b.Resident += 4096;
            done += pages.Length * 4096L;
          }
        }
        at = (long)r.Base + length;
      }
    } finally { CloseHandle(h); }
    return new List<Block>(blocks.Values);
  }
}
'@
    $modules = @{}
    foreach ($m in (Get-Process -Id $Id).Modules) { $modules[$m.BaseAddress.ToInt64()] = $m }
    $blocks = [HalaPages]::Read($Id)
    $sum = { param($set, $field) [long]($set | Measure-Object $field -Sum).Sum }
    $image = @($blocks | Where-Object { $_.Type -eq 0x1000000 })
    $mapped = @($blocks | Where-Object { $_.Type -eq 0x40000 })
    $stacks = @($blocks | Where-Object { $_.Type -eq 0x20000 -and $_.Guard })
    $other = @($blocks | Where-Object { $_.Type -eq 0x20000 -and -not $_.Guard })
    [ordered]@{
        method = 'VirtualQueryEx + QueryWorkingSetEx after the last sample; guardedPrivate is mostly thread stacks'
        privateResidentBytes = [ordered]@{ image = (& $sum $image 'Resident'); mapped = (& $sum $mapped 'Resident'); guardedPrivate = (& $sum $stacks 'Resident'); otherPrivate = (& $sum $other 'Resident'); total = (& $sum $blocks 'Resident') }
        privateCommittedBytes = [ordered]@{ guardedPrivate = (& $sum $stacks 'Committed'); otherPrivate = (& $sum $other 'Committed') }
        largestOtherPrivate = @($other | Sort-Object Resident -Descending | Select-Object -First 10 Resident, Committed)
        topModules = @($image | Sort-Object Resident -Descending | Select-Object -First 12 | ForEach-Object {
                $m = $modules[$_.Base]; $name = 'unlisted image'; if ($m) { $name = $m.ModuleName }
                [ordered]@{ module = $name; privateResidentBytes = $_.Resident; mappedBytes = $_.Committed }
            })
        loadedModules = $modules.Count
        bundledModules = @($modules.Values | Where-Object { $_.FileName -like "$dist\*" } | ForEach-Object { $_.ModuleName } | Sort-Object)
        engineInternals = 'UNOBSERVABLE_ON_STOCK_BINARY (JS heap, DOM, WebRender)'
    }
}

$probePage = @'
<!doctype html><meta charset="utf-8"><title>probe</title><script>
(function () {
  function gl(kind) {
    try {
      var c = document.createElement('canvas').getContext(kind);
      if (!c) return null;
      var x = c.getExtension('WEBGL_debug_renderer_info');
      return { renderer: c.getParameter(c.RENDERER), vendor: c.getParameter(c.VENDOR),
        unmaskedRenderer: x ? c.getParameter(x.UNMASKED_RENDERER_WEBGL) : null,
        unmaskedVendor: x ? c.getParameter(x.UNMASKED_VENDOR_WEBGL) : null };
    } catch (e) { return null; }
  }
  var h264 = 'video/mp4; codecs="avc1.42E01E, mp4a.40.2"', vp9 = 'video/webm; codecs="vp9, opus"';
  var mse = typeof MediaSource, v = document.createElement('video');
  function supported(t) { return mse === 'undefined' ? false : MediaSource.isTypeSupported(t); }
  function canPlay(t) { return typeof v.canPlayType === 'function' ? v.canPlayType(t) : null; }
  var one = gl('webgl'), two = gl('webgl2'), info = two || one || {};
  var r = new XMLHttpRequest();
  r.open('POST', location.pathname);
  r.send(JSON.stringify({ mediaSourceType: mse, mseH264Aac: supported(h264), mseVp9Opus: supported(vp9),
    canPlayH264Aac: canPlay(h264), canPlayVp9Opus: canPlay(vp9),
    webgl2Available: !!two, webglAvailable: !!one, renderer: info.renderer, vendor: info.vendor,
    unmaskedRenderer: info.unmaskedRenderer, unmaskedVendor: info.unmaskedVendor,
    innerWidth: innerWidth, innerHeight: innerHeight, devicePixelRatio: devicePixelRatio, userAgent: navigator.userAgent }));
})();
</script>
'@

# Serves one loopback request; returns the callback body, or nothing.
function Receive-Probe($Listener, [string]$Path) {
    $client = $Listener.AcceptTcpClient()
    try {
        $client.ReceiveTimeout = 3000; $client.SendTimeout = 3000
        $stream = $client.GetStream()
        $latin = [Text.Encoding]::GetEncoding(28591)
        $buffer = New-Object byte[] 8192
        $text = ''; $need = -1
        while ($text.Length -lt 65536) {
            $n = $stream.Read($buffer, 0, $buffer.Length)
            if ($n -eq 0) { break }
            $text += $latin.GetString($buffer, 0, $n)
            $end = $text.IndexOf("`r`n`r`n")
            if ($end -lt 0) { continue }
            $need = $end + 4
            if ($text.Substring(0, $end) -match '(?im)^content-length:\s*(\d{1,5})\s*$') { $need += [int]$Matches[1] }
            if ($text.Length -ge $need) { break }
        }
        $complete = $need -ge 0 -and $text.Length -ge $need
        $local = $text -match ('(?im)^host:\s*127\.0\.0\.1:' + $Listener.LocalEndpoint.Port + '\s*$')
        $status = '404 Not Found'; $body = ''; $result = $null
        if ($complete -and $local -and $text.StartsWith("GET $Path ")) { $status = '200 OK'; $body = $probePage }
        elseif ($complete -and $local -and $text.StartsWith("POST $Path ")) { $status = '200 OK'; $result = $text.Substring($end + 4) }
        $reply = [Text.Encoding]::UTF8.GetBytes("HTTP/1.1 $status`r`nContent-Type: text/html; charset=utf-8`r`nCache-Control: no-store`r`nContent-Length: $($body.Length)`r`nConnection: close`r`n`r`n$body")
        $stream.Write($reply, 0, $reply.Length)
        $result
    } catch [IO.IOException] { } finally { $client.Close() }
}

function ConvertFrom-Probe([string]$Body) {
    $raw = $Body | ConvertFrom-Json
    $clean = [ordered]@{}
    # Page output is untrusted: known keys only, primitives only, printable ASCII, bounded length.
    foreach ($key in 'mediaSourceType', 'mseH264Aac', 'mseVp9Opus', 'canPlayH264Aac', 'canPlayVp9Opus', 'webgl2Available', 'webglAvailable', 'renderer', 'vendor', 'unmaskedRenderer', 'unmaskedVendor', 'innerWidth', 'innerHeight', 'devicePixelRatio', 'userAgent') {
        $value = $raw.$key
        if ($null -ne $value -and $value -isnot [bool] -and $value -isnot [ValueType]) {
            $value = "$value" -replace '[^\x20-\x7E]', '?'
            $value = $value.Substring(0, [math]::Min(256, $value.Length))
        }
        $clean[$key] = $value
    }
    $gpuName = "$($clean.unmaskedRenderer) $($clean.unmaskedVendor) $($clean.renderer) $($clean.vendor)"
    $class = 'UNDETERMINED'
    if (-not ($clean.webglAvailable -or $clean.webgl2Available)) { $class = 'WEBGL_UNAVAILABLE' }
    elseif ($gpuName -match 'swiftshader|llvmpipe|softpipe|basic render|software|\bwarp\b') { $class = 'SOFTWARE_RENDERER' }
    elseif ($gpuName -match 'intel|nvidia|geforce|\bamd\b|radeon|adreno|qualcomm') { $class = 'HARDWARE_GPU' }
    $clean.classification = $class
    $clean
}

if ($SelfTest) {
    $check = { param($ok, $what) if (-not $ok) { throw "SelfTest failed: $what" } }
    & $check ((Get-Median 5, 1, 3) -eq 3) 'median'
    & $check ((Get-Score 2000000 2000000 $true).status -eq 'PASS') 'limit is inclusive'
    & $check ((Get-Score 2000001 2000000 $true).deltaBytes -eq 1) 'delta'
    & $check ((Get-Score 1 2 $false).status -eq 'INVALID') 'invalid run'
    & $check ((Get-Score 'UNAVAILABLE' 2 $true).status -eq 'UNAVAILABLE') 'failed counter'
    $sample = "$env:USERPROFILE\x " + "$repoRoot\y".Replace('\', '\\') + " $env:USERNAME HalaEngine"
    & $check ((Protect-Text $sample) -notmatch ('(?<![A-Za-z0-9])' + [regex]::Escape($env:USERNAME) + '(?![A-Za-z0-9])')) 'redaction'
    & $check ((Protect-Text 'HalaEngine') -eq 'HalaEngine') 'redaction keeps product names'
    # B3/B4: the marker shows the name was replaced; the raw name must be gone before and after JSON escaping.
    $leak = '(?i)' + [regex]::Escape($env:USERNAME) + '(?!Browser|Engine|Capture|Pages)'
    foreach ($text in "Access denied for user '$env:USERNAME'", "user:`n$env:USERNAME", "a%5C$env:USERNAME%5Cx", "x-$env:USERNAME-32.png") {
        $escaped = ConvertTo-Json @{ v = $text }
        foreach ($out in (Protect-Text $text), (Protect-Text $escaped), (ConvertTo-Json (Protect-Object @{ v = $text }))) {
            & $check ($out -notmatch $leak -and $out -match '<USER>|\\u003cUSER\\u003e') 'escaped username'
        }
    }
    foreach ($name in 'hala-32.png', 'hala-logo.png') {
        & $check ((Protect-Text "$repoRoot\a\$name") -ceq "<REPO_ROOT>\a\$name") 'product file name kept, path redacted'
        & $check ((Protect-Text "a\\$name") -ceq "a\\$name") 'product file name kept in JSON text'
    }
    $nested = [ordered]@{ none = @(); one = @('a'); rows = @([pscustomobject]@{ n = 1; z = $null; b = $true }) }
    & $check ((ConvertTo-Json (Protect-Object $nested) -Depth 8 -Compress) -ceq '{"none":[],"one":["a"],"rows":[{"n":1,"z":null,"b":true}]}') 'redacted copy keeps its shape'
    # B1/B2: these functions shadow the cmdlets inside this block only.
    & {
        $root = @{ Id = 900001 }; $rootStart = Get-Date; $seen = @{}
        $processes = @([pscustomobject]@{ ProcessId = 900001; ParentProcessId = 1; Name = 'root'; CreationDate = $rootStart })
        $gpuRows = @([pscustomobject]@{ Name = 'pid_4_luid_a'; TotalCommitted = 7 }); $alive = $true
        function Get-CimInstance($ClassName, $Property) {
            switch -Wildcard ($ClassName) { 'Win32_Process' { $processes } '*PerfProc*' { [pscustomobject]@{ IDProcess = 900001; WorkingSetPrivate = 1000 } } '*GPU*' { $gpuRows } }
        }
        function Get-Process($Id) { if (-not $alive) { throw 'process exited' }; [pscustomobject]@{ PrivateMemorySize64 = 5000; Threads = @(1, 2) } }
        $row = (Get-Sample 'steady' 1)[-1]
        & $check ($row.gpuTotalCommitted -is [long] -and $row.gpuTotalCommitted -eq 0 -and $row.pWS -eq 1000 -and -not $row.error) 'healthy GPU set without this PID is 0'
        $gpuRows = @()
        $row = (Get-Sample 'steady' 1)[-1]
        & $check ($row.gpuTotalCommitted -eq 'UNAVAILABLE' -and $row.error -match 'no process instances' -and $row.commit -eq 5000) 'B2 empty GPU reply'
        $gpuRows = @([pscustomobject]@{ Name = 'pid_4_luid_a'; TotalCommitted = 7 }); $alive = $false
        $row = (Get-Sample 'steady' 1)[0]
        & $check ($row.gpuTotalCommitted -eq 'UNAVAILABLE' -and $row.commit -eq 'UNAVAILABLE' -and $row.threads -eq 'UNAVAILABLE' -and $row.error -match 'process exited') 'B1 exit during a sample'
        $processes = @()
        $row = @(Get-Sample 'steady' 1)[-1]
        & $check (@($row.pWS, $row.commit, $row.gpuTotalCommitted, $row.threads | Where-Object { $_ -ne 'UNAVAILABLE' }).Count -eq 0 -and $row.error -eq 'root process not found') 'B1 no process rows'
    }
    & $check ((ConvertFrom-Probe '{"webglAvailable":true,"renderer":"SwiftShader","evil":1}').classification -eq 'SOFTWARE_RENDERER') 'classification'
    $dir = Join-Path ([IO.Path]::GetTempPath()) ('HalaCapture-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $dir | Out-Null
    try {
        'a' | Set-Content "$dir\changed"; 'a' | Set-Content "$dir\gone"
        $one = Get-Snapshot $dir
        'b' | Set-Content "$dir\changed"; Remove-Item "$dir\gone"; 'a' | Set-Content "$dir\new"
        $diff = Compare-Snapshot $one (Get-Snapshot $dir)
        & $check ("$($diff.added)|$($diff.deleted)|$($diff.modified)" -eq 'new|gone|changed') 'dist delta'
    } finally { Remove-Item -LiteralPath $dir -Recurse -Force }
    'SelfTest PASS'
    exit 0
}

if (-not $OutDir) {
    $n = 1
    while (Test-Path -LiteralPath (Join-Path $projectRoot "staging\V01-run$n")) { $n++ }
    $OutDir = Join-Path $projectRoot "staging\V01-run$n"
}
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir).TrimEnd('\')
$staging = Join-Path $projectRoot 'staging'
if (-not $OutDir.StartsWith("$staging\", [StringComparison]::OrdinalIgnoreCase)) { throw 'OutDir must be a folder inside HalaBrowser\staging.' }
$resultFile = 'summary.json'
if ($CapabilityProbe) { $resultFile = 'capabilities.json'; $WorkloadName = 'capability-probe' }
if (Test-Path -LiteralPath (Join-Path $OutDir $resultFile)) { throw "$resultFile already exists in OutDir; use a new folder." }
New-Item -ItemType Directory -Force $OutDir | Out-Null

$before = Get-Snapshot $dist
$tempDir = Join-Path ([IO.Path]::GetTempPath()) ('HalaCapture-' + [guid]::NewGuid().ToString('N'))
$seen = @{}; $samples = @(); $root = $null; $listener = $null; $callback = $null; $attribution = $null
$invalid = $null; $osPeakCommit = $null; $profileFiles = @(); $stderr = ''; $integrity = 'FAIL'
$started = [datetime]::UtcNow
try {
    foreach ($name in 'profile', 'temp', 'local', 'roaming') { New-Item -ItemType Directory (Join-Path $tempDir $name) | Out-Null }
    if ($CapabilityProbe) {
        $listener = New-Object Net.Sockets.TcpListener ([Net.IPAddress]::Loopback), 0
        $listener.Start()
        $probePath = '/' + [guid]::NewGuid().ToString('N')
        $Url = "http://127.0.0.1:$($listener.LocalEndpoint.Port)$probePath"
    }
    $psi = New-Object Diagnostics.ProcessStartInfo
    $psi.FileName = $engine
    $psi.Arguments = "--config-dir=`"$tempDir\profile`" --window-size=$windowSize $Url"
    $psi.WorkingDirectory = Join-Path $tempDir 'temp'
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.EnvironmentVariables['TEMP'] = "$tempDir\temp"
    $psi.EnvironmentVariables['TMP'] = "$tempDir\temp"
    $psi.EnvironmentVariables['LOCALAPPDATA'] = "$tempDir\local"
    $psi.EnvironmentVariables['APPDATA'] = "$tempDir\roaming"
    $started = [datetime]::UtcNow
    $root = [Diagnostics.Process]::Start($psi)
    $rootStart = $root.StartTime
    $outTask = $root.StandardOutput.ReadToEndAsync()
    $errTask = $root.StandardError.ReadToEndAsync()

    if ($CapabilityProbe) {
        while (-not $callback -and -not $root.HasExited -and ([datetime]::UtcNow - $started).TotalSeconds -lt 60) {
            if ($listener.Pending()) { $callback = Receive-Probe $listener $probePath } else { Start-Sleep -Milliseconds 50 }
        }
        if (-not $callback) { throw 'No JSON callback before timeout or engine exit.' }
        $callback = ConvertFrom-Probe $callback
    } else {
        $index = 0; $steady = 0
        while ($steady -lt $SampleCount) {
            $tick = [Diagnostics.Stopwatch]::StartNew()
            $phase = 'settle'
            if (([datetime]::UtcNow - $started).TotalSeconds -ge $SettleSeconds) { $phase = 'steady'; $steady++ }
            $samples += Get-Sample $phase (++$index)
            if ($root.HasExited) { throw "Engine exited during the capture (code $($root.ExitCode))." }
            $wait = $IntervalMs - $tick.ElapsedMilliseconds
            if ($wait -gt 0 -and $steady -lt $SampleCount) { Start-Sleep -Milliseconds $wait }
        }
        $live = Get-Process -Id $root.Id
        $osPeakCommit = $live.PeakPagedMemorySize64
        if ($live.MainWindowHandle -eq [IntPtr]::Zero -or -not $live.Responding) { throw 'Engine has no responding main window.' }
        try { $attribution = Get-Attribution $root.Id } catch { $attribution = "UNAVAILABLE: $($_.Exception.Message)" }
    }
} catch {
    $invalid = $_.Exception.Message
} finally {
    if ($listener) { $listener.Stop() }
    if ($root) {
        try { foreach ($p in Get-Tree $root.Id $rootStart) { $seen[[int]$p.ProcessId] = $p.CreationDate } } catch { Write-Warning $_.Exception.Message }
        $seen[$root.Id] = $rootStart
        foreach ($id in @($seen.Keys | Where-Object { $_ -ne $root.Id }) + $root.Id) {
            $p = Get-Process -Id $id -ErrorAction SilentlyContinue
            if ($p -and [math]::Abs(($p.StartTime - $seen[$id]).TotalSeconds) -lt 1) { Stop-Process -Id $id -Force -ErrorAction SilentlyContinue }
        }
        [void]$root.WaitForExit(10000)
        if ($errTask -and $errTask.Wait(3000)) { $stderr = $errTask.Result }
    }
    if (Test-Path -LiteralPath $tempDir) {
        $profileFiles = @(Get-ChildItem -LiteralPath $tempDir -Recurse -Force -File | ForEach-Object { [ordered]@{ path = $_.FullName.Substring($tempDir.Length + 1); bytes = $_.Length } })
        for ($try = 0; $try -lt 10 -and (Test-Path -LiteralPath $tempDir); $try++) {
            Remove-Item -LiteralPath $tempDir -Recurse -Force -ErrorAction SilentlyContinue
            if (Test-Path -LiteralPath $tempDir) { Start-Sleep -Milliseconds 500 }
        }
    }
    $after = Get-Snapshot $dist
    $diff = Compare-Snapshot $before $after
    if (($diff.added.Count + $diff.deleted.Count + $diff.modified.Count) -eq 0) { $integrity = 'PASS' }
    $integrityPath = Join-Path $OutDir 'dist-integrity.json'
    $runs = @()
    if (Test-Path -LiteralPath $integrityPath) { $runs = @((Get-Content -LiteralPath $integrityPath -Raw | ConvertFrom-Json).runs) }
    $runs += [ordered]@{
        workload = $WorkloadName; startedUtc = $started.ToString('o'); status = $integrity
        addedCount = $diff.added.Count; modifiedCount = $diff.modified.Count; deletedCount = $diff.deleted.Count; delta = $diff
        before = @($before.Keys | Sort-Object | ForEach-Object { $before[$_] }); after = @($after.Keys | Sort-Object | ForEach-Object { $after[$_] })
    }
    Save-Json 'dist-integrity.json' @{ runs = $runs }
}

$validity = 'VALID'
if ($invalid) { $validity = 'INVALID' }
$meta = [ordered]@{
    workload = $WorkloadName; validity = $validity; invalidReason = $invalid; startedUtc = $started.ToString('o')
    powershell = $PSVersionTable.PSVersion.ToString()
    binary = 'HalaBrowser/dist/HalaBrowser/engine/HalaEngine.exe'; binarySha256 = $before['HalaBrowser\engine\HalaEngine.exe'].sha256
    commandLine = "HalaBrowser/dist/HalaBrowser/engine/HalaEngine.exe --config-dir=<ISOLATED_PROFILE> --window-size=$windowSize $Url"
    state = 'fresh empty profile; OS file cache warm (dist/ is hashed before launch)'
    distIntegrity = $integrity; isolatedDirRemoved = -not (Test-Path -LiteralPath $tempDir); filesWrittenToIsolatedDir = $profileFiles
    engineStderrTail = @(($stderr -split "`r?`n" | Where-Object { $_ } | Select-Object -Last 15) -replace '[^\x20-\x7E]', '?')
}
if ($CapabilityProbe) {
    $meta.capabilities = $callback
    Save-Json $resultFile $meta
    ConvertTo-Json $callback
} else {
    $tree = @($samples | Where-Object { $_.scope -eq 'tree' })
    $steadyTree = @($tree | Where-Object { $_.phase -eq 'steady' })
    $median = [ordered]@{}; $peak = [ordered]@{}
    foreach ($metric in 'pWS', 'commit', 'gpuTotalCommitted', 'threads') {
        $median[$metric] = 'UNAVAILABLE'; $peak[$metric] = 'UNAVAILABLE'
        if ($steadyTree.Count -and -not @($steadyTree | Where-Object { $_.$metric -is [string] }).Count) { $median[$metric] = Get-Median $steadyTree.$metric }
        if ($tree.Count -and -not @($tree | Where-Object { $_.$metric -is [string] }).Count) { $peak[$metric] = ($tree | Measure-Object $metric -Maximum).Maximum -as [long] }
    }
    $scores = @(foreach ($t in $targets) {
            [ordered]@{ target = $t.name; metric = $t.metric; limitBytes = $t.limit; median = (Get-Score $median[$t.metric] $t.limit (-not $invalid)); peak = (Get-Score $peak[$t.metric] $t.limit (-not $invalid)) }
        })
    $meta.url = $Url; $meta.windowSizeRequested = $windowSize
    $meta.window = [ordered]@{ settleSeconds = $SettleSeconds; steadySamples = $steadyTree.Count; settleSamples = $tree.Count - $steadyTree.Count; requestedIntervalMs = $IntervalMs; peakScope = 'all samples from launch' }
    $meta.treeMedian = $median; $meta.treePeak = $peak; $meta.osPeakCommitRootBytes = $osPeakCommit
    $meta.scores = $scores
    $meta.finalProcesses = @($samples | Where-Object { $_.scope -eq 'process' -and $_.sample -eq $tree[-1].sample })
    $meta.attribution = $attribution
    if ($samples.Count) { Save-Text 'samples.csv' (($samples | ConvertTo-Csv -NoTypeInformation) -join "`r`n") }
    Save-Json $resultFile $meta
    $scores | ForEach-Object { '{0}: median {1} {2} | peak {3} {4}' -f $_.target, $_.median.bytes, $_.median.status, $_.peak.bytes, $_.peak.status }
}
"$WorkloadName $validity $(Protect-Text $invalid) | dist $integrity | $(Protect-Text $OutDir)"
if ($invalid -or $integrity -ne 'PASS') { exit 1 }
exit 0
