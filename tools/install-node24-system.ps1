#Requires -RunAsAdministrator
$ErrorActionPreference = "Stop"
$src = Join-Path $PSScriptRoot "nodejs"
$dst = "C:\Program Files\nodejs"
if (-not (Test-Path (Join-Path $src "node.exe"))) { throw "Missing $src\node.exe" }
Write-Host "Installing Node from $src -> $dst"
New-Item -ItemType Directory -Path $dst -Force | Out-Null
& robocopy $src $dst /E /IS /IT /R:2 /W:1 /NFL /NDL /NP
$code = $LASTEXITCODE
if ($code -ge 8) { throw "robocopy failed with $code" }
$ver = & "$dst\node.exe" -v
$npm = & "$dst\npm.cmd" -v
Write-Host "Installed node $ver npm $npm"
# Ensure machine PATH contains Program Files\nodejs
$machine = [Environment]::GetEnvironmentVariable("Path", "Machine")
if ($machine -notlike "*C:\Program Files\nodejs*") {
  [Environment]::SetEnvironmentVariable("Path", $machine.TrimEnd(";") + ";C:\Program Files\nodejs", "Machine")
}
Write-Host "OK. Open a new terminal and run: node -v"
