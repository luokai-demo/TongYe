[CmdletBinding()]
param(
    [switch]$DebugBuild,
    [switch]$Run,
    [switch]$Check,
    [switch]$Offline,
    [string]$SigningKey,
    [string]$VsInstallPath,
    [ValidateRange(1, 128)][int]$Jobs = 4
)
$ErrorActionPreference = 'Stop'

function Invoke-TongyeCargo {
    & cargo @args
    if ($LASTEXITCODE -ne 0) { throw "Cargo 返回 $LASTEXITCODE。" }
}

$before = @{}
Get-ChildItem Env: | ForEach-Object { $before[$_.Name] = $_.Value }
Push-Location -LiteralPath $PSScriptRoot
try {
    . (Join-Path $PSScriptRoot 'scripts/dev-env.ps1') -VsInstallPath $VsInstallPath
    $target = 'x86_64-pc-windows-msvc'
    if (!$env:CARGO_TARGET_DIR) {
        $metadata = (& cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json)
        if ($LASTEXITCODE) { throw '读取 Cargo 构建目录失败。' }
        $env:CARGO_TARGET_DIR = $metadata.target_directory
    }
    $env:CARGO_TARGET_DIR = [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)
    # Do not let a caller's private release identity leak into a development build.
    [Environment]::SetEnvironmentVariable('TONGYE_VERIFY_KEY', $null, 'Process')
    [Environment]::SetEnvironmentVariable('TONGYE_TEST_KEY', $null, 'Process')
    $options = @('--workspace', '--locked', '--target', $target, '-j', "$Jobs")
    $fetchOptions = @('--locked', '--target', $target)
    if ($Offline) {
        $options += '--offline'
        $fetchOptions += '--offline'
    }
    if ($DebugBuild) { $mode = 'debug' }
    else { $options += '--release'; $mode = 'release' }
    Invoke-TongyeCargo fetch @fetchOptions
    & (Join-Path $PSScriptRoot 'shaders/compile.ps1') -Target $env:CARGO_TARGET_DIR
    $out = Join-Path $env:CARGO_TARGET_DIR "$target\$mode"
    $pack = Join-Path $out 'TongyePack.exe'
    Invoke-TongyeCargo build @options --bin TongyePack

    $development = [string]::IsNullOrWhiteSpace($SigningKey)
    if ($development) {
        $local = Join-Path $PSScriptRoot '.local'
        New-Item -ItemType Directory -Path $local -Force | Out-Null
        $SigningKey = Join-Path $local 'dev-signing.pk8'
        if (!(Test-Path -LiteralPath $SigningKey)) {
            & $pack keygen $SigningKey | Out-Null
            if ($LASTEXITCODE) { throw '生成本机开发签名失败。' }
        }
    }
    $SigningKey = (Resolve-Path -LiteralPath $SigningKey).Path
    $public = & $pack public $SigningKey
    if ($LASTEXITCODE -or !$public) { throw '读取签名公钥失败。' }
    $env:TONGYE_VERIFY_KEY = ($public -join '').Trim()

    if ($Check) {
        Invoke-TongyeCargo fmt --all '--' --check
        Invoke-TongyeCargo clippy @options --all-targets '--' -D warnings
        Invoke-TongyeCargo test @options
        if ($development) {
            $env:TONGYE_TEST_KEY = $SigningKey
            Invoke-TongyeCargo test @options --lib '--' --ignored
            Invoke-TongyeCargo test @options --test package '--' --ignored
        }
    }
    Invoke-TongyeCargo build @options
    $destination = Join-Path $PSScriptRoot 'build'
    New-Item -ItemType Directory -Path $destination -Force | Out-Null
    foreach ($bin in 'TongyeRust', 'TongyeRustMcp', 'TongyePack', 'TongyeBootstrap') {
        Copy-Item -LiteralPath (Join-Path $out "$bin.exe") -Destination $destination
    }
    $name = if ($development) { 'TongyeRustSetup-test.exe' } else { 'TongyeRustSetup.exe' }
    $temporaryPackage = Join-Path $destination "$([Guid]::NewGuid()).tmp"
    try {
        & $pack pack $SigningKey $temporaryPackage
        if ($LASTEXITCODE) { throw '生成安装程序失败。' }
        Move-Item -LiteralPath $temporaryPackage -Destination (Join-Path $destination $name) -Force
    } finally {
        if (Test-Path -LiteralPath $temporaryPackage) { Remove-Item -LiteralPath $temporaryPackage }
    }
    if ($Check) {
        $env:TONGYE_PACKAGE = Join-Path $destination $name
        Invoke-TongyeCargo test @options --test distribution '--' --ignored
    }
    Write-Output (Join-Path $destination $name)
    $exe = Join-Path $destination 'TongyeRust.exe'
    Write-Output $exe
} finally {
    Pop-Location
    Get-ChildItem Env: | Where-Object { !$before.ContainsKey($_.Name) } | ForEach-Object {
        [Environment]::SetEnvironmentVariable($_.Name, $null, 'Process')
    }
    foreach ($key in $before.Keys) {
        $current = Get-Item -LiteralPath "Env:$key" -ErrorAction SilentlyContinue
        if (!$current -or $current.Value -cne $before[$key]) {
            [Environment]::SetEnvironmentVariable($key, $before[$key], 'Process')
        }
    }
}
if ($Run) { & $exe }
