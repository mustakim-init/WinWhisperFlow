# Builds the native speech library (transcribe.cpp + ggml) into .native\transcribe.
# That folder is a prebuilt install prefix: cargo links against it when the
# TRANSCRIBE_DIR env var points there (scripts\publish.ps1 does this).
# Needs CMake and a MinGW (GNU) or MSVC compiler on PATH.
# GPU backends are detected automatically:
#   - Vulkan: built when a Vulkan SDK is found (VULKAN_SDK or the Scoop layout)
#   - CUDA:   built when an NVIDIA CUDA toolkit (nvcc) is found
# Pass -NoVulkan / -NoCuda to turn either one off.
param(
    [switch]$NoVulkan,
    [switch]$NoCuda
)
$ErrorActionPreference = "Stop"
$ProjectRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$Prefix = Join-Path $ProjectRoot ".native\transcribe"
$BuildDir = Join-Path $ProjectRoot "target\native-build"
Set-Location $ProjectRoot

$PathCandidates = @(
    "$env:LOCALAPPDATA\WinWhisperFlow\tools\cmake\cmake-3.31.6-windows-x86_64\bin",
    "D:\Softwares\Scoop-Apps\apps\mingw\current\bin",
    "C:\msys64\mingw64\bin"
)
foreach ($dir in $PathCandidates) {
    if ((Test-Path $dir) -and ($env:PATH -notlike "*$dir*")) {
        $env:PATH = "$dir;$env:PATH"
    }
}

$Cmake = (Get-Command cmake -ErrorAction SilentlyContinue).Source
if (-not $Cmake) {
    throw "CMake was not found. Install CMake or add it to PATH, then run this script again."
}

# Locate the transcribe-cpp-sys crate sources (cmd avoids PowerShell treating
# cargo's stderr progress lines as fatal errors).
$metaJson = cmd /c "cargo metadata --format-version 1 2>nul"
if (-not $metaJson) {
    throw "cargo metadata failed. Run this script from the project root with Rust installed."
}
$depMeta = $metaJson | ConvertFrom-Json
$sysPkg = $depMeta.packages | Where-Object { $_.name -eq "transcribe-cpp-sys" } | Select-Object -First 1
if (-not $sysPkg) {
    throw "transcribe-cpp-sys was not found in the cargo metadata."
}
$SysSrc = Split-Path $sysPkg.manifest_path -Parent

$Generator = "MinGW Makefiles"
if (-not (Get-Command mingw32-make -ErrorAction SilentlyContinue) -and -not (Get-Command make -ErrorAction SilentlyContinue)) {
    if (-not $env:VisualStudioVersion) {
        throw "No MinGW make or MSVC environment was found. Open a Developer PowerShell for MSVC or add MinGW to PATH."
    }
    $Generator = "Visual Studio 17 2022"
}

# --- Vulkan SDK detection -------------------------------------------------
$VulkanSdk = $env:VULKAN_SDK
if (-not $VulkanSdk -or -not (Test-Path $VulkanSdk)) {
    foreach ($cand in @("D:\Softwares\Scoop-Apps\apps\vulkan\current", "C:\VulkanSDK\1.3.296.0", "C:\VulkanSDK\1.3.280.0")) {
        if (Test-Path $cand) { $VulkanSdk = $cand; break }
    }
}
$UseVulkan = $false
if (-not $NoVulkan -and $VulkanSdk -and (Test-Path $VulkanSdk)) {
    $env:VULKAN_SDK = $VulkanSdk
    if ($env:PATH -notlike "*$VulkanSdk\Bin*") {
        $env:PATH = "$VulkanSdk\Bin;$env:PATH"
    }
    $UseVulkan = $true
    Write-Host "Vulkan SDK found at $VulkanSdk - building the Vulkan (GPU) backend."
} else {
    Write-Host "No Vulkan SDK found - building CPU only. Install the Vulkan SDK to enable AMD/Intel/NVIDIA GPU acceleration."
}

