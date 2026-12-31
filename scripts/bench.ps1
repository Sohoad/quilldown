# Quilldown performance smoke check (ASCII only for Windows PowerShell 5.1).
# Usage: powershell -ExecutionPolicy Bypass -File scripts/bench.ps1
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$exe = Join-Path $root "target\release\quilldown.exe"
if (-not (Test-Path $exe)) {
    Write-Host "release binary not found; run: cargo build --release"
    exit 1
}

$sample = Join-Path $root "large-sample.md"
if (-not (Test-Path $sample)) {
    python scripts/make_large_md.py 4 $sample
}

$sw = [System.Diagnostics.Stopwatch]::StartNew()
$proc = Start-Process -FilePath $exe -ArgumentList "`"$sample`"" -PassThru
$first = $null
while ($sw.ElapsedMilliseconds -lt 15000) {
    Start-Sleep -Milliseconds 50
    $p = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
    if ($p -and $p.MainWindowHandle -ne 0) {
        $first = $sw.ElapsedMilliseconds
        break
    }
}
Start-Sleep -Seconds 3
$p = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
if ($p) {
    $ws = [math]::Round($p.WorkingSet64 / 1MB, 1)
    $priv = [math]::Round($p.PrivateMemorySize64 / 1MB, 1)
    Write-Host "first window: $first ms"
    Write-Host "working set: $ws MiB, private: $priv MiB"
    Write-Host "sample size: $([math]::Round((Get-Item $sample).Length / 1MB, 2)) MiB"
    Start-Sleep -Seconds 1
    Stop-Process -Id $proc.Id -Force
} else {
    Write-Host "process exited early"
}
