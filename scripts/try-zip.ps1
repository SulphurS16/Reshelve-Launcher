# Tries a finished release the way a player gets it (docs/building.md): unzips it, starts the program that is in it,
# gets a port from GitHub with it, plays that, and starts it once more. The program has no scripts of its own, so
# things are found by the names it gives to screen readers, and clicked by handing its window the mouse's messages.
# (Pressed the screen readers' way they would bring the window to the front.) It keeps to a test folder and stays
# behind every other window, and so does the game.
#
#   powershell -ExecutionPolicy Bypass -File scripts\try-zip.ps1 -Zip <the zip> -Out <a new folder> -Port "The Last Guardian" -Game <the game's folder>
#
# Without -Game nothing is played. Pictures and the launcher's logs are in the folder afterwards. -Driver has the
# graphics driver of this PC broken inside the launcher, and only there, such as "crash both" (crates/testkit/src/broken_driver.rs).
# -Answers is a github.toml of an earlier start, for when GitHub's 60 answers of an hour are used up. The downloads are real all the same.
# -Portable is for the two inFAMOUS ports, which keep away from the player's things while they are silent.
# -OwnUpdate gives it an older zip: that one gets the newest version of the launcher from GitHub, as a player's does, and no port.
# -Log is a log to lay down where the port has its own, such as "TLG\logs\20270102-000000\tlg.log", for a try of Open Logs
# without a game. Windows' folder window comes up minimized and is closed again.
param([Parameter(Mandatory)][string]$Zip, [Parameter(Mandatory)][string]$Out, [string]$Port = "The Last Guardian", [string]$Game = "", [int]$Seconds = 40, [string]$Driver = "", [switch]$Portable, [string]$Answers = "", [string]$Log = "", [switch]$OwnUpdate)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing
Add-Type -ReferencedAssemblies System.Drawing @"
using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    public delegate bool Each(IntPtr w, IntPtr p);
    [DllImport("user32")] public static extern bool EnumWindows(Each e, IntPtr p);
    [DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32")] public static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32")] public static extern bool GetWindowRect(IntPtr w, out Rect r);
    [DllImport("user32")] public static extern bool PrintWindow(IntPtr w, IntPtr dc, uint how);
    [DllImport("user32")] public static extern bool PostMessage(IntPtr w, uint m, IntPtr a, IntPtr b);
    [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
    [DllImport("user32", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr w, StringBuilder t, int n);
    public static IntPtr Of(uint pid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((w, p) => { uint of; GetWindowThreadProcessId(w, out of); var t = new StringBuilder(200); GetWindowText(w, t, 200);
            if (of == pid && IsWindowVisible(w) && t.Length > 0) { found = w; return false; } return true; }, IntPtr.Zero);
        return found;
    }
    [StructLayout(LayoutKind.Sequential)] public struct Place { public int X, Y; }
    [DllImport("user32")] public static extern bool ScreenToClient(IntPtr w, ref Place p);
    public static void Click(IntPtr w, int x, int y) {
        var p = new Place { X = x, Y = y }; ScreenToClient(w, ref p);
        var at = new IntPtr((p.Y << 16) | (p.X & 0xffff));
        // A mouse that is where it was last says nothing, so it comes from beside that.
        PostMessage(w, 0x200, IntPtr.Zero, new IntPtr(((p.Y + 2) << 16) | ((p.X + 2) & 0xffff)));
        PostMessage(w, 0x200, IntPtr.Zero, at); PostMessage(w, 0x201, new IntPtr(1), at); PostMessage(w, 0x202, IntPtr.Zero, at);
    }
    public static string Title(IntPtr w) { var t = new StringBuilder(200); GetWindowText(w, t, 200); return t.ToString(); }
    public static void Shot(IntPtr w, string file) {
        Rect r; GetWindowRect(w, out r);
        using (var b = new Bitmap(r.R - r.L, r.B - r.T)) { using (var g = Graphics.FromImage(b)) { IntPtr dc = g.GetHdc(); PrintWindow(w, dc, 2); g.ReleaseHdc(dc); } b.Save(file); }
    }
}
"@
[void][Win]::SetProcessDpiAwarenessContext([IntPtr]-4)
$auto = [System.Windows.Automation.AutomationElement]

if (Test-Path $Out) { throw "$Out is there already" }
$Out = (New-Item -ItemType Directory $Out).FullName
$folder = Join-Path $Out "Reshelve"
$pc = Join-Path $Out "pc"
$own = Join-Path $pc "local\Reshelve\launcher.log"
$start = Get-Date
$shots = 0
$script:launcher = $null

function Say($what) { "{0,6:n1} {1}" -f ((Get-Date) - $start).TotalSeconds, $what }

# Everything in the window that has this name, or one like it.
function Named($name) {
    $w = [Win]::Of($script:launcher.Id)
    if ($w -eq [IntPtr]::Zero) { return }
    $all = $auto::FromHandle($w).FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    foreach ($e in $all) { try { if ($e.Current.Name -like $name) { $e } } catch {} }
}

function Await($name, $seconds = 20) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        if ($script:launcher.HasExited) { throw "the launcher ended with $($script:launcher.ExitCode) before '$name'" }
        $e = @(Named $name)
        if ($e.Count) { return $e }
        Start-Sleep -Milliseconds 250
    }
    Shot "nothing"
    throw "'$name' didn't come within $seconds seconds"
}

