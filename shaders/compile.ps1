# Use GPUI's precompiled shader input. Never modify the shared Cargo registry.
param([string]$Target)
$ErrorActionPreference = 'Stop'
$registry = Join-Path $env:CARGO_HOME 'registry\src'
$source = Get-ChildItem -Path "$registry\*\gpui_renderer_d3d11-0.3.0\src\shaders.hlsl" -File |
    Where-Object { (Get-FileHash -LiteralPath $_.FullName).Hash -eq '2AD091DC17A94084F160656F1BEDD7FB76DBE0691E6A2908BD952CD94695B8E2' } |
    Select-Object -First 1
if (!$source) { throw '需要本地锁定版本的 GPUI D3D11 着色器。升级依赖后须复核圆角接口。' }
$extension = Join-Path $PSScriptRoot 'corners.hlsl'
$key = (Get-FileHash -LiteralPath $extension).Hash.Substring(0,12) + (Get-FileHash -LiteralPath $PSCommandPath).Hash.Substring(0,12)
$out = Join-Path $Target "tongye-shaders\$key"
$modules = 'quad','opaque_quad','shadow','path_tile','underline','monochrome_sprite','subpixel_sprite','polychrome_sprite'
$shader = Join-Path $out 'shaders.hlsl'
if (!(Test-Path -LiteralPath "$out\complete")) {
    New-Item -ItemType Directory -Path $out -Force | Out-Null
    $src = [IO.File]::ReadAllText($source.FullName)
    $anchor = 'float quad_sdf(float2 pt'
    $src = $src.Replace($anchor, [IO.File]::ReadAllText($extension) + $anchor)
    $src = $src.Replace('quad_sdf_impl(corner_center_to_point, corner_radius);', 'continuous_quad(corner_to_point, corner_radius, half_size);')
    $src = $src.Replace('corner_center_to_point.x >= 0.0 &&','corner_to_point.x + corner_reach(corner_radius, half_size) >= 0.0 &&')
    $src = $src.Replace('corner_center_to_point.y >= 0.0;', 'corner_to_point.y + corner_reach(corner_radius, half_size) >= 0.0;')
    # Uniform borders follow the same level sets as the outer edge.
    $src = $src.Replace('if (corner_center_to_point.x <= 0.0 || corner_center_to_point.y <= 0.0) {','if (reduced_border.x == reduced_border.y) { inner_sdf = -(outer_sdf + reduced_border.x); } else if (corner_center_to_point.x <= 0.0 || corner_center_to_point.y <= 0.0) {')
    [IO.File]::WriteAllText($shader,$src,[Text.UTF8Encoding]::new($false))
    foreach ($module in $modules) {
        foreach ($stage in 'vs','ps') {
            $suffix = if ($stage -eq 'vs') { 'vertex' } else { 'fragment' }
            & $env:GPUI_FXC_PATH /nologo /T "$($stage)_4_1" /E "$($module)_$suffix" /Fo "$out\$($module)_$stage.cso" /O3 $shader
            if ($LASTEXITCODE) { throw "编译 $module $stage 失败" }
        }
    }
    New-Item -ItemType File -Path "$out\complete" | Out-Null
}
$env:GPUI_SHADERS_DIR = $out
