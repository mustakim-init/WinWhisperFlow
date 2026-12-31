$ErrorActionPreference = "Stop"
$ProjectRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$PublishDir = Join-Path $ProjectRoot "artifacts\publish\WinWhisperFlow"
$ZipPath = Join-Path $ProjectRoot "artifacts\WinWhisperFlow-portable.zip"

Set-Location $ProjectRoot

# Portable x64 CPU baseline for source builds (the prebuilt prefix already has
# its own flags). Kept out of .cargo/config.toml so non-Windows/non-x64 builds
# are not given x86-only CMake options.
if (-not $env:CMAKE_ARGS) {
    $env:CMAKE_ARGS = "-DGGML_NATIVE=OFF -DGGML_AVX=ON -DGGML_AVX2=ON -DGGML_FMA=ON -DGGML_F16C=ON -DGGML_BMI2=ON"
}

# The GNU toolchain needs its linker tools on PATH.
$MingwCandidates = @(
    "D:\Softwares\Scoop-Apps\apps\mingw\current\bin",
    "C:\msys64\mingw64\bin"
)
foreach ($dir in $MingwCandidates) {
    if ((Test-Path $dir) -and ($env:PATH -notlike "*$dir*")) {
        $env:PATH = "$dir;$env:PATH"
    }
}

# Vulkan SDK (optional): enables the GPU backend for source builds. With a
# prebuilt .native\transcribe prefix the prefix already decides the backends.
$VulkanSdk = $env:VULKAN_SDK
if (-not $VulkanSdk -or -not (Test-Path $VulkanSdk)) {
    foreach ($cand in @("D:\Softwares\Scoop-Apps\apps\vulkan\current", "C:\VulkanSDK\1.3.296.0", "C:\VulkanSDK\1.3.280.0")) {
        if (Test-Path $cand) { $VulkanSdk = $cand; break }
    }
}
if ($VulkanSdk -and (Test-Path $VulkanSdk)) {
    $env:VULKAN_SDK = $VulkanSdk
    if ($env:PATH -notlike "*$VulkanSdk\Bin*") {
        $env:PATH = "$VulkanSdk\Bin;$env:PATH"
    }
    # MSVC's link.exe resolves the `vulkan-1` system lib from LIB, and extracted
    # (portable) SDKs do not register their Lib dir there.
    $VkLibDir = Join-Path $VulkanSdk "Lib"
    if ((Test-Path $VkLibDir) -and ($env:LIB -notlike "*$VkLibDir*")) {
        $env:LIB = if ($env:LIB) { "$VkLibDir;$env:LIB" } else { $VkLibDir }
    }
}

$NativePrefix = Join-Path $ProjectRoot ".native\transcribe"
$NativeManifest = Join-Path $NativePrefix "lib\transcribe-link.json"
if (-not (Test-Path $NativeManifest)) {
    $hostLine = (rustc -vV | Select-String -Pattern "^host:").ToString()
    if ($hostLine -like "*windows-gnu*") {
        & (Join-Path $ProjectRoot "scripts\build-native.ps1")
    } else {
        # MSVC builds the vendored C++ sources directly; no prefix is needed.
        # Point CMake at the SPIRV-Headers config so ggml-vulkan configures.
        if ($env:VULKAN_SDK) {
            $VkCmake = Join-Path $ProjectRoot ".native\vulkan-cmake"
            $SpirvDir = Join-Path $VkCmake "SPIRV-Headers"
            New-Item -ItemType Directory -Force -Path $SpirvDir | Out-Null
            $SpirvConfig = Join-Path $SpirvDir "SPIRV-HeadersConfig.cmake"
            if (-not (Test-Path $SpirvConfig)) {
                @'
set(_spirv_inc "$ENV{VULKAN_SDK}/Include/spirv-headers")
if(NOT EXISTS "${_spirv_inc}/spirv.hpp")
  set(_spirv_inc "$ENV{VULKAN_SDK}/Include")
endif()
if(NOT TARGET SPIRV-Headers::SPIRV-Headers)
  add_library(SPIRV-Headers::SPIRV-Headers INTERFACE IMPORTED)
  set_target_properties(SPIRV-Headers::SPIRV-Headers PROPERTIES
    INTERFACE_INCLUDE_DIRECTORIES "${_spirv_inc}")
endif()
set(SPIRV-Headers_FOUND TRUE)
'@ | Set-Content -Path $SpirvConfig -Encoding ASCII
            }
            $env:CMAKE_PREFIX_PATH = "$VkCmake;$($env:VULKAN_SDK)"
        }
        Write-Host "Building the speech engine from source (no prebuilt found)..."
    }
}
if (Test-Path $NativeManifest) {
    $env:TRANSCRIBE_DIR = $NativePrefix
}