# SPIRV-Headers config + GNU import library for vulkan-1.dll (the Windows
# Vulkan SDK ships vulkan-1.lib only; GNU ld needs libvulkan-1.a).
$VkCmake = Join-Path $ProjectRoot ".native\vulkan-cmake"
if ($UseVulkan) {
    $SpirvDir = Join-Path $VkCmake "SPIRV-Headers"
    New-Item -ItemType Directory -Force -Path $SpirvDir | Out-Null
    $SpirvConfig = Join-Path $SpirvDir "SPIRV-HeadersConfig.cmake"
    if (-not (Test-Path $SpirvConfig)) {
        @'
# Minimal package config for the header-only SPIRV-Headers shipped inside the Vulkan SDK.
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
    $LibDir = Join-Path $VkCmake "lib"
    New-Item -ItemType Directory -Force -Path $LibDir | Out-Null
    $VkImportLib = Join-Path $LibDir "libvulkan-1.a"
    if ($Generator -eq "MinGW Makefiles" -and -not (Test-Path $VkImportLib)) {
        $Dll = Join-Path $env:SystemRoot "System32\vulkan-1.dll"
        $Gendef = (Get-Command gendef -ErrorAction SilentlyContinue).Source
        $Dlltool = (Get-Command dlltool -ErrorAction SilentlyContinue).Source
        if ((Test-Path $Dll) -and $Gendef -and $Dlltool) {
            $tmp = Join-Path $env:TEMP "wwf-vulkan-import"
            New-Item -ItemType Directory -Force -Path $tmp | Out-Null
            & $Gendef - "$Dll" 2>$null | Out-Null
            Push-Location $tmp
            & $Gendef "$Dll" 2>$null | Out-Null
            & $Dlltool -d "vulkan-1.def" -l $VkImportLib 2>$null | Out-Null
            Pop-Location
        }
    }
}

# --- CUDA detection -------------------------------------------------------
$Nvcc = Get-Command nvcc -ErrorAction SilentlyContinue
$UseCuda = $false
if (-not $NoCuda -and $Nvcc) {
    $UseCuda = $true
    Write-Host "CUDA toolkit found at $($Nvcc.Source) - building the CUDA (NVIDIA GPU) backend."
} else {
    Write-Host "No CUDA toolkit (nvcc) found - skipping the CUDA backend."
}

Write-Host "Building native speech engine from $SysSrc ..."
$argsList = @(
    "-S", $SysSrc, "-B", $BuildDir, "-G", $Generator,
    "-DCMAKE_BUILD_TYPE=Release",
    "-DTRANSCRIBE_INSTALL=ON",
    "-DTRANSCRIBE_BUILD_TESTS=OFF",
    "-DTRANSCRIBE_BUILD_EXAMPLES=OFF",
    "-DTRANSCRIBE_BUILD_TOOLS=OFF",
    "-DTRANSCRIBE_BUILD_SHARED=OFF",
    "-DTRANSCRIBE_USE_OPENMP=OFF",
    "-DTRANSCRIBE_USE_SYSTEM_BLAS=OFF",
    "-DGGML_NATIVE=OFF", "-DGGML_AVX=ON", "-DGGML_AVX2=ON", "-DGGML_FMA=ON", "-DGGML_F16C=ON", "-DGGML_BMI2=ON",
    "-DTRANSCRIBE_VULKAN=$($UseVulkan.ToString().ToUpper())",
    "-DTRANSCRIBE_CUDA=$($UseCuda.ToString().ToUpper())"
)
if ($UseVulkan) {
    $argsList += "-DCMAKE_PREFIX_PATH=$VkCmake;$VulkanSdk"
    if ($Generator -eq "MinGW Makefiles") {
        $argsList += "-DVulkan_LIBRARY=$(Join-Path $VkCmake 'lib\libvulkan-1.a')"
        $argsList += "-DCMAKE_EXE_LINKER_FLAGS=-static-libstdc++ -static-libgcc"
    }
}
& $Cmake @argsList
if ($LASTEXITCODE -ne 0) {
    throw "CMake configure failed with exit code $LASTEXITCODE."
}

& $Cmake --build $BuildDir --config Release --parallel
if ($LASTEXITCODE -ne 0) {
    throw "CMake build failed with exit code $LASTEXITCODE."
}

if (Test-Path $Prefix) {
    Remove-Item $Prefix -Recurse -Force
}
& $Cmake --install $BuildDir --config Release --prefix $Prefix
if ($LASTEXITCODE -ne 0) {
    throw "CMake install failed with exit code $LASTEXITCODE."
}

# GNU ld looks for lib<name>.a, but ggml's CMake writes ggml.a, ggml-cpu.a and
# ggml-base.a. Add lib-prefixed copies so the manifest's library names resolve.
$LibOut = Join-Path $Prefix "lib"
Get-ChildItem $LibOut -Filter "*.a" | Where-Object { $_.Name -notlike "lib*" } | ForEach-Object {
    $copy = Join-Path $LibOut ("lib" + $_.Name)
    if (-not (Test-Path $copy)) {
        Copy-Item $_.FullName $copy
    }
}
# The manifest lists vulkan-1 as a system library; GNU ld finds libvulkan-1.a.
if ($UseVulkan -and $Generator -eq "MinGW Makefiles") {
    $vkLib = Join-Path $VkCmake "lib\libvulkan-1.a"
    if ((Test-Path $vkLib) -and -not (Test-Path (Join-Path $LibOut "libvulkan-1.a"))) {
        Copy-Item $vkLib (Join-Path $LibOut "libvulkan-1.a")
    }
}

Write-Host ""
Write-Host "Native speech engine ready in $Prefix (Vulkan=$UseVulkan, CUDA=$UseCuda)"
