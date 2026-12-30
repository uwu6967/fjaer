# Lets Microsoft Defender scan a file. Fails if it finds something, and also if it does not really look:
# GitHub's machines come with most of Defender switched off and whole drives excluded.
# The verdict is the only thing it returns, the rest is for the log.
param([Parameter(Mandatory)] [string] $File)
$ErrorActionPreference = 'Stop'

$scanner = Get-ChildItem "$env:ProgramData\Microsoft\Windows Defender\Platform\*\MpCmdRun.exe", "$env:ProgramFiles\Windows Defender\MpCmdRun.exe" -ErrorAction SilentlyContinue |
    Sort-Object { $_.VersionInfo.FileVersionRaw } | Select-Object -Last 1
if (-not $scanner) { throw 'Microsoft Defender is not on this machine.' }

# Without -DisableRemediation, excluded folders are skipped and infected files are quietly removed.
function Test-Clean([string] $path) {
    $report = & $scanner.FullName -Scan -ScanType 3 -File $path -DisableRemediation | Out-String
    if ($LASTEXITCODE -eq 0) { return $true }
    if ($report -match '(?m)^\s*Threat\s') { Write-Host $report; return $false }
    throw "Defender could not scan ${path}:`n$report"
}

& $scanner.FullName -SignatureUpdate | Out-Host
if ($LASTEXITCODE -ne 0) { Write-Host 'No newer virus definitions right now, so this uses the ones below.' }

# The standard harmless test file that every virus scanner reports. It is put together here so that
# this script is not reported itself.
$bait = Join-Path ([IO.Path]::GetTempPath()) 'scanner-test.txt'
[IO.File]::WriteAllText($bait, 'X5O!P%@AP[4\PZX54(P^)7CC)7}$' + 'EICAR-STANDARD-ANTIVIRUS-TEST-' + 'FILE!$H+H*')
if (Test-Clean $bait) { throw 'Defender missed the test file, so its verdict would mean nothing.' }
Remove-Item $bait -ErrorAction SilentlyContinue
Write-Host 'That was the harmless test file, found as it should be. Now the real one.'

if (-not (Test-Clean (Resolve-Path $File).Path)) { exit 1 }
$state = Get-MpComputerStatus
Write-Output "Microsoft Defender found nothing in it (definitions $($state.AntivirusSignatureVersion) from $($state.AntivirusSignatureLastUpdated.ToString('yyyy-MM-dd')))."
exit 0