# The last one of that name, which is the one in a dialog where there is one, or the first, which is the library's.
function Press($name, $seconds = 20, [switch]$First) {
    $e = @(Await $name $seconds)[$(if ($First) { 0 } else { -1 })]
    Say "press '$($e.Current.Name)'"
    $r = $e.Current.BoundingRectangle
    [Win]::Click([Win]::Of($script:launcher.Id), [int]($r.X + $r.Width / 2), [int]($r.Y + $r.Height / 2))
    Start-Sleep -Milliseconds 500
}

function Shot($name) {
    Start-Sleep -Milliseconds 600
    $script:shots++
    if ([Win]::GetForegroundWindow() -eq [Win]::Of($script:launcher.Id)) { throw "it came in front" }
    [Win]::Shot([Win]::Of($script:launcher.Id), (Join-Path $Out ("{0:d2}-{1}.png" -f $script:shots, $name)))
}

# Windows' own folder window, minimized, with the newest log marked in it.
function Try-Logs {
    Press "Open Logs"
    $marked = $null
    for ($i = 0; $i -lt 40 -and -not $marked; $i++) {
        Start-Sleep -Milliseconds 250
        foreach ($w in @((New-Object -ComObject Shell.Application).Windows())) {
            try { $there = $w.Document.Folder.Self.Path } catch { continue }
            if ($there -and $there.StartsWith("$pc\", [StringComparison]::OrdinalIgnoreCase)) {
                $marked = @($w.Document.SelectedItems() | ForEach-Object { $_.Path }) -join ", "
                if ($marked) { $w.Quit() }
            }
        }
    }
    if ($marked -notlike "*.log") { throw "Open Logs marked '$marked'" }
    Say "Open Logs marked $($marked.Substring($pc.Length + 1)), $((Get-Item $marked).Length) bytes"
}

# The launcher that has a window, whichever start of it that is.
function Running($seconds = 60) {
    $end = (Get-Date).AddSeconds($seconds)
    do {
        Start-Sleep -Milliseconds 300
        $script:launcher = Get-Process Reshelve -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path $folder "Reshelve.exe") -and [Win]::Of($_.Id) -ne [IntPtr]::Zero } | Select-Object -First 1
    } until ($script:launcher -or (Get-Date) -gt $end)
    if (-not $script:launcher) { throw "no window came" }
}

