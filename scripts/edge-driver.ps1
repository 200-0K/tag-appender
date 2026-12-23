# Gets the WebDriver that belongs to the installed web view, and prints where it is. Any other version refuses to
# work, and the one that comes with Edge is often newer.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$version = Get-ChildItem "${env:ProgramFiles(x86)}\Microsoft\EdgeWebView\Application" -Directory |
  Where-Object Name -match '^\d+(\.\d+){3}$' | Sort-Object { [version]$_.Name } | Select-Object -Last 1 -ExpandProperty Name
$folder = Join-Path ([IO.Path]::GetTempPath()) "edge-driver-$version"
$driver = Join-Path $folder 'msedgedriver.exe'
if (-not (Test-Path $driver)) {
  $zip = "$folder.zip"
  Invoke-WebRequest "https://msedgedriver.microsoft.com/$version/edgedriver_win64.zip" -OutFile $zip
  Expand-Archive $zip $folder -Force
  $signature = Get-AuthenticodeSignature $driver
  if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') {
    throw 'The driver is not signed by Microsoft.'
  }
}
$driver