# ONNX Runtime (for the Music tab vocal separator): ship onnxruntime.dll next
# to the exe. Uses a cached copy from tools\ort, downloads it once if missing.
function Get-OnnxRuntimeDll {
    $ortDir = Join-Path $env:LOCALAPPDATA "WinWhisperFlow\tools\ort"
    $candidates = @(
        (Join-Path $ortDir "onnxruntime.dll"),
        (Join-Path $ortDir "onnxruntime-win-x64-1.32.0\lib\onnxruntime.dll")
    )
    foreach ($c in $candidates) {
        if (Test-Path $c) { return $c }
    }
    New-Item -ItemType Directory -Force -Path $ortDir | Out-Null
    $zip = Join-Path $ortDir "ort.zip"
    $url = "https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-win-x64-1.32.0.zip"
    Write-Host "Downloading ONNX Runtime 1.32.0..."
    Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing
    Expand-Archive -Path $zip -DestinationPath $ortDir -Force
    $dll = Join-Path $ortDir "onnxruntime-win-x64-1.32.0\lib\onnxruntime.dll"
    if (-not (Test-Path $dll)) {
        throw "onnxruntime.dll was not found in the ONNX Runtime archive."
    }
    Copy-Item $dll (Join-Path $ortDir "onnxruntime.dll") -Force
    return (Join-Path $ortDir "onnxruntime.dll")
}
$OrtDll = Get-OnnxRuntimeDll

Write-Host "Building pure-Rust WinWhisperFlow release..."
cargo build --release --locked
if ($LASTEXITCODE -ne 0) {
    throw "cargo build --release failed with exit code $LASTEXITCODE."
}

if (Test-Path $PublishDir) {
    Remove-Item $PublishDir -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $PublishDir | Out-Null

Copy-Item (Join-Path $ProjectRoot "target\release\WinWhisperFlow.exe") $PublishDir
Copy-Item $OrtDll (Join-Path $PublishDir "onnxruntime.dll")
Copy-Item (Join-Path $ProjectRoot "Icon.ico") $PublishDir
Copy-Item (Join-Path $ProjectRoot "Icon.png") $PublishDir
if (Test-Path (Join-Path $ProjectRoot "Sfx")) {
    Copy-Item (Join-Path $ProjectRoot "Sfx") (Join-Path $PublishDir "Sfx") -Recurse
}

$AssetsDir = Join-Path $PublishDir "assets"
New-Item -ItemType Directory -Force -Path $AssetsDir | Out-Null
Copy-Item (Join-Path $ProjectRoot "assets\*") $AssetsDir -Recurse

# Give the local app the same ONNX Runtime so the Music tab works from target\release.
Copy-Item $OrtDll (Join-Path $ProjectRoot "target\release\onnxruntime.dll") -Force

if (Test-Path $ZipPath) {
    Remove-Item $ZipPath -Force
}
New-Item -ItemType Directory -Force -Path (Split-Path $ZipPath) | Out-Null
Compress-Archive -Path (Join-Path $PublishDir "*") -DestinationPath $ZipPath

Write-Host ""
Write-Host "Portable build created (Rust + GPUI, CPU/GPU speech, ONNX vocal separator, no Python / no FFmpeg / no .NET):"
Write-Host $ZipPath
