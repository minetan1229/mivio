param(
  [Parameter(Mandatory = $true)]
  [string]$FfmpegDir,
  [Parameter(Mandatory = $true)]
  [string]$RunnerTemp,
  [string]$SmokeDirName = "mivio-smoke-clean",
  [string]$FfmpegCommit = "",
  [string]$AppVersion = ""
)

$ErrorActionPreference = "Stop"

function Invoke-CleanSmokeCheck {
  param(
    [Parameter(Mandatory = $true)]
    [string]$TargetDir,
    [Parameter(Mandatory = $true)]
    [string]$CleanPath,
    [Parameter(Mandatory = $true)]
    [string]$Label,
    [string]$BinaryName = "mivio.exe"
  )

  $psi = New-Object System.Diagnostics.ProcessStartInfo
  $psi.FileName = Join-Path $TargetDir $BinaryName
  $psi.Arguments = "--check-ffmpeg"
  $psi.WorkingDirectory = $TargetDir
  $psi.UseShellExecute = $false
  $psi.RedirectStandardOutput = $true
  $psi.RedirectStandardError = $true
  $psi.EnvironmentVariables["PATH"] = $CleanPath
  $proc = [System.Diagnostics.Process]::Start($psi)
  $stdout = $proc.StandardOutput.ReadToEnd()
  $stderr = $proc.StandardError.ReadToEnd()
  $proc.WaitForExit()
  if ($proc.ExitCode -ne 0) {
    throw "$Label smoke check failed (exit $($proc.ExitCode)): $stderr"
  }
  Write-Host "$Label smoke check passed: $stdout"
}

if ($AppVersion -eq "") {
  $cargoToml = Get-Content -Path "Cargo.toml" -Raw
  if ($cargoToml -match '(?ms)^\[workspace\.package\].*?^\s*version\s*=\s*"([^"]+)"') {
    $AppVersion = $Matches[1]
  } else {
    throw "Could not determine workspace.package.version from Cargo.toml"
  }
}

$stage = Join-Path $RunnerTemp "mivio-windows-x64"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
$licensesDir = Join-Path $stage "licenses"
$distDir = Join-Path $PWD "dist"
New-Item -ItemType Directory -Path $licensesDir -Force | Out-Null
New-Item -ItemType Directory -Path $distDir -Force | Out-Null

Copy-Item "target\release\mivio.exe" $stage
Copy-Item "target\release\mivio-debug.exe" $stage
Copy-Item "LICENSE" $stage
Copy-Item "THIRD_PARTY_NOTICES" $stage
Copy-Item "licenses\*" $licensesDir -Recurse -Force

$btbnLicense = Join-Path $FfmpegDir "LICENSE.txt"
if (Test-Path $btbnLicense) {
  Copy-Item $btbnLicense (Join-Path $licensesDir "FFMPEG_BTBN_LICENSE.txt")
}
ffmpeg -version | Out-File -FilePath (Join-Path $licensesDir "FFMPEG_BUILD_INFO.txt") -Encoding utf8
cargo about generate --config about.toml --target x86_64-pc-windows-msvc about.hbs -o (Join-Path $licensesDir "THIRD_PARTY_RUST_LICENSES.txt")
if (-not (Test-Path (Join-Path $licensesDir "THIRD_PARTY_RUST_LICENSES.txt"))) {
  throw "Generated Rust third-party license notice file is missing"
}

$dllPatterns = @("avformat-*.dll", "avcodec-*.dll", "avutil-*.dll", "swscale-*.dll", "swresample-*.dll")
foreach ($pattern in $dllPatterns) {
  $matches = Get-ChildItem -Path (Join-Path $FfmpegDir "bin") -Filter $pattern
  if ($matches.Count -eq 0) {
    throw "Required FFmpeg DLL not found: $pattern"
  }
  Copy-Item $matches.FullName $stage
}

$zipOut = Join-Path $distDir "mivio-windows-x64.zip"
Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zipOut -Force
if (-not (Test-Path $zipOut) -or (Get-Item $zipOut).Length -le 0) {
  throw "Portable ZIP archive was not created cleanly"
}

$smokeDir = Join-Path $RunnerTemp $SmokeDirName
if (Test-Path $smokeDir) { Remove-Item $smokeDir -Recurse -Force }
Expand-Archive -Path $zipOut -DestinationPath $smokeDir -Force
$ffmpegBin = Join-Path $FfmpegDir "bin"
$cleanPath = ($env:PATH -split ';' | Where-Object { $_ -and ($_ -ne $ffmpegBin) }) -join ';'
Invoke-CleanSmokeCheck -TargetDir $smokeDir -CleanPath $cleanPath -Label "Portable ZIP clean-environment"
Invoke-CleanSmokeCheck -TargetDir $smokeDir -CleanPath $cleanPath -Label "Portable ZIP debug binary clean-environment" -BinaryName "mivio-debug.exe"

