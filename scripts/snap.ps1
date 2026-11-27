param(
  [ValidateSet('cpp','rust')]
  [string]$Which = 'rust',
  [string]$Out = '',
  [int]$Width = 1500,
  [int]$Height = 900,
  [string]$Cmd = '',
  [int]$WaitMs = 1800
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$targetRoot = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
  $env:CARGO_TARGET_DIR
} else {
  Join-Path $root 'target'
}
if ([string]::IsNullOrWhiteSpace($Out)) {
  $Out = Join-Path $targetRoot 'shots\out.png'
}
Add-Type -AssemblyName System.Drawing
if (-not ('SNAP' -as [type])) {
  Add-Type @"
using System;
using System.Runtime.InteropServices;
public class SNAP {
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int ht, bool repaint);
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();

  public static void Raise(IntPtr h) {
    if (IsIconic(h)) ShowWindow(h, 9);
    SetWindowPos(h, (IntPtr)(-1), 0, 0, 0, 0, 0x0001 | 0x0002);
    SetWindowPos(h, (IntPtr)(-2), 0, 0, 0, 0, 0x0001 | 0x0002);
    BringWindowToTop(h);
    SetForegroundWindow(h);
  }
}
"@ -ReferencedAssemblies System.Drawing
}
$rawExpected = if ($Which -eq 'cpp') {
  @((Join-Path $root 'build\Release\ka-hgis.exe'))
} else {
  @(
    (Join-Path $targetRoot 'debug\ka-hgis.exe'),
    (Join-Path $targetRoot 'release\ka-hgis.exe'),
    (Join-Path $root 'target\debug\ka-hgis.exe'),
    (Join-Path $root 'target\release\ka-hgis.exe')
  )
}
$expectedPaths = $rawExpected | ForEach-Object { [System.IO.Path]::GetFullPath($_) }

$p = Get-Process ka-hgis -ErrorAction SilentlyContinue |
     Where-Object {
       $_.MainWindowHandle -ne 0 -and $_.Path -and (
         $expectedPaths -contains ([System.IO.Path]::GetFullPath($_.Path))
       )
     } | Select-Object -First 1
if (-not $p) { throw "$Which app not running" }
$h = $p.MainWindowHandle

[SNAP]::Raise($h)
Start-Sleep -Milliseconds 400
[void][SNAP]::MoveWindow($h, 0, 0, $Width, $Height, $true)
[SNAP]::Raise($h)
Start-Sleep -Milliseconds 1000

if ($Cmd) {
  $cmdPath = Join-Path $env:TEMP 'ka_hgis_debug_cmd.txt'
  $cmdDir = Split-Path $cmdPath -Parent
  if ($cmdDir -and -not (Test-Path -LiteralPath $cmdDir)) { New-Item -ItemType Directory -Force -Path $cmdDir | Out-Null }
  Set-Content -LiteralPath $cmdPath -Value $Cmd -Encoding utf8 -NoNewline
  [SNAP]::Raise($h)
  Start-Sleep -Milliseconds $WaitMs
  [SNAP]::Raise($h)
  Start-Sleep -Milliseconds 800
}

$full = if ([System.IO.Path]::IsPathRooted($Out)) { $Out } else { Join-Path $root $Out }
$dir = Split-Path $full -Parent
if ($dir -and -not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }

$r = New-Object SNAP+RECT
[void][SNAP]::GetWindowRect($h, [ref]$r)
$w = $r.R - $r.L; $hh = $r.B - $r.T
$bmp = New-Object System.Drawing.Bitmap $w, $hh
$g = [System.Drawing.Graphics]::FromImage($bmp)
$mode = 'screen'
if ($Which -eq 'cpp') {
  $hdc = $g.GetHdc(); [void][SNAP]::PrintWindow($h, $hdc, 2); $g.ReleaseHdc($hdc); $mode = 'print'
} else {
  $g.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size)
}
$g.Dispose()
$bmp.Save($full, [System.Drawing.Imaging.ImageFormat]::Png)
$distinct = @{}
for ($x=60; $x -lt $bmp.Width; $x+=50) { for ($y=60; $y -lt $bmp.Height; $y+=50) { $distinct[$bmp.GetPixel($x,$y).ToArgb()]=1 } }
$bmp.Dispose()
"$Out $mode ${w}x${hh} colors=$($distinct.Count)"
