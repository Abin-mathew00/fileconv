# Tests a fileconv release in Windows Sandbox, a throwaway clean Windows.
# Needs Windows 11 Pro with Windows Sandbox turned on.
#   scripts/sandbox-test.ps1 -Release <folder with the release files>
# -InstallWebView2 installs Microsoft's WebView2 runtime inside the Sandbox
# first, for Sandbox builds whose built-in copy doesn't start.
param([Parameter(Mandatory)][string]$Release, [int]$TimeoutMinutes = 20, [switch]$InstallWebView2)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot
$base = Join-Path ([IO.Path]::GetTempPath()) ("fileconv-sandbox-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
$kit = New-Item -ItemType Directory "$base\kit"
$results = New-Item -ItemType Directory "$base\results"
Copy-Item "$Release\*" $kit
New-Item -ItemType Directory "$kit\samples" | Out-Null
Copy-Item "$root\tests\samples\*" "$kit\samples"
Copy-Item "$PSScriptRoot\sandbox\smoke.ps1", "$PSScriptRoot\startup.ps1" $kit
if ($InstallWebView2) { Set-Content "$kit\install-webview2" "yes" }

@"
<Configuration>
  <MappedFolders>
    <MappedFolder><HostFolder>$kit</HostFolder><SandboxFolder>C:\kit</SandboxFolder><ReadOnly>true</ReadOnly></MappedFolder>
    <MappedFolder><HostFolder>$results</HostFolder><SandboxFolder>C:\results</SandboxFolder><ReadOnly>false</ReadOnly></MappedFolder>
  </MappedFolders>
  <LogonCommand><Command>powershell.exe -ExecutionPolicy Bypass -File C:\kit\smoke.ps1</Command></LogonCommand>
</Configuration>
"@ | Set-Content "$base\fileconv.wsb" -Encoding UTF8

$sandbox = Start-Process "$base\fileconv.wsb" -PassThru
"Sandbox started; waiting for results in $results"
$deadline = (Get-Date).AddMinutes($TimeoutMinutes)
while (-not (Test-Path "$results\done.txt")) {
    if ((Get-Date) -gt $deadline) { break }
    Start-Sleep -Seconds 5
}
Get-Content "$results\results.txt" -ErrorAction SilentlyContinue
if (-not (Test-Path "$results\done.txt")) { throw "No result after $TimeoutMinutes minutes" }
if ([int](Get-Content "$results\done.txt") -ne 0) { exit 1 }
