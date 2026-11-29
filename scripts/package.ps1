param(
    [Parameter(Mandatory = $true)][string]$HubRoot,
    [Parameter(Mandatory = $true)][string]$Notes,
    [ValidateSet('x86_64-pc-windows-msvc', 'x86_64-pc-windows-gnu')]
    [string]$Target = 'x86_64-pc-windows-msvc'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$hub = (Resolve-Path -LiteralPath $HubRoot).Path
$manifestPath = Join-Path $root 'hub/manifest.json'
$manifest = Get-Content -LiteralPath $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json
$stage = Join-Path $root "dist/stage-$($manifest.version)"
$output = Join-Path $root 'dist'

Push-Location $root
try {
    $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Не удалось прочитать версию Cargo.' }
    if ($metadata.packages[0].version -cne $manifest.version) { throw 'Версии Cargo и манифеста расходятся.' }
    $previous = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    cargo build --locked --release --target $Target
    $buildCode = $LASTEXITCODE
    $ErrorActionPreference = $previous
    if ($buildCode) { throw 'Сборка Windows x64 завершилась ошибкой.' }
    New-Item -ItemType Directory -Path (Join-Path $stage 'app') -ErrorAction Stop | Out-Null
    Copy-Item -LiteralPath $manifestPath -Destination $stage
    $exe = Join-Path $metadata.target_directory "$Target/release/thodtree.exe"
    Copy-Item -LiteralPath $exe -Destination (Join-Path $stage $manifest.launch.executable)
    Copy-Item -LiteralPath (Join-Path $root 'assets/fonts/Inter-LICENSE.txt') -Destination (Join-Path $stage 'app')
    & (Join-Path $hub 'scripts/package-module.ps1') -PackageDirectory $stage `
        -Repository ThodProd/ThodTree -OutputDirectory $output -Notes $Notes
} finally {
    Pop-Location
}
