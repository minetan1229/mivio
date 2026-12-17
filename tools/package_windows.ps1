param(
  [Parameter(Mandatory = $true)]
  [string]$FfmpegDir,
  [Parameter(Mandatory = $true)]
  [string]$RunnerTemp,
  [string]$SmokeDirName = "mivio-smoke-clean",
  [string]$FfmpegCommit = ""
)

$ErrorActionPreference = "Stop"

$stage = Join-Path $RunnerTemp "mivio-windows-x64"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
$licensesDir = Join-Path $stage "licenses"
$distDir = Join-Path $PWD "dist"
New-Item -ItemType Directory -Path $licensesDir -Force | Out-Null
New-Item -ItemType Directory -Path $distDir -Force | Out-Null

Copy-Item "target\release\mivio.exe" $stage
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
$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = Join-Path $smokeDir "mivio.exe"
$psi.Arguments = "--check-ffmpeg"
$psi.WorkingDirectory = $smokeDir
$psi.UseShellExecute = $false
$psi.RedirectStandardOutput = $true
$psi.RedirectStandardError = $true
$psi.EnvironmentVariables["PATH"] = $cleanPath
$proc = [System.Diagnostics.Process]::Start($psi)
$stdout = $proc.StandardOutput.ReadToEnd()
$stderr = $proc.StandardError.ReadToEnd()
$proc.WaitForExit()
if ($proc.ExitCode -ne 0) {
  throw "Clean-environment smoke check failed (exit $($proc.ExitCode)): $stderr"
}
Write-Host "Clean-environment smoke check passed: $stdout"

if ($FfmpegCommit -ne "") {
  $ffmpegSrcName = "ffmpeg-$FfmpegCommit-source.tar.gz"
  $ffmpegSrcOut = Join-Path $distDir $ffmpegSrcName
  Invoke-WebRequest -Uri "https://github.com/FFmpeg/FFmpeg/archive/$FfmpegCommit.tar.gz" -OutFile $ffmpegSrcOut
  if (-not (Test-Path $ffmpegSrcOut) -or (Get-Item $ffmpegSrcOut).Length -le 0) {
    throw "FFmpeg corresponding source archive was not downloaded cleanly"
  }
  $zipHash = (Get-FileHash -Path $zipOut -Algorithm SHA256).Hash.ToLowerInvariant()
  $srcHash = (Get-FileHash -Path $ffmpegSrcOut -Algorithm SHA256).Hash.ToLowerInvariant()
  @(
    "$zipHash  mivio-windows-x64.zip"
    "$srcHash  $ffmpegSrcName"
  ) | Out-File -FilePath (Join-Path $distDir "SHA256SUMS.txt") -Encoding ascii
  Get-ChildItem $distDir
} else {
  Get-ChildItem $stage -Recurse
}
