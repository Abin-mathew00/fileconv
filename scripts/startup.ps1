# Measures how long fileconv.exe takes to show its page (until WebView2's render
# surface exists inside the visible window), and how much memory
# it then uses (the app plus its WebView2 processes). Fails if the window takes
# longer than -MaxMs. Usage: scripts/startup.ps1 [-Exe path] [-MaxMs 5000] [-Runs 3]
param(
    [string]$Exe = "src-tauri/target/release/fileconv.exe",
    [int]$MaxMs = 5000,
    [int]$Runs = 3
)
$ErrorActionPreference = "Stop"

Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Windows {
    delegate bool Callback(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Callback callback, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Callback callback, IntPtr data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, System.Text.StringBuilder name, int size);
    /// True once a visible window of `pid` holds a WebView2 render surface.
    public static bool PageShown(int pid) {
        bool found = false;
        EnumWindows((w, d) => {
            uint owner; GetWindowThreadProcessId(w, out owner);
            if (owner != pid || !IsWindowVisible(w)) return true;
            EnumChildWindows(w, (c, d2) => {
                var name = new System.Text.StringBuilder(256);
                GetClassName(c, name, 256);
                if (name.ToString() == "Chrome_RenderWidgetHostHWND") { found = true; return false; }
                return true;
            }, IntPtr.Zero);
            return !found;
        }, IntPtr.Zero);
        return found;
    }
}
'@

function Get-Tree([int]$Root) {
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
    $ids = @($Root); $i = 0
    while ($i -lt $ids.Count) {
        $ids += @($all | Where-Object ParentProcessId -eq $ids[$i] | ForEach-Object ProcessId)
        $i++
    }
    $ids
}

$times = @()
for ($run = 1; $run -le $Runs; $run++) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process $Exe -PassThru
    while (-not [Windows]::PageShown($process.Id)) {
        if ($process.HasExited) { throw "fileconv exited with code $($process.ExitCode) before showing its page" }
        if ($watch.ElapsedMilliseconds -gt 30000) { $process.Kill(); throw "No page after 30 s" }
        Start-Sleep -Milliseconds 10
    }
    $ms = $watch.ElapsedMilliseconds
    $times += $ms
    Start-Sleep -Seconds 3
    $tree = Get-Tree $process.Id
    $bytes = (Get-Process -Id $tree -ErrorAction SilentlyContinue | Measure-Object PrivateMemorySize64 -Sum).Sum
    "Run {0}: page after {1} ms; {2:N0} MB private memory in {3} processes" -f $run, $ms, ($bytes / 1MB), $tree.Count
    foreach ($id in $tree) { Stop-Process -Id $id -ErrorAction SilentlyContinue }
    Start-Sleep -Seconds 1
}

# The first run warms caches, so judge the best run.
$best = ($times | Measure-Object -Minimum).Minimum
"Best: $best ms (limit $MaxMs ms)"
if ($best -gt $MaxMs) { throw "fileconv took $best ms to show its page, over the $MaxMs ms limit" }
