# Strata(Rust) 실행 — 가장 최근에 빌드된 exe 를 골라 띄운다.
# release 빌드가 debug 보다 새로우면 release 를, 아니면 debug 를 쓴다.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$targetRoot = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
  $env:CARGO_TARGET_DIR
} else {
  Join-Path $root 'target'
}
$log = Join-Path $targetRoot 'strata-launch.log'

function Write-Log([string]$m) {
  $logDir = Split-Path $log -Parent
  if ($logDir -and -not (Test-Path -LiteralPath $logDir)) {
    New-Item -ItemType Directory -Force -Path $logDir | Out-Null
  }
  $line = "[{0}] {1}" -f (Get-Date -Format "yyyy-MM-dd HH:mm:ss"), $m
  Add-Content -LiteralPath $log -Value $line -Encoding UTF8
}

try {
  Remove-Item Env:STRATA_OFFLINE -ErrorAction SilentlyContinue
  Write-Log "start psscriptroot=$PSScriptRoot root=$root targetRoot=$targetRoot"

  $candidatePaths = @(
    (Join-Path $targetRoot 'release\ka-hgis.exe'),
    (Join-Path $targetRoot 'debug\ka-hgis.exe')
  )
  $defaultTarget = Join-Path $root 'target'
  if ($targetRoot -ne $defaultTarget) {
    $candidatePaths += @(
      (Join-Path $defaultTarget 'release\ka-hgis.exe'),
      (Join-Path $defaultTarget 'debug\ka-hgis.exe')
    )
  }

  $candidates = $candidatePaths | Where-Object { Test-Path -LiteralPath $_ }

  if (-not $candidates) {
    Write-Log "ERROR no exe"
    Add-Type -AssemblyName PresentationFramework
    [System.Windows.MessageBox]::Show(
      "Strata 실행 파일이 없습니다.`n먼저 빌드하세요:  cargo build -p strata-app --bin ka-hgis",
      'Strata', 'OK', 'Warning') | Out-Null
    exit 1
  }

  $exe = $candidates |
    ForEach-Object { Get-Item -LiteralPath $_ } |
    Sort-Object LastWriteTime -Descending |
    Select-Object -First 1

  Write-Log "picked=$($exe.FullName) built=$($exe.LastWriteTime)"

  $p = Start-Process -FilePath $exe.FullName -WorkingDirectory $root -PassThru
  Write-Log "spawned pid=$($p.Id)"
} catch {
  Write-Log "EXCEPTION: $($_.Exception.Message)"
  throw
}
