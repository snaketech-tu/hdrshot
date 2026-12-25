<#
.SYNOPSIS
Builds the Microsoft Store package of hdrshot.

.DESCRIPTION
Makes an .msix for each architecture given, from a folder that holds its
hdrshot.exe (the app) and hdrshot-cli.exe, and bundles them into one
.msixbundle to upload in Partner Center. The Store signs the package, so
nothing here is signed. Needs makeappx.exe and makepri.exe from the
Windows SDK, which GitHub's Windows runners have.

.EXAMPLE
packaging/msix/build.ps1 -Version 2.11.0 -X64 out/x64 -Arm64 out/arm64 -Out store
#>
param(
    [Parameter(Mandatory)] [string] $Version,
    [string] $X64,
    [string] $Arm64,
    [Parameter(Mandatory)] [string] $Out
)

$ErrorActionPreference = 'Stop'

# The Store wants four parts and keeps the last one at 0.
$Version = $Version.TrimStart('v')
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must look like 2.10.1, not $Version" }
$full = "$Version.0"

# The newest SDK's x64 tools.
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $sdk) { throw 'makeappx.exe not found; install the Windows SDK' }
$makeappx = $sdk.FullName
$makepri = Join-Path $sdk.DirectoryName 'makepri.exe'

$here = $PSScriptRoot
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$packages = Join-Path $Out 'packages'
Remove-Item -Recurse -Force $packages -ErrorAction SilentlyContinue
New-Item -ItemType Directory $packages | Out-Null

$arches = @{ x64 = $X64; arm64 = $Arm64 }.GetEnumerator() | Where-Object Value
if (-not $arches) { throw 'Give -X64, -Arm64 or both' }

foreach ($arch in $arches) {
    $name = $arch.Key
    $layout = Join-Path $Out "layout-$name"
    Remove-Item -Recurse -Force $layout -ErrorAction SilentlyContinue
    New-Item -ItemType Directory $layout | Out-Null
    foreach ($exe in 'hdrshot.exe', 'hdrshot-cli.exe') {
        Copy-Item (Join-Path $arch.Value $exe) $layout
    }
    Copy-Item -Recurse (Join-Path $here 'Assets') $layout
    (Get-Content -Raw (Join-Path $here 'AppxManifest.xml')).
        Replace('$VERSION$', $full).Replace('$ARCH$', $name) |
        Set-Content -NoNewline -Encoding utf8 (Join-Path $layout 'AppxManifest.xml')

    # resources.pri lets Windows pick the logo for each size and scale.
    $config = Join-Path $Out 'priconfig.xml'
    & $makepri createconfig /cf $config /dq en-US /pv 10.0.0 /o | Out-Null
    if ($LASTEXITCODE) { throw "makepri createconfig failed ($LASTEXITCODE)" }
    & $makepri new /pr $layout /cf $config /mn (Join-Path $layout 'AppxManifest.xml') `
        /of (Join-Path $layout 'resources.pri') /o | Out-Null
    if ($LASTEXITCODE) { throw "makepri new failed ($LASTEXITCODE)" }

    $msix = Join-Path $packages "hdrshot_${full}_$name.msix"
    & $makeappx pack /d $layout /p $msix /o
    if ($LASTEXITCODE) { throw "makeappx pack failed for $name ($LASTEXITCODE)" }
}

$bundle = Join-Path $Out "hdrshot_$full.msixbundle"
& $makeappx bundle /d $packages /p $bundle /bv $full /o
if ($LASTEXITCODE) { throw "makeappx bundle failed ($LASTEXITCODE)" }
Write-Output $bundle
