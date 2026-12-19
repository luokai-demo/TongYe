[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Destination,
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$Destination = [IO.Path]::GetFullPath($Destination)
if (Test-Path -LiteralPath $Destination) { throw '第三方材料输出目录必须尚不存在。' }
Push-Location -LiteralPath $root
try {
    $options = @('metadata', '--locked', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-msvc')
    if ($Offline) { $options += '--offline' }
    $metadata = (& cargo @options | ConvertFrom-Json)
    if ($LASTEXITCODE) { throw '读取依赖清单失败。' }
    New-Item -ItemType Directory -Path $Destination | Out-Null
    $inventory = @()
    foreach ($package in ($metadata.packages | Where-Object source | Sort-Object name, version)) {
        $source = Split-Path $package.manifest_path -Parent
        $folder = Join-Path $Destination "$($package.name)-$($package.version)"
        New-Item -ItemType Directory -Path $folder | Out-Null
        $files = @(Get-ChildItem -LiteralPath $source -Recurse -File | Where-Object {
            $_.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT|AUTHORS|OFL)([-._].*)?$'
        })
        $files += Get-ChildItem -LiteralPath $source -File | Where-Object { $_.Name -match '^README([.-].*)?$|^Cargo\.toml$' }
        if ($package.license_file) {
            $files += Get-Item -LiteralPath (Join-Path $source $package.license_file)
        }
        foreach ($file in ($files | Sort-Object FullName -Unique)) {
            $relative = $file.FullName.Substring($source.Length + 1)
            $output = Join-Path $folder $relative
            New-Item -ItemType Directory -Path (Split-Path $output -Parent) -Force | Out-Null
            Copy-Item -LiteralPath $file.FullName -Destination $output
            # ZIP timestamps begin in 1980. Normalize copied metadata only.
            if ($file.LastWriteTime.Year -lt 1980) {
                (Get-Item -LiteralPath $output).LastWriteTime = [datetime]'1980-01-01'
            }
        }
        # Include corresponding unmodified source for file-level copyleft dependencies.
        if ($package.license -match 'MPL-2\.0') {
            Compress-Archive -LiteralPath $source -DestinationPath (Join-Path $folder 'corresponding-source.zip')
        }
        $inventory += [pscustomobject]@{
            name = $package.name
            version = $package.version
            license = $package.license
            repository = $package.repository
            source = $package.source
        }
    }
    $inventory | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $Destination 'dependencies.json') -Encoding utf8
    $inventory | Export-Csv -LiteralPath (Join-Path $Destination 'dependencies.csv') -NoTypeInformation -Encoding utf8
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination (Join-Path $Destination 'Apache-2.0.txt')
    @'
# 第三方材料

此目录根据 Windows x64 Cargo metadata 生成，范围包含依赖解析中的构建、测试及部分条件依赖，可能超出最终安装包实际链接的内容。

每个组件目录保留随 Cargo 源码提供的许可证、版权声明、README 及 Cargo.toml。部分 Apache-2.0 组件仅在清单中声明许可证，可同时参阅目录下 Apache-2.0.txt。图标另保留 GPUI Kit Assets 所附 LICENSE-LUCIDE。

option-ext 采用 MPL-2.0，附 corresponding-source.zip 对应未修改源码，继续按其原许可证提供。材料由源码包自动收集，无法替代对所有嵌入资源及法律要求的专业审查。
'@ | Set-Content -LiteralPath (Join-Path $Destination '说明.md') -Encoding utf8
} finally {
    Pop-Location
}
