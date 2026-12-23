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
magick -size 1600x1000 plasma: D:/pics/z.png
"--- thumbnails"
& target/debug/examples/thumbs.exe D:/pics/p1.jpg D:/pics/p2.jpg D:/pics/p3.jpg D:/pics/p4.jpg D:/pics/z.png
"--- started with the browser option in the environment"
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9333'
$p = Start-Process $exe.FullName -ArgumentList '--current', 'D:/pics' -WorkingDirectory D:/data1 -PassThru
Start-Sleep 6
Get-CimInstance Win32_Process | Where-Object { $_.Name -match 'webview2' -and $_.CommandLine -notmatch '--type' } | ForEach-Object { $_.CommandLine }
try { (Invoke-WebRequest http://127.0.0.1:9333/json -TimeoutSec 5).Content } catch { "port 9333: $_" }
foreach ($n in 10, 20, 30) { Start-Sleep 10; Shot "after-$n" }
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