function Open-Launcher {
    $program = Join-Path $folder "Reshelve.exe"
    if ($Driver) {
        $tool = Join-Path $PSScriptRoot "..\target\debug\launcher-test.exe"
        Start-Process $tool -ArgumentList (@("broken") + $Driver.Split(" ") + @("`"$program`"", "--test", "`"$pc`"", "--behind")) -WindowStyle Hidden
        Running
    } else {
        $script:launcher = Start-Process $program -ArgumentList "--test", "`"$pc`"", "--behind" -PassThru
    }
    [void]$script:launcher.Handle
    [void](Await "Home" 30)
    Say "started, its title is '$([Win]::Title([Win]::Of($script:launcher.Id)))'"
}

function Close-Launcher {
    [void][Win]::PostMessage([Win]::Of($script:launcher.Id), 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
    if (-not $script:launcher.WaitForExit(15000)) { throw "it doesn't close" }
    Say "closed, with $($script:launcher.ExitCode)"
    Copy-Item $own (Join-Path $Out "launcher-$($script:shots).log")
}

try {
    Expand-Archive $Zip $folder
    $listed = Get-Content (Join-Path $folder "files.txt") | Where-Object { $_ }
    $there = Get-ChildItem $folder -Recurse -File | ForEach-Object { $_.FullName.Substring($folder.Length + 1).Replace("\", "/") }
    if (Compare-Object $listed $there) { throw "files.txt doesn't name what is in the zip" }
    $sum = (Get-FileHash (Join-Path $folder "Reshelve.exe") -Algorithm SHA256).Hash.ToLower()
    if (-not (Select-String -Path (Join-Path $folder "README.txt") -SimpleMatch $sum -Quiet)) { throw "README.txt has another SHA-256 than the program" }
    Say "unzipped, $($there.Count) files, the program is the one README.txt names"

    if ($Answers) {
        [void](New-Item -ItemType Directory (Split-Path $own))
        $now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
        $text = [IO.File]::ReadAllText((Resolve-Path $Answers)) -replace "(?m)^asked = \d+", "asked = $now"
        [IO.File]::WriteAllText((Join-Path (Split-Path $own) "github.toml"), $text)
    }
    Open-Launcher
    Shot "home"
    if ($OwnUpdate) {
        $was = Get-Content (Join-Path $folder "README.txt") -TotalCount 1
        Press "Update to *" 60
        [void](Await "Cancel")
        Shot "new"
        Press "Update"
        if (-not $script:launcher.WaitForExit(180000)) { throw "it didn't make room for its next version" }
        Running
        [void](Await "Home" 30)
        Shot "updated"
        $is = Get-Content (Join-Path $folder "README.txt") -TotalCount 1
        $sum = (Get-FileHash (Join-Path $folder "Reshelve.exe") -Algorithm SHA256).Hash.ToLower()
        if ($is -eq $was -or -not (Select-String -Path (Join-Path $folder "README.txt") -SimpleMatch $sum -Quiet)) { throw "it is still $is" }
        Say "$was became $is"
        Press "Settings" -First
        [void](Await "Go Back to *")
        Shot "settings"
        Close-Launcher
        Open-Launcher
        Close-Launcher
        Say "all of it worked"
        return
    }
    Press "All Games" -First
    Shot "all"
    Press "$Port, Not Installed" 30
    [void](Await "Install" 30)
    Shot "page"
    Press "Install"
    [void](Await "Install $Port")
    Shot "ask"
    Press "Install"
    [void](Await "$Port, Ready" 300)
    Shot "installed"
    Say "installed from GitHub"
    if ($Portable) {
        Close-Launcher
        Get-ChildItem (Join-Path $pc "home\Games") -Directory | ForEach-Object { Set-Content (Join-Path $_.FullName "portable.txt") "x" }
        Open-Launcher
        Press "$Port, Ready" 30
    }
    if ($Log) {
        $at = Join-Path (Join-Path $pc "local") $Log
        [void](New-Item -ItemType Directory (Split-Path $at))
        Set-Content $at "a log"
        Try-Logs
    }
    if ($Game) {
        # The launcher's own window for folders comes up on a big screen, and Windows' own would be in front of everybody.
        # The folder around the game's, as an update may lie beside it.
        [void](New-Item -ItemType Junction (Join-Path $pc "drive\Games") -Target (Split-Path $Game))
        Get-ChildItem (Join-Path $pc "home\Games") -Directory | ForEach-Object { Get-ChildItem $_.FullName -Filter "*.exe" | Where-Object Name -NotLike "*-*" | ForEach-Object { Set-Content (Join-Path $_.DirectoryName "$($_.BaseName)-release.txt") "x" } }
        Press "Settings" -First
        Press "Big Screen" -First
        Press "Back"
        Shot "big"
        Press "Choose Game Folder"
        Press ".."
        Press "drive"
        Press "Games"
        Press (Split-Path -Leaf $Game)
        Shot "folder"
        Press "Select"
        [void](Await "Prepare Shaders" 90)
        Shot "chosen"
        Press "Play"
        Press "Play Anyway"
        [void](Await "$Port, Running" 60)
        Start-Sleep $Seconds
        Shot "running"
        $games = Get-Process | Where-Object { $_.Path -and $_.Path.StartsWith("$pc\", [StringComparison]::OrdinalIgnoreCase) }
        foreach ($g in $games) { [void][Win]::PostMessage([Win]::Of($g.Id), 0x10, [IntPtr]::Zero, [IntPtr]::Zero) }
        [void](Await "$Port, Ready" 60)
        if (@(Named "Safe Mode").Count) { throw "the game ended with an error" }
        [void](Await "Play Time*")
        Shot "played"
        Say "played and closed"
        Try-Logs
        Press "Settings" -First
        Press "Big Screen" -First
        Press "Back"
    }
    Close-Launcher
    Open-Launcher
    [void](Await "$Port, Ready" 30)
    Shot "again"
    Press "Settings" -First
    [void](Await "Version")
    Shot "settings"
    Close-Launcher
    Say "all of it worked"
} finally {
    if ($script:launcher -and -not $script:launcher.HasExited) { $script:launcher.Kill() }
    Get-Process | Where-Object { $_.Path -and $_.Path.StartsWith("$pc\", [StringComparison]::OrdinalIgnoreCase) } | Stop-Process -Force
    # Only the link goes, never what it leads to.
    if (Test-Path (Join-Path $pc "drive\Games")) { [IO.Directory]::Delete((Join-Path $pc "drive\Games")) }
}