$isccCmd = Get-Command iscc -ErrorAction SilentlyContinue
$isccPath = if ($isccCmd) {
  $isccCmd.Source
} else {
  @(
    (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
    (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe")
  ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
}
if (-not $isccPath) {
  throw "Inno Setup compiler (ISCC.exe) not found"
}

$setupOut = Join-Path $distDir "mivio-windows-x64-setup.exe"
if (Test-Path $setupOut) { Remove-Item $setupOut -Force }
& $isccPath "/DAppVersion=$AppVersion" "/DStageDir=$stage" "/DOutputDir=$distDir" "tools\mivio.iss"
if ($LASTEXITCODE -ne 0 -or -not (Test-Path $setupOut) -or (Get-Item $setupOut).Length -le 0) {
  throw "Windows installer was not created cleanly (exit $LASTEXITCODE)"
}

$debugSetupOut = Join-Path $distDir "mivio-windows-x64-debug-setup.exe"
if (Test-Path $debugSetupOut) { Remove-Item $debugSetupOut -Force }
& $isccPath "/DAppVersion=$AppVersion" "/DStageDir=$stage" "/DOutputDir=$distDir" "tools\mivio-debug.iss"
if ($LASTEXITCODE -ne 0 -or -not (Test-Path $debugSetupOut) -or (Get-Item $debugSetupOut).Length -le 0) {
  throw "Windows debug installer was not created cleanly (exit $LASTEXITCODE)"
}

$debugExeOut = Join-Path $distDir "mivio-debug.exe"
Copy-Item "target\release\mivio-debug.exe" $debugExeOut -Force

$installerSmokeDir = Join-Path $RunnerTemp "$SmokeDirName-installer"
if (Test-Path $installerSmokeDir) { Remove-Item $installerSmokeDir -Recurse -Force }
$installProc = Start-Process -FilePath $setupOut -ArgumentList @(
  "/VERYSILENT",
  "/SUPPRESSMSGBOXES",
  "/NORESTART",
  "/CURRENTUSER",
  "/NOICONS",
  "/DIR=`"$installerSmokeDir`""
) -Wait -PassThru
if ($installProc.ExitCode -ne 0) {
  throw "Silent installer smoke test failed (exit $($installProc.ExitCode))"
}
foreach ($required in @("mivio.exe", "mivio-debug.exe", "LICENSE", "THIRD_PARTY_NOTICES", "licenses\COPYING.LGPLv3", "licenses\COPYING.GPLv3", "licenses\THIRD_PARTY_RUST_LICENSES.txt")) {
  if (-not (Test-Path (Join-Path $installerSmokeDir $required))) {
    throw "Installed file missing after Inno Setup install: $required"
  }
}
Invoke-CleanSmokeCheck -TargetDir $installerSmokeDir -CleanPath $cleanPath -Label "Installer clean-environment"
Invoke-CleanSmokeCheck -TargetDir $installerSmokeDir -CleanPath $cleanPath -Label "Installer debug binary clean-environment" -BinaryName "mivio-debug.exe"

$uninstaller = Join-Path $installerSmokeDir "unins000.exe"
if (Test-Path $uninstaller) {
  $uninstProc = Start-Process -FilePath $uninstaller -ArgumentList @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART") -Wait -PassThru
  if ($uninstProc.ExitCode -ne 0) {
    throw "Silent uninstaller smoke test failed (exit $($uninstProc.ExitCode))"
  }
}
if (Test-Path $installerSmokeDir) { Remove-Item $installerSmokeDir -Recurse -Force }

if ($FfmpegCommit -ne "") {
  $ffmpegSrcName = "ffmpeg-$FfmpegCommit-source.tar.gz"
  $ffmpegSrcOut = Join-Path $distDir $ffmpegSrcName
  Invoke-WebRequest -Uri "https://github.com/FFmpeg/FFmpeg/archive/$FfmpegCommit.tar.gz" -OutFile $ffmpegSrcOut
  if (-not (Test-Path $ffmpegSrcOut) -or (Get-Item $ffmpegSrcOut).Length -le 0) {
    throw "FFmpeg corresponding source archive was not downloaded cleanly"
  }
  $setupHash = (Get-FileHash -Path $setupOut -Algorithm SHA256).Hash.ToLowerInvariant()
  $debugSetupHash = (Get-FileHash -Path $debugSetupOut -Algorithm SHA256).Hash.ToLowerInvariant()
  $debugExeHash = (Get-FileHash -Path $debugExeOut -Algorithm SHA256).Hash.ToLowerInvariant()
  $zipHash = (Get-FileHash -Path $zipOut -Algorithm SHA256).Hash.ToLowerInvariant()
  $srcHash = (Get-FileHash -Path $ffmpegSrcOut -Algorithm SHA256).Hash.ToLowerInvariant()
  @(
    "$setupHash  mivio-windows-x64-setup.exe"
    "$debugSetupHash  mivio-windows-x64-debug-setup.exe"
    "$debugExeHash  mivio-debug.exe"
    "$zipHash  mivio-windows-x64.zip"
    "$srcHash  $ffmpegSrcName"
  ) | Out-File -FilePath (Join-Path $distDir "SHA256SUMS.txt") -Encoding ascii
  Get-ChildItem $distDir
} else {
  Get-ChildItem $distDir
}
