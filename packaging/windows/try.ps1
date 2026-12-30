# Installs the .msi, starts the program and uninstalls it, and takes pictures of every page into
# target/pictures. For GitHub's computers: it changes what is installed for whoever runs it.
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/../.."
$msi = Resolve-Path target/downloads/Flesh-Carver-Windows.msi
$creature = Resolve-Path crates/flesh-viewport/samples/arm.flesh
$folder = "$env:LOCALAPPDATA\Programs\Flesh Carver"
$menu = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Flesh Carver.lnk"
New-Item -ItemType Directory -Force target/pictures, target/logs | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Native {
    [StructLayout(LayoutKind.Sequential)] public struct Box { public int Left, Top, Right, Bottom; }
    [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr window, int which, out Box box, int size);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string type, string title);
}
'@

function Assert($what, $is) { if (-not $is) { throw "Not so: $what" }; Write-Output "OK: $what" }

function Picture($name, $window) {
    $box = New-Object Native+Box
    if ($window) { [Native]::DwmGetWindowAttribute($window, 9, [ref]$box, 16) | Out-Null }
    else { $box.Right = 1024; $box.Bottom = 768 }
    # A page that shows for a moment only may be gone by now.
    if ($box.Right -le $box.Left) { Write-Output "No picture of $name"; return }
    $image = New-Object Drawing.Bitmap ($box.Right - $box.Left), ($box.Bottom - $box.Top)
    [Drawing.Graphics]::FromImage($image).CopyFromScreen($box.Left, $box.Top, 0, 0, $image.Size)
    $image.Save("$PWD/target/pictures/$name.png")
}

# Waits for a page of the installer and shoots it, then presses the keys.
function Page($name, $keys, $wait = 2) {
    $window = [IntPtr]::Zero
    foreach ($try in 1..60) {
        $window = [Native]::FindWindow('MsiDialogCloseClass', 'Flesh Carver')
        if ($window -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 500
    }
    Assert "the page '$name' is there" ($window -ne [IntPtr]::Zero)
    [Native]::SetForegroundWindow($window) | Out-Null
    Start-Sleep -Seconds $wait
    Picture $name $window
    if ($keys) { [Windows.Forms.SendKeys]::SendWait($keys) }
    Start-Sleep -Seconds 1
}

function Msi($arguments, $log) {
    $ended = Start-Process msiexec "$arguments /l*v `"target/logs/$log.txt`"" -Wait -PassThru
    Assert "$log went well, code $($ended.ExitCode)" ($ended.ExitCode -eq 0)
}

function Listed {
    # Windows may keep it under either, also when only one person has it.
    $places = 'HKCU:', 'HKLM:' | ForEach-Object { "$_\Software\Microsoft\Windows\CurrentVersion\Uninstall\*" }
    Get-ItemProperty $places -ErrorAction Ignore | Where-Object DisplayName -eq 'Flesh Carver'
}

# By hand, page by page.
$setup = Start-Process msiexec "/i `"$msi`" /l*v target/logs/by-hand.txt" -PassThru
Page 'installer-1-start' '%f' 4
Page 'installer-2-folder' '{ESC}'
Page 'installer-1-back' '{ESC}'
Page 'installer-3-stop' '{ENTER}'
Page 'installer-1-again' '%i' 1
Start-Sleep -Milliseconds 300
Picture 'installer-4-working' ([Native]::FindWindow('MsiDialogCloseClass', 'Flesh Carver'))
foreach ($try in 1..120) { if (Test-Path $menu) { break }; Start-Sleep -Milliseconds 500 }
Page 'installer-5-done' '{ESC}' 5
$setup.WaitForExit(30000) | Out-Null

Assert 'it is in the Start menu' (Test-Path $menu)
Assert 'the list of libraries is there' (Test-Path "$folder\LIBRARIES.txt")
Assert 'the models are there' (Test-Path "$folder\models\mantis.flesh")
Assert 'the parts are there' (Test-Path "$folder\models\parts\claw.flesh")
$listed = @(Listed)
Assert 'Windows lists it once' ($listed.Count -eq 1)
$listed | Format-List DisplayName, DisplayVersion, Publisher, URLInfoAbout, EstimatedSize

# Opened once more, it offers to repair or uninstall.
$again = Start-Process msiexec "/i `"$msi`"" -PassThru
Page 'installer-6-installed-already' '{ESC}' 4
Page 'installer-7-stopped' '{ESC}'
$again.WaitForExit(30000) | Out-Null

# A terminal gets the text and how it ended.
$env:Path += ";$folder"
$text = cmd /c "flesh-carver --help" | Out-String
Assert 'cmd shows its text' ($text -match 'Usage: flesh-carver')
flesh-carver check $creature
Assert 'PowerShell learns that a check went well' ($LASTEXITCODE -eq 0)
flesh-carver plugins
Assert 'the tools in TypeScript start' ($LASTEXITCODE -eq 0)
cmd /c "flesh-carver check no-such.flesh 2>&1"
Assert 'cmd learns that a check failed' ($LASTEXITCODE -eq 1)
$path = [Environment]::GetEnvironmentVariable('Path', 'User')
Assert 'new terminals find it' ($path -like '*Flesh Carver*')

# The program, by a double-click on a creature.
$mine = "$HOME\Chlo$([char]0xEB)'s creatures\my arm $([char]0xE9).flesh"
New-Item -ItemType Directory -Force (Split-Path $mine) | Out-Null
Copy-Item $creature $mine
Start-Process $mine
$window = $null
foreach ($try in 1..60) {
    $program = Get-Process flesh-carver -ErrorAction Ignore | Where-Object MainWindowTitle | Select-Object -First 1
    if ($program) { break }
    Start-Sleep -Seconds 1
}
Assert 'a double-click on a creature opens a window' ($null -ne $program)
Write-Output "Window: $($program.MainWindowTitle)"
# It gets the graphics card ready first, which is slow without one.
Start-Sleep -Seconds 75
Picture 'windows-started' $null
$program.Refresh()
Assert 'it stays open' (-not $program.HasExited)
Assert 'it has the creature' ($program.MainWindowTitle -match "my arm $([char]0xE9)")
Get-Process flesh-carver | Stop-Process
Start-Sleep -Seconds 2

# Something else by that name cannot be opened, and the window says so.
$broken = "$HOME\broken.flesh"
Set-Content $broken 'not a creature ((('
Start-Process $broken
Start-Sleep -Seconds 60
$program = Get-Process flesh-carver -ErrorAction Ignore | Where-Object MainWindowTitle | Select-Object -First 1
Picture 'windows-broken-file' $null
Assert 'a broken file opens a window too' ($null -ne $program)
$program | Stop-Process

$shown = [Drawing.Icon]::ExtractAssociatedIcon($mine).ToBitmap()
$shown.Save("$PWD/target/pictures/windows-file-icon.png")

Msi "/i `"$msi`" /qn" 'installing it over itself'
Msi "/x `"$msi`" /qn" 'uninstalling'
Assert 'the folder is gone' (-not (Test-Path $folder))
Assert 'the menu entry is gone' (-not (Test-Path $menu))
Assert 'Windows no longer lists it' (@(Listed).Count -eq 0)
Assert 'creatures are no longer its files' (-not (Test-Path HKCU:\Software\Classes\FleshCarver.Creature))
Assert 'creatures stay' ((Get-FileHash $mine).Hash -eq (Get-FileHash $creature).Hash)
Assert 'the path is as before' ([Environment]::GetEnvironmentVariable('Path', 'User') -notlike '*Flesh Carver*')
# Otherwise it ends the way the last program did, and that check was meant to fail.
exit 0
