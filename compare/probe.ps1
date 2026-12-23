# Installs the built app and shows what happens when it starts.
$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory shots, D:/pics, D:/data1, D:/data2 -Force | Out-Null
1..6 | ForEach-Object { magick -size 1600x1000 plasma: "D:/pics/p$_.jpg" }
function Shot($name) {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($i).CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $i.Save("$PWD/shots/$name.png"); "shot $name $($b.Width)x$($b.Height)"
}
$setup = Get-ChildItem built -Recurse -Filter *.exe | Select-Object -First 1
"installer $([math]::Round($setup.Length / 1MB, 1)) MB"
Start-Process $setup.FullName -ArgumentList '/S' -Wait
$exe = Get-ChildItem "$env:LOCALAPPDATA/Tag Appender" -Filter *.exe | Where-Object Name -notmatch 'uninstall' | Select-Object -First 1
"installed: $($exe.FullName)"; Get-ChildItem "$env:LOCALAPPDATA/Tag Appender" -Recurse | ForEach-Object { "$($_.Length) $($_.Name)" }
"--- started normally"
$p = Start-Process $exe.FullName -ArgumentList '--current', 'D:/pics' -WorkingDirectory D:/data1 -PassThru
Start-Sleep 8; Shot 'normal'; "exited: $($p.HasExited) $($p.ExitCode) title: $((Get-Process -Id $p.Id -ErrorAction SilentlyContinue).MainWindowTitle)"
Get-ChildItem D:/data1 | Select-Object Name, Length | Out-String
Get-Process msedgewebview2 -ErrorAction SilentlyContinue | Measure-Object | ForEach-Object { "web view processes: $($_.Count)" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; Start-Sleep 2
"--- started by the driver"
$d = Start-Process "$env:EDGEWEBDRIVER/msedgedriver.exe" -ArgumentList '--port=9515', '--verbose', "--log-path=$PWD/shots/driver.log" -WorkingDirectory D:/data2 -PassThru
Start-Sleep 2
$body = @{ capabilities = @{ alwaysMatch = @{ browserName = 'webview2'; 'ms:edgeOptions' = @{ binary = $exe.FullName; args = @('--current', 'D:/pics'); webviewOptions = @{} } } } } | ConvertTo-Json -Depth 9
$job = Start-Job { param($b) try { (Invoke-WebRequest http://127.0.0.1:9515/session -Method Post -Body $b -ContentType application/json -TimeoutSec 90).Content } catch { "$($_.ErrorDetails.Message)$_".Substring(0, 300) } } -ArgumentList $body
Start-Sleep 12; Shot 'driver'
Get-CimInstance Win32_Process | Where-Object { $_.Name -match 'tag-appender|Tag Appender|webview2' } | ForEach-Object { "$($_.ProcessId) <- $($_.ParentProcessId) $($_.CommandLine)" } | ForEach-Object { $_.Substring(0, [math]::Min(900, $_.Length)) }
Receive-Job $job -Wait
Get-ChildItem D:/data2 | Select-Object Name, Length | Out-String
Select-String -Path shots/driver.log -Pattern 'Launching|DevTools|ERROR|WARN|user-data|exited' | Select-Object -First 25 | ForEach-Object { $_.Line.Substring(0, [math]::Min(700, $_.Line.Length)) }
Stop-Process -Id $d.Id -Force -ErrorAction SilentlyContinue
