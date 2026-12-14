<#
.SYNOPSIS
    构建 Novelink 的 Android 外壳（可选先编 Rust 原生库）。

.DESCRIPTION
    1) （可选）用 cargo + NDK 27 交叉编译 kn-android，产出 libnovelink_core.so；
    2) 调 android/gradlew.bat 把 .so 搬进 jniLibs 并打出 APK。

    只读 rust/ 源码、不改它；产物写到 rust/target/<triple>/（cargo 的标准位置）。

.PARAMETER Abi
    要编的 ABI：arm64-v8a | x86_64 | all（默认 all）。

.PARAMETER Release
    打 release 变体（默认 debug）。

.PARAMETER SkipRust
    跳过 cargo，直接用已有的 libnovelink_core.so 打 APK。

.EXAMPLE
    .\scripts\build-android.ps1
    .\scripts\build-android.ps1 -Abi x86_64 -Release
#>
[CmdletBinding()]
param(
    [ValidateSet('arm64-v8a', 'x86_64', 'all')]
    [string]$Abi = 'all',

    [switch]$Release,

    [switch]$SkipRust
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

# ---------------------------------------------------------------- 路径常量

$NovelinkRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$RustDir     = Join-Path $NovelinkRoot 'rust'
$AndroidDir  = Join-Path $NovelinkRoot 'android'
$TmpDir      = Join-Path $NovelinkRoot 'build-tmp'

$JdkHome = 'D:\jdk21\jdk-21.0.13.1+2'
$SdkRoot = 'D:\AndroidSDK'
$NdkVer  = '27.2.12479018'
$NdkBin  = Join-Path $SdkRoot "ndk\$NdkVer\toolchains\llvm\prebuilt\windows-x86_64\bin"
$CargoBin = Join-Path $env:USERPROFILE '.cargo\bin'

# ABI -> Rust target triple
$TargetMap = [ordered]@{
    'arm64-v8a' = 'aarch64-linux-android'
    'x86_64'    = 'x86_64-linux-android'
}

$SelectedAbis = if ($Abi -eq 'all') { @('arm64-v8a', 'x86_64') } else { @($Abi) }

function Write-Step([string]$Message) {
    Write-Host ''
    Write-Host "=== $Message ===" -ForegroundColor Cyan
}

# ---------------------------------------------------------------- 前置检查

Write-Step '环境检查'

if (-not (Test-Path $JdkHome)) { throw "找不到 JDK：$JdkHome" }
if (-not (Test-Path $SdkRoot)) { throw "找不到 Android SDK：$SdkRoot" }
if (-not (Test-Path $AndroidDir)) { throw "找不到 android/ 工程：$AndroidDir" }

$env:JAVA_HOME = $JdkHome
$env:ANDROID_HOME = $SdkRoot
$env:ANDROID_SDK_ROOT = $SdkRoot

# TMP/TEMP 一定要指到工程内、且保证可写：
# 默认的 %TMP% 在沙箱/受限环境里会让 ring 的 C 编译报
# "unable to make temporary file: Permission denied"。
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null
$env:TMP    = $TmpDir
$env:TEMP   = $TmpDir
$env:TMPDIR = $TmpDir

# cargo 与 NDK 的 wrapper 必须在 PATH 上。
$env:PATH = "$NdkBin;$CargoBin;$env:PATH"

Write-Host "Novelink   : $NovelinkRoot"
Write-Host "JDK       : $env:JAVA_HOME"
Write-Host "SDK       : $env:ANDROID_HOME"
Write-Host "NDK bin   : $NdkBin"
Write-Host "TMP       : $env:TMP"
Write-Host "ABI       : $($SelectedAbis -join ', ')"
Write-Host "Variant   : $(if ($Release) {'release'} else {'debug'})"

# ---------------------------------------------------------------- Rust 编译

if (-not $SkipRust) {
    Write-Step '编译 Rust 原生库'

    if (-not (Test-Path $NdkBin)) {
        throw "找不到 NDK 工具链目录：$NdkBin"
    }

    $cargo = Get-Command cargo -ErrorAction SilentlyContinue
    if (-not $cargo) {
        throw "PATH 里没有 cargo（预期在 $CargoBin）"
    }
    Write-Host "cargo     : $($cargo.Source)"

    Push-Location $RustDir
    try {
        # GNU Rust 在 Windows 上生成导入库时需要 dlltool。NDK 自带的 LLVM 版本
        # 无需另装 MinGW 的 as.exe，且不会改变系统 PATH。
        $dlltool = Join-Path $NdkBin 'llvm-dlltool.exe'
        if (Test-Path $dlltool) {
            Copy-Item -LiteralPath $dlltool -Destination (Join-Path $TmpDir 'dlltool.exe') -Force
            $env:PATH = "$TmpDir;$env:PATH"
        }
        $env:ANDROID_NDK_HOME = Join-Path $SdkRoot "ndk\$NdkVer"
        $env:ANDROID_NDK = $env:ANDROID_NDK_HOME
        $env:CMAKE_TOOLCHAIN_FILE = Join-Path $env:ANDROID_NDK_HOME 'build\cmake\android.toolchain.cmake'
        $env:PATH = "$SdkRoot\cmake\3.22.1\bin;$env:PATH"
        $env:CMAKE_GENERATOR = 'Ninja'
        $env:ANDROID_PLATFORM = 'android-24'
        foreach ($a in $SelectedAbis) {
            $env:ANDROID_ABI = $a
            $triple = $TargetMap[$a]
            Write-Host ''
            Write-Host "--- $a ($triple) ---" -ForegroundColor Yellow

            # NDK 的 clang wrapper 名字带 API 级别后缀（minSdk 24）。
            $clang = Join-Path $NdkBin 'aarch64-linux-android24-clang.cmd'
            if ($triple -eq 'x86_64-linux-android') {
                $clang = Join-Path $NdkBin 'x86_64-linux-android24-clang.cmd'
            }
            $ar = Join-Path $NdkBin 'llvm-ar.exe'
            if (-not (Test-Path $ar)) { $ar = Join-Path $NdkBin 'llvm-ar' }

            if (-not (Test-Path $clang)) { throw "找不到 linker wrapper：$clang" }

            # cc-rs 认 CC_<target-with-underscores>；cargo 认 CARGO_TARGET_<TARGET>_LINKER。
            $ccKey = "CC_$($triple -replace '-', '_')"
            $arKey = "AR_$($triple -replace '-', '_')"
            $linkerKey = "CARGO_TARGET_$($triple.ToUpper() -replace '-', '_')_LINKER"

            Set-Item -Path "env:$ccKey"     -Value $clang
            Set-Item -Path "env:$arKey"     -Value $ar
            Set-Item -Path "env:$linkerKey" -Value $clang

            Write-Host "$ccKey = $clang"
            Write-Host "$arKey = $ar"
            Write-Host "$linkerKey = $clang"

            & cargo build --release --target $triple -p kn-android
            if ($LASTEXITCODE -ne 0) {
                throw "cargo build 失败（$triple），退出码 $LASTEXITCODE"
            }
        }
    } finally {
        Pop-Location
    }
} else {
    Write-Host ''
    Write-Host '已指定 -SkipRust：跳过 cargo，直接打包现有 .so' -ForegroundColor Yellow
}

# ---------------------------------------------------------------- Gradle 打包

Write-Step '打包 APK'

$gradleTask = if ($Release) { ':app:assembleRelease' } else { ':app:assembleDebug' }
$variant   = if ($Release) { 'release' } else { 'debug' }

Push-Location $AndroidDir
try {
    & .\gradlew.bat --no-daemon "-PnovelinkAbi=$Abi" $gradleTask
    if ($LASTEXITCODE -ne 0) {
        throw "Gradle 失败（$gradleTask），退出码 $LASTEXITCODE"
    }
} finally {
    Pop-Location
}

# ---------------------------------------------------------------- 结果

Write-Step '产物'

$apkDir = Join-Path $AndroidDir "app\build\outputs\apk\$variant"
$apks = Get-ChildItem $apkDir -Filter '*.apk' -ErrorAction SilentlyContinue

if (-not $apks) {
    throw "没有在 $apkDir 找到 APK"
}

foreach ($apk in $apks) {
    Write-Host ''
    Write-Host "APK: $($apk.FullName)" -ForegroundColor Green
    Write-Host ("     大小 {0:N2} MB" -f ($apk.Length / 1MB))
}
