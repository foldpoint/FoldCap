#requires -version 2.0
param([int]$Runs = 11, [string]$Results = 'results', [switch]$SummaryOnly)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$exe = Join-Path $root 'foldcap.exe'
$dir = Join-Path $root $Results
if (!$SummaryOnly) {
    if ($Runs -lt 1 -or !(Test-Path -LiteralPath $exe)) { throw 'Check Runs and foldcap.exe' }
    if (![Diagnostics.Stopwatch]::IsHighResolution) { throw 'Performance counter unavailable' }
    Add-Type -TypeDefinition ([IO.File]::ReadAllText((Join-Path $root 'WindowsBench.cs')))
    $os = Get-WmiObject -Class Win32_OperatingSystem -Property Version,ServicePackMajorVersion
    $bits = 32
    if ([IntPtr]::Size -eq 8 -or $env:PROCESSOR_ARCHITEW6432) { $bits = 64 }
    [void][IO.Directory]::CreateDirectory($dir)
    $file = Join-Path $dir ((Get-Date -Format 'yyyyMMdd-HHmmss-fff') + '.csv')
    $frequency = [Diagnostics.Stopwatch]::Frequency
    'run,group,os,sp,bits,status,exitCode,startUtc,startTicks,readyTicks,frequency,readyMs,peakWorkingSetBytes,maxPrivateBytes,samples,layout' |
        Set-Content -LiteralPath $file -Encoding ASCII
    for ($i = 1; $i -le $Runs; $i++) {
        $group = 'repeat'
        if ($i -eq 1) { $group = 'first' }
        Write-Host "Run $i/$Runs - drag a box, wait two seconds, then press Esc to exit."
        Start-Sleep -Seconds 2
        $r = [FoldCapSample]::Run($exe)
        $ms = ''
        if ($r.Status -eq 'ok') {
            $elapsed = [Math]::Round(1000.0 * ($r.ReadyTicks - $r.StartTicks) / $frequency, 2)
            $ms = $elapsed.ToString([Globalization.CultureInfo]::InvariantCulture)
        }
        $row = @($i,$group,$os.Version,$os.ServicePackMajorVersion,$bits,$r.Status,$r.ExitCode,$r.StartUtc.ToString('o'),$r.StartTicks,$r.ReadyTicks,$frequency,$ms,$r.PeakWorkingSet,$r.MaxPrivate,$r.Samples,$r.Layout)
        ($row -join ',') | Add-Content -LiteralPath $file -Encoding ASCII
        Write-Host $r.Status $ms 'ms'
        if ($r.Status -ne 'ok') { break }
    }
}

function Format-Metric($rows, $field) {
    $values = @($rows | ForEach-Object { [double]::Parse($_.$field, [Globalization.CultureInfo]::InvariantCulture) } | Sort-Object)
    $mid = [int][Math]::Floor($values.Count / 2)
    $median = ($values[$mid] + $values[$values.Count - 1 - $mid]) / 2
    return "$field median=$median max=$($values[-1])"
}

$all = @(Get-ChildItem -LiteralPath $dir -Filter '*.csv' | ForEach-Object { [IO.File]::ReadAllLines($_.FullName) | ConvertFrom-Csv })
if (!$all.Count) { throw 'No results' }
$summary = @("Attempts=$($all.Count) invalid=$(@($all | Where-Object { $_.status -ne 'ok' }).Count)")
$all | Where-Object { $_.status -eq 'ok' } | Group-Object -Property os,sp,bits,layout,group | ForEach-Object {
    $summary += "OS, SP, bits, layout, group = $($_.Name) n=$($_.Count)"
    foreach ($field in 'readyMs','peakWorkingSetBytes','maxPrivateBytes') {
        $summary += '  ' + (Format-Metric $_.Group $field)
    }
}
$summary | Set-Content -LiteralPath (Join-Path $dir 'summary.txt') -Encoding ASCII
$summary
