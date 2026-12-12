# Runs inside Windows Sandbox (a clean Windows 11): tests a fileconv release
# the way a new user would get it. Started by scripts/sandbox-test.ps1.
# Windows PowerShell 5.1, so no newer syntax. Results go to C:\results.
$ErrorActionPreference = "Continue"
$kit = "C:\kit"; $out = "C:\results"; $work = "$env:USERPROFILE\fileconv-test"
New-Item -ItemType Directory -Force $work | Out-Null
$log = "$out\results.txt"
$script:failures = 0
function Say($text) { Add-Content -Path $log -Value $text -Encoding UTF8 }
function Check($name, [scriptblock]$test) {
    try {
        $detail = & $test
        if ($detail -is [array]) { $detail = $detail -join " " }
        Say ("PASS  {0}  {1}" -f $name, $detail)
    } catch {
        $script:failures++
        Say ("FAIL  {0}  {1}" -f $name, $_.Exception.Message)
    }
}
function Run($exe, $arguments) {
    # fileconv is a windowed app: wait for it and collect its output.
    $p = Start-Process $exe -ArgumentList $arguments -Wait -PassThru -NoNewWindow `
        -RedirectStandardOutput "$work\stdout.txt" -RedirectStandardError "$work\stderr.txt"
    $text = (Get-Content "$work\stdout.txt", "$work\stderr.txt" -Raw -ErrorAction SilentlyContinue) -join ""
    if ($p.ExitCode -ne 0) { throw "exit $($p.ExitCode): $text" }
    $text.Trim()
}
function Expect($path, $header) {
    if (-not (Test-Path $path)) { throw "$path is missing" }
    $bytes = [IO.File]::ReadAllBytes($path)
    $start = [Text.Encoding]::ASCII.GetString($bytes, 0, [Math]::Min(16, $bytes.Length))
    if ($header -and -not $start.Contains($header)) { throw "$path doesn't look right: $start" }
    "{0} ({1:N0} bytes)" -f (Split-Path $path -Leaf), $bytes.Length
}

Say ("Windows {0}" -f [Environment]::OSVersion.Version)
$wv = Get-ItemProperty "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" -ErrorAction SilentlyContinue
Say ("WebView2 {0}" -f $(if ($wv) { $wv.pv } else { "not registered (may still be built in)" }))

if (Test-Path "$kit\install-webview2") {
    Check "install the WebView2 runtime in the Sandbox" {
        $bootstrapper = "$work\MicrosoftEdgeWebview2Setup.exe"
        Invoke-WebRequest "https://go.microsoft.com/fwlink/p/?LinkId=2124703" -OutFile $bootstrapper -UseBasicParsing
        $p = Start-Process $bootstrapper -ArgumentList "/silent /install" -Wait -PassThru
        $wv = Get-ItemProperty "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" -ErrorAction SilentlyContinue
        "exit {0}, now {1}" -f $p.ExitCode, $(if ($wv) { $wv.pv } else { "not registered" })
    }
}

$portable = Get-ChildItem "$kit\fileconv-*-portable.exe" | Select-Object -First 1
$setup = Get-ChildItem "$kit\fileconv-*-setup.exe" | Select-Object -First 1
Copy-Item $portable.FullName "$work\fileconv.exe"
Copy-Item "$kit\samples\*" $work
$exe = "$work\fileconv.exe"

Check "checksums match SHA256SUMS" {
    foreach ($line in Get-Content "$kit\SHA256SUMS") {
        $hash, $name = $line -split "\s+", 2
        $actual = (Get-FileHash "$kit\$name" -Algorithm SHA256).Hash.ToLower()
        if ($actual -ne $hash) { throw "$name has hash $actual" }
    }
    "all files"
}
Check "portable --version" { Run $exe "--version" }
Check "PNG to JPG" { Run $exe "`"$work\sample.png`" --to jpg" | Out-Null; Expect "$work\sample.jpg" "" }
Check "PNG to ICO" { Run $exe "`"$work\sample.png`" --to ico" | Out-Null; Expect "$work\sample.ico" "" }
Check "JPG to WEBP" { Run $exe "`"$work\sample.jpg`" --to webp" | Out-Null; Expect "$work\sample.webp" "WEBP" }
Check "Markdown to PDF (WebView2)" { Run $exe "`"$work\sample.md`" --to pdf" | Out-Null; Expect "$work\sample.pdf" "%PDF" }
Check "HTML to PDF" { Run $exe "`"$work\sample.html`" --to pdf" | Out-Null; Expect "$work\sample (1).pdf" "%PDF" }
Check "Markdown to HTML" { Run $exe "`"$work\sample.md`" --to html" | Out-Null; Expect "$work\sample (1).html" "<!" }
Check "audio without the pack explains itself" {
    try { Run $exe "`"$work\sample.mp3`" --to wav" | Out-Null; throw "converted without the pack" }
    catch { if ($_.Exception.Message -notmatch "get-media-pack") { throw $_.Exception.Message }; "hint shown" }
}
Check "download the audio/video pack" { (Run $exe "--get-media-pack") -split "`n" | Select-Object -Last 1 }
Check "MP3 to OGG" { Run $exe "`"$work\sample.mp3`" --to ogg" | Out-Null; Expect "$work\sample.ogg" "OggS" }
Check "MP4 to WEBM" { Run $exe "`"$work\sample.mp4`" --to webm" | Out-Null; Expect "$work\sample.webm" "" }
Check "MP4 to MKV (Media Foundation)" { Run $exe "`"$work\sample.mp4`" --to mkv" | Out-Null; Expect "$work\sample.mkv" "" }
Check "MP4 to M4A (Media Foundation)" { Run $exe "`"$work\sample.mp4`" --to m4a" | Out-Null; Expect "$work\sample.m4a" "ftyp" }
Check "window opens (portable)" { (& "$kit\startup.ps1" -Exe $exe -Runs 2 -MaxMs 10000) -join "; " }

Check "installer runs silently" {
    $p = Start-Process $setup.FullName -ArgumentList "/S" -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "exit $($p.ExitCode)" }
    "exit 0"
}
$installed = Get-ChildItem "$env:LOCALAPPDATA" -Recurse -Filter fileconv.exe -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -notmatch "ffmpeg-pack" } | Select-Object -First 1
Check "installed for this user without admin" { if (-not $installed) { throw "fileconv.exe not found under LOCALAPPDATA" }; $installed.FullName }
Check "Start menu shortcut" {
    $lnk = Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu\Programs" -Recurse -Filter "fileconv*.lnk" | Select-Object -First 1
    if (-not $lnk) { throw "no shortcut" }; $lnk.Name
}
Check "listed in Installed apps" {
    $key = Get-ChildItem "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall" |
        Where-Object { (Get-ItemProperty $_.PSPath).DisplayName -like "fileconv*" } | Select-Object -First 1
    if (-not $key) { throw "no uninstall entry" }
    $p = Get-ItemProperty $key.PSPath
    "{0} {1} by {2}" -f $p.DisplayName, $p.DisplayVersion, $p.Publisher
}
Check "installed app converts" { Run $installed.FullName "`"$work\sample.png`" --to bmp" | Out-Null; Expect "$work\sample.bmp" "BM" }
Check "window opens (installed)" { (& "$kit\startup.ps1" -Exe $installed.FullName -Runs 1 -MaxMs 10000) -join "; " }
Check "uninstaller removes it" {
    $uninstaller = Get-ChildItem $installed.DirectoryName -Filter "uninstall*.exe" | Select-Object -First 1
    if (-not $uninstaller) { throw "no uninstaller next to the app" }
    Start-Process $uninstaller.FullName -ArgumentList "/S" -Wait | Out-Null
    Start-Sleep -Seconds 3
    if (Test-Path $installed.FullName) { throw "fileconv.exe is still there" }
    "removed"
}

Say ("{0} failed" -f $script:failures)
Set-Content -Path "$out\done.txt" -Value $script:failures
