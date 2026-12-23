# Launches each app five times: time to first painted rows, then memory of its whole process tree at rest.
param($Tauri, $Electron, $ElectronArgs)
Add-Type -AssemblyName System.Drawing
$env:SPIKE_PHOTO = "$PWD\photo.jpg"; & magick -size 4000x3000 plasma:fractal -quality 90 $env:SPIKE_PHOTO
function Tree($id) { $all = Get-CimInstance Win32_Process; $ids = @($id); do { $n = $ids.Count; $ids += $all | Where-Object { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId } | ForEach-Object ProcessId } while ($ids.Count -gt $n); $ids }
function Run($name, $exe, $argv) {
  1..6 | ForEach-Object {
    $env:SPIKE_OUT = "$PWD\out-$name-$_.json"; Remove-Item "$env:SPIKE_OUT*" -ErrorAction Ignore
    $t = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    $p = if ($argv) { Start-Process $exe $argv -PassThru } else { Start-Process $exe -PassThru }
    $n = 0; while (-not (Test-Path $env:SPIKE_OUT) -and $n++ -lt 300) { Start-Sleep -Milliseconds 100 }
    Start-Sleep 4
    $ids = Tree $p.Id; $priv = 0; $ws = 0
    foreach ($i in $ids) { $q = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$i"; $priv += $q.PrivateBytes; $ws += $q.WorkingSetPrivate }
    $r = Get-Content $env:SPIKE_OUT | ConvertFrom-Json
    if ($_ -gt 1) { [pscustomobject]@{ app = $name; start_ms = [long](Get-Content "$env:SPIKE_OUT.ready") - $t; private_ws_MB = [math]::Round($ws / 1MB); committed_MB = [math]::Round($priv / 1MB); processes = $ids.Count; photo_ms = [math]::Round($r.photo_ms); fetch200_p50 = [math]::Round($r.fetch200_p50_ms, 2); fetch200_p99 = [math]::Round($r.fetch200_p99_ms, 2); frame_p50 = [math]::Round($r.scroll_frame_p50_ms, 1); frame_p95 = [math]::Round($r.scroll_frame_p95_ms, 1); ua = $r.ua } }
    $ids | ForEach-Object { Stop-Process -Id $_ -Force -ErrorAction Ignore }; Start-Sleep 1
  }
}
$all = @(Run tauri $Tauri $null) + @(Run electron $Electron $ElectronArgs)
$all | Select-Object * -ExcludeProperty ua | Format-Table -AutoSize | Out-String -Width 220
$all | Group-Object app | ForEach-Object { "$($_.Name): $($_.Group[0].ua)" }
$all | ConvertTo-Json | Out-File spike-result.json
