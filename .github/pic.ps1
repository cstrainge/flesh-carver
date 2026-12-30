$c = '{748B3AC8-5D9D-41B0-B5E8-2AAAE51B1AA2}'
New-Item -ItemType Directory -Force target/pictures | Out-Null
Start-Process msiexec "/i `"$PWD\target\downloads\Flesh-Carver-Windows.msi`" /qn" -Wait
reg copy "HKCU\Software\Classes\CLSID\$c" "HKLM\Software\Classes\CLSID\$c" /s /f
Add-Type 'public static class Fnv { public static string Name(byte[] text) { ulong n = 0xcbf29ce484222325; foreach (var b in text) n = unchecked((n ^ b) * 0x100000001b3); return n.ToString("x16") + ".png"; } }'
Add-Type 'using System; using System.Runtime.InteropServices; public static class Notify { [DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern void SHChangeNotify(int e, int f, string a, IntPtr b); }'
$cache = "$env:LOCALAPPDATA\FleshCarver\Portraits\v1"; $folder = "$HOME\My creatures"
New-Item -ItemType Directory -Force $cache, $folder | Out-Null
[byte[]]$a = 1,2,3; [byte[]]$b = 1,2,3,4
[IO.File]::WriteAllBytes("$folder\opened before.flesh", $a); [IO.File]::WriteAllBytes("$folder\never opened.flesh", $b)
Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced' IconsOnly 0 -Type DWord
Stop-Process -Name explorer -Force; Start-Sleep 6
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 2
explorer.exe $folder; Start-Sleep 8
foreach ($w in (New-Object -ComObject Shell.Application).Windows()) { $w.Document.CurrentViewMode = 1; $w.Document.IconSize = 256; $w.Left = 60; $w.Top = 40; $w.Width = 900; $w.Height = 540 }
Start-Sleep 15
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
function Shot($n) { $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $i = New-Object Drawing.Bitmap $s.Width, $s.Height; [Drawing.Graphics]::FromImage($i).CopyFromScreen(0, 0, 0, 0, $i.Size); $i.Save("$PWD/target/pictures/$n.png") }
Shot before
"dllhosts: $(@(Get-Process dllhost -ErrorAction Ignore).Count), CPU of explorer: $((Get-Process explorer).CPU)"
Start-Sleep 5; "CPU of explorer 5 s later: $((Get-Process explorer).CPU)"
Copy-Item packaging/clay-ball.png "$cache\$([Fnv]::Name($a))"
[Notify]::SHChangeNotify(0x2000, 0x5, "$folder\opened before.flesh", 0)
Start-Sleep 6; Shot after
