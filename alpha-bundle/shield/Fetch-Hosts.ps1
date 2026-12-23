# Downloads the block list to shield\hosts.txt. Windows PowerShell 5.1.
[CmdletBinding()]
param([string]$SourceUrl = 'https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts')
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
trap { [Console]::Error.WriteLine("Fetch-Hosts: $($_.Exception.Message)"); exit 1 }

$uri = $null
if (-not [Uri]::TryCreate($SourceUrl, [UriKind]::Absolute, [ref]$uri) -or $uri.Scheme -ne 'https') { throw 'SourceUrl must be an https:// address.' }
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$target = Join-Path $PSScriptRoot 'hosts.txt'
$temp = "$target.$PID-$([guid]::NewGuid().ToString('N')).tmp"
try {
    $response = Invoke-WebRequest -Uri $uri -OutFile $temp -PassThru -UseBasicParsing -TimeoutSec 120
    if ($response.BaseResponse.ResponseUri.Scheme -ne 'https') { throw 'The download was redirected away from https.' }
    $text = [IO.File]::ReadAllText($temp)
    $rules = [regex]::Matches($text, '(?m)^(0\.0\.0\.0|127\.0\.0\.1)\s+\S+').Count
    if ($rules -lt 100) { throw "This does not look like a hosts file ($rules rules found, at least 100 expected). The old list was kept." }
    [IO.File]::WriteAllText($temp, $text, (New-Object Text.UTF8Encoding $false))
    Move-Item -LiteralPath $temp -Destination $target -Force
    "Saved shield\hosts.txt ($rules rules)."
} finally {
    if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp -Force -ErrorAction SilentlyContinue }
}
exit 0
