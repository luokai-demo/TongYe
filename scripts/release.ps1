[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$SigningKey,
    [switch]$Check,
    [switch]$Offline,
    [ValidateRange(1, 128)][int]$Jobs = 4
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$key = (Resolve-Path -LiteralPath $SigningKey).Path
if ($key.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase)) {
    throw '正式发行密钥必须存放在仓库之外。'
}
$version = (Select-String -LiteralPath (Join-Path $root 'Cargo.toml') -Pattern '^version = "([^"]+)"').Matches[0].Groups[1].Value
$buildArgs = @{ SigningKey = $key; Jobs = $Jobs; Check = $Check; Offline = $Offline }
& (Join-Path $root '构建.ps1') @buildArgs
$destination = Join-Path $root "dist\TongYe-$version-windows-x64"
if (Test-Path -LiteralPath $destination) { throw "发布目录已存在，请先归档或清理后重试。$destination" }
New-Item -ItemType Directory -Path $destination | Out-Null
Copy-Item -LiteralPath (Join-Path $root 'build\TongyeRustSetup.exe') -Destination (Join-Path $destination "TongYe-$version-windows-x64-setup.exe")
foreach ($name in 'LICENSE', 'NOTICE') {
    Copy-Item -LiteralPath (Join-Path $root $name) -Destination $destination
}
foreach ($document in @(
    @('docs\installation.md', '安装与使用.md'),
    @("docs\release-$version.md", '发布说明.md'),
    @('docs\testing.md', '验证说明.md'),
    @('THIRD_PARTY.md', 'THIRD_PARTY.md')
)) {
    $content = [IO.File]::ReadAllText((Join-Path $root $document[0]))
    # Standalone release documents must not retain source-tree-relative links.
    $content = [regex]::Replace($content, '\[([^\]]+)\]\((?!https?://|mailto:|#)[^)]+\)', '$1')
    [IO.File]::WriteAllText((Join-Path $destination $document[1]), $content, [Text.UTF8Encoding]::new($false))
}
$thirdParty = Join-Path $destination 'third-party'
& (Join-Path $PSScriptRoot 'third-party.ps1') -Destination $thirdParty -Offline:$Offline
$noticesArchive = Join-Path $destination "TongYe-$version-third-party.zip"
Compress-Archive -LiteralPath $thirdParty -DestinationPath $noticesArchive
if (!(Test-Path -LiteralPath $noticesArchive -PathType Leaf)) { throw '第三方材料压缩失败。' }
if (![IO.Path]::GetFullPath($thirdParty).StartsWith($destination + '\', [StringComparison]::OrdinalIgnoreCase)) {
    throw '第三方临时目录超出发布目录。'
}
Remove-Item -LiteralPath $thirdParty -Recurse -Force
$pack = Join-Path $root 'build\TongyePack.exe'
$public = & $pack public $key
if ($LASTEXITCODE -or !$public) { throw '读取发行公钥失败。' }
[IO.File]::WriteAllText((Join-Path $destination '发行公钥.txt'), ($public -join '').Trim() + "`n", [Text.UTF8Encoding]::new($false))
$lines = Get-ChildItem -LiteralPath $destination -Recurse -File | Sort-Object FullName | ForEach-Object {
    $relative = $_.FullName.Substring($destination.Length + 1).Replace('\', '/')
    '{0}  {1}' -f (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant(), $relative
}
[IO.File]::WriteAllLines((Join-Path $destination 'SHA256SUMS.txt'), [string[]]$lines, [Text.UTF8Encoding]::new($false))
Write-Output "发布材料已生成，尚未上传。$destination"
