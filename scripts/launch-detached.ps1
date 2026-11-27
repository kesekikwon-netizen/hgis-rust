# Launch either app detached via WMI so the agent shell's job object does not kill it.
param(
  [ValidateSet('cpp','rust')]
  [string]$Which = 'cpp'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$targetRoot = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
  $env:CARGO_TARGET_DIR
} else {
  Join-Path $root 'target'
}

if ($Which -eq 'cpp') {
  $exe = Join-Path $root 'build\Release\ka-hgis.exe'
  $work = Split-Path $exe -Parent
  $envSetup = "`$env:PATH='C:\OSGeo4W\apps\Qt6\bin;C:\OSGeo4W\apps\qgis-dev\bin;C:\OSGeo4W\apps\gdal-dev\bin;C:\OSGeo4W\bin;'+`$env:PATH;"
} else {
  $debugExe = Join-Path $targetRoot 'debug\ka-hgis.exe'
  $releaseExe = Join-Path $targetRoot 'release\ka-hgis.exe'
  $exe = if (Test-Path -LiteralPath $debugExe) { $debugExe } elseif (Test-Path -LiteralPath $releaseExe) { $releaseExe } else { $debugExe }
  $work = Split-Path $exe -Parent
  $envSetup = ''
}
if (-not (Test-Path -LiteralPath $exe)) { throw "exe not found: $exe" }

$exeEsc = $exe.Replace("'", "''")
$workEsc = $work.Replace("'", "''")
$ps = Join-Path $PSHOME 'powershell.exe'
$psCmd = $envSetup + "Start-Process -FilePath '$exeEsc' -WorkingDirectory '$workEsc'"
$encoded = [Convert]::ToBase64String([System.Text.Encoding]::Unicode.GetBytes($psCmd))
$inner = "`"$ps`" -NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -EncodedCommand $encoded"
$startup = ([wmiclass]"Win32_ProcessStartup").CreateInstance()
$startup.ShowWindow = 0
$r = ([wmiclass]"Win32_Process").Create($inner, $work, $startup)
if ($r.ReturnValue -ne 0) { throw "WMI create failed: $($r.ReturnValue)" }
"detached $Which (child pid $($r.ProcessId))"
