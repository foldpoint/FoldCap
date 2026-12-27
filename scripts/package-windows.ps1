<#
.SYNOPSIS
    构建 Windows 版 FoldCap（常驻托盘主程序 FoldCap.exe + 命令行代理 bin\foldcap.exe）并打包为便携 zip 与 sha256，产物位于 dist/。
#>
param(
    [ValidateSet('x86_64-pc-windows-msvc', 'i686-pc-windows-msvc')]
    [string]$Target = 'x86_64-pc-windows-msvc',
    [ValidateSet('x64', 'x86')]
    [string]$Arch = '',
    [string]$Features = 'win7',
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if ([string]::IsNullOrWhiteSpace($Arch)) {
    $Arch = if ($Target -eq 'i686-pc-windows-msvc') { 'x86' } else { 'x64' }
}

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
    $cargoToml = Get-Content -LiteralPath 'Cargo.toml' -Raw -Encoding UTF8
    if ($cargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
        throw 'Failed to read version from Cargo.toml'
    }
    $version = $Matches[1]

    $cargoArgs = @('build', '--release', '--locked', '--target', $Target, '--bin', 'foldcap', '--bin', 'foldcap-cli')
    if (-not [string]::IsNullOrWhiteSpace($Features)) {
        $cargoArgs += @('--features', $Features)
    }

    if (-not $SkipBuild) {
        $env:RUSTFLAGS = "--remap-path-prefix=$($env:USERPROFILE)=/builder --remap-path-prefix=$repoRoot=/foldcap"
        Write-Host "Building $Target ($Arch)..."
        & cargo @cargoArgs
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build failed with exit code $LASTEXITCODE"
        }
    }

    $appExe = Join-Path $repoRoot "target/$Target/release/foldcap.exe"
    $cliExe = Join-Path $repoRoot "target/$Target/release/foldcap-cli.exe"
    foreach ($bin in @($appExe, $cliExe)) {
        if (-not (Test-Path -LiteralPath $bin)) {
            throw "Expected release binary not found: $bin"
        }
    }

    # PE32 和 PE32+ 的 Subsystem 均位于可选头偏移 68。主程序使用 GUI，命令行代理使用控制台。
    foreach ($bin in @($appExe, $cliExe)) {
        $bytes = [System.IO.File]::ReadAllBytes($bin)
        $peOffset = [BitConverter]::ToInt32($bytes, 0x3c)
        $subsystem = [BitConverter]::ToUInt16($bytes, $peOffset + 24 + 68)
        $expected = if ($bin -eq $appExe) { 2 } else { 3 }
        if ($subsystem -ne $expected) {
            throw "Unexpected PE subsystem for $bin (found $subsystem, expected $expected)"
        }
    }

    # 启用 win7 垫片时强制执行 PE 静态导入表审计，阻断 Win8/10 专用与 WinRT 符号
    if ($Features -split '[,\s]+' -contains 'win7') {
        $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
        $vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        $dumpbin = Get-ChildItem -Path "$vsPath\VC\Tools\MSVC" -Recurse -Filter dumpbin.exe |
            Where-Object { $_.FullName -match 'Hostx64\\x64' } |
            Select-Object -First 1 -ExpandProperty FullName
        if (-not $dumpbin) {
            throw 'dumpbin.exe not found'
        }

        $forbidden = @(
            'ProcessPrng',
            'WaitOnAddress',
            'WakeByAddressSingle',
            'WakeByAddressAll',
            'GetSystemTimePreciseAsFileTime',
            'GetDpiForWindow',
            'GetDpiForSystem',
            'SetProcessDpiAwarenessContext',
            'SetThreadDpiAwarenessContext',
            'WindowsCreateString',
            'RoOriginateErrorW',
            'Shcore.dll',
            'combase.dll',
            'api-ms-win-core-synch-l1-2-0.dll',
            'api-ms-win-core-winrt',
            'api-ms-win-shcore'
        )

        foreach ($bin in @($appExe, $cliExe)) {
            $imports = & $dumpbin /imports $bin | Out-String
            if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($imports)) {
                throw "dumpbin /imports failed for $bin"
            }
            Write-Host "=== PE Imported DLLs ($(Split-Path -Leaf $bin)) ==="
            $imports -split "`n" | Where-Object { $_ -match '\.dll\s*$' } | ForEach-Object { Write-Host $_.Trim() }

            $hits = @()
            foreach ($sym in $forbidden) {
                if ($imports -match [regex]::Escape($sym)) {
                    $hits += $sym
                }
            }
            if ($hits.Count -gt 0) {
                throw "Forbidden Win8/10-only static imports detected in $(Split-Path -Leaf $bin): $($hits -join ', ')"
            }
        }
    }

    # 校验构建机绝对路径未泄漏到任何发行二进制
    if (-not [string]::IsNullOrWhiteSpace($env:USERPROFILE)) {
        foreach ($bin in @($appExe, $cliExe)) {
            $bytes = [System.IO.File]::ReadAllBytes($bin)
            $ascii = [System.Text.Encoding]::ASCII.GetString($bytes)
            if ($ascii -match [regex]::Escape($env:USERPROFILE)) {
                throw "Found leaked USERPROFILE path in $(Split-Path -Leaf $bin)"
            }
        }
    }

    $distDir = Join-Path $repoRoot 'dist'
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null

    $bundleName = "FoldCap-$version-windows-$Arch"
    $zipPath = Join-Path $distDir "$bundleName.zip"
    $shaPath = "$zipPath.sha256"
    $stageParent = Join-Path ([System.IO.Path]::GetTempPath()) ("foldcap-stage-" + [System.Guid]::NewGuid().ToString('N'))
    $stageDir = Join-Path $stageParent $bundleName
    $stageBin = Join-Path $stageDir 'bin'

    try {
        New-Item -ItemType Directory -Force -Path $stageBin | Out-Null
        Copy-Item -LiteralPath $appExe -Destination (Join-Path $stageDir 'FoldCap.exe')
        Copy-Item -LiteralPath $cliExe -Destination (Join-Path $stageBin 'foldcap.exe')
        Copy-Item -LiteralPath 'LICENSE' -Destination (Join-Path $stageDir 'LICENSE')
        Copy-Item -LiteralPath 'packaging/windows/首次打开说明.txt' -Destination (Join-Path $stageDir '首次打开说明.txt')

        if ($Features -split '[,\s]+' -contains 'win7') {
            Copy-Item -LiteralPath 'scripts/licenses' -Destination (Join-Path $stageDir 'licenses') -Recurse
        }

        # 生成第三方许可声明（跳过 WindowsApps 存根，自动选择可用 Python 3）
        $noticesPath = Join-Path $stageDir 'THIRD_PARTY_NOTICES.txt'
        $pythonCmd = $null
        $pythonArgs = @()
        foreach ($candidate in @(
            @{ Cmd = 'python'; Prefix = @() },
            @{ Cmd = 'python3'; Prefix = @() },
            @{ Cmd = 'py'; Prefix = @('-3') }
        )) {
            try {
                $verOut = & $candidate.Cmd @($candidate.Prefix + @('--version')) 2>&1
                if ($LASTEXITCODE -eq 0 -and ($verOut -join ' ') -match 'Python 3\.') {
                    $pythonCmd = $candidate.Cmd
                    $pythonArgs = $candidate.Prefix
                    break
                }
            } catch {
                # 尝试下一个候选项
            }
        }
        if (-not $pythonCmd) {
            throw 'Python 3 not found; required to generate THIRD_PARTY_NOTICES.txt'
        }
        $pythonArgs += @('scripts/third-party-notices.py', $Target, '--output', $noticesPath)
        if (-not [string]::IsNullOrWhiteSpace($Features)) {
            $pythonArgs += @('--features', $Features)
        }
        & $pythonCmd @pythonArgs
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $noticesPath)) {
            throw 'Failed to generate THIRD_PARTY_NOTICES.txt'
        }

        if (Test-Path -LiteralPath $zipPath) {
            Remove-Item -LiteralPath $zipPath -Force
        }
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [System.IO.Compression.ZipFile]::CreateFromDirectory(
            $stageDir,
            $zipPath,
            [System.IO.Compression.CompressionLevel]::Optimal,
            $true
        )

        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash.ToLowerInvariant()
        $zipLeaf = Split-Path -Leaf $zipPath
        [System.IO.File]::WriteAllText($shaPath, "$hash  $zipLeaf`n", (New-Object System.Text.UTF8Encoding($false)))

        Write-Host $zipPath
    } finally {
        if (Test-Path -LiteralPath $stageParent) {
            Remove-Item -LiteralPath $stageParent -Recurse -Force
        }
    }
} finally {
    Pop-Location
}
