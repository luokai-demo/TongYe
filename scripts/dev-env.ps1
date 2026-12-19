# Load the C++ build environment into this process only.
[CmdletBinding()]
param([string]$VsInstallPath)
$ErrorActionPreference = 'Stop'

if ($env:OS -ne 'Windows_NT') { throw '同页当前仅支持 Windows x64 构建。' }
if (!(Get-Command rustc -ErrorAction SilentlyContinue) -or
    !(Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw '未找到 Rust/Cargo。请按 docs/building.md 安装 Rust MSVC 工具链。'
}

$ready = (Get-Command cl.exe -ErrorAction SilentlyContinue) -and
    $env:INCLUDE -and $env:LIB -and $env:VSCMD_ARG_TGT_ARCH -eq 'x64'
if ($VsInstallPath -or !$ready) {
    if (!$VsInstallPath) {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
        if (Test-Path -LiteralPath $vswhere) {
            $VsInstallPath = & $vswhere -latest -prerelease -products '*' `
                -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
            if ($LASTEXITCODE) { throw 'Visual Studio 安装查询失败。' }
        }
    }
    if (!$VsInstallPath) {
        throw '请在 x64 Native Tools/Developer PowerShell 中运行，或传入 -VsInstallPath。'
    }
    $devcmd = Join-Path $VsInstallPath 'Common7\Tools\VsDevCmd.bat'
    if (!(Test-Path -LiteralPath $devcmd)) { throw '指定目录缺少 Common7\Tools\VsDevCmd.bat。' }
    $command = '""{0}" -no_logo -arch=x64 -host_arch=x64 >nul && set"' -f $devcmd
    $variables = & $env:ComSpec /d /s /c $command
    if ($LASTEXITCODE) { throw '加载 Visual Studio x64 环境失败。' }
    foreach ($line in $variables) {
        if ($line -match '^([^=]+)=(.*)$') {
            [Environment]::SetEnvironmentVariable($Matches[1], $Matches[2], 'Process')
        }
    }
}

foreach ($tool in 'cl.exe', 'link.exe', 'rc.exe') {
    if (!(Get-Command $tool -ErrorAction SilentlyContinue)) { throw "缺少构建工具 $tool。" }
}
if (!$env:GPUI_FXC_PATH) {
    $fxc = Get-Command fxc.exe -ErrorAction SilentlyContinue
    if ($fxc) { $env:GPUI_FXC_PATH = $fxc.Source }
    elseif ($env:WindowsSdkDir -and $env:WindowsSDKVersion) {
        $sdkVersion = $env:WindowsSDKVersion.TrimEnd('\')
        $env:GPUI_FXC_PATH = Join-Path $env:WindowsSdkDir "bin\$sdkVersion\x64\fxc.exe"
    }
}
if (!$env:GPUI_FXC_PATH -or !(Test-Path -LiteralPath $env:GPUI_FXC_PATH -PathType Leaf)) {
    throw '未找到 Windows SDK fxc.exe。请安装 SDK 或设置 GPUI_FXC_PATH。'
}
if (!$env:CARGO_HOME) { $env:CARGO_HOME = Join-Path $env:USERPROFILE '.cargo' }
