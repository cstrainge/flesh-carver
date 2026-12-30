# Installs Flesh Carver for an ordinary user without administrator rights, and asks Windows for the
# thumbnails of creatures the way Explorer does. Whoever has administrator rights in use, as on
# GitHub, gets no such helpers that are installed for one person only, so this makes a second user.
# That is why it is for GitHub's computers. Pictures go to target/pictures.
param([switch] $AsUser)
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/../.."
if (-not $AsUser) {
    New-Item -ItemType Directory -Force target/pictures, target/logs | Out-Null
    $password = ConvertTo-SecureString "Meat-$(New-Guid)" -AsPlainText -Force
    New-LocalUser carver -Password $password | Out-Null
    Add-LocalGroupMember -SID S-1-5-32-545 -Member carver
    icacls $PWD /grant 'carver:(OI)(CI)RX' /q | Out-Null
    icacls "$PWD/target" /grant 'carver:(OI)(CI)M' /q | Out-Null
    # Windows Server lets only administrators install anything. Ordinary Windows has no such rule.
    $rule = 'HKLM:\Software\Policies\Microsoft\Windows\Installer'
    New-Item -Force $rule | Out-Null
    Set-ItemProperty $rule DisableMSI 0 -Type DWord
    $user = [PSCredential]::new("$env:COMPUTERNAME\carver", $password)
    $run = Start-Process pwsh "-NoProfile -File `"$PSCommandPath`" -AsUser" -Credential $user `
        -LoadUserProfile -UseNewEnvironment -WorkingDirectory $PWD -PassThru `
        -RedirectStandardOutput target/logs/explorer.txt -RedirectStandardError target/logs/explorer-wrong.txt
    if (-not $run.WaitForExit(240000)) { $run.Kill($true) }
    Get-Content target/logs/explorer.txt, target/logs/explorer-wrong.txt
    if (-not (Select-String -Quiet 'It all works' target/logs/explorer.txt)) { exit 1 }
    exit 0
}
"This is $(whoami), at home in $HOME, who keeps things in $env:LOCALAPPDATA"
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Thumbnails {
    [StructLayout(LayoutKind.Sequential)] struct Side { public int X, Y; }
    [ComImport, Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellItemImageFactory { [PreserveSig] int GetImage(Side size, int flags, out IntPtr bitmap); }
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern void SHCreateItemFromParsingName(string path, IntPtr context, ref Guid kind,
        [MarshalAs(UnmanagedType.Interface)] out IShellItemImageFactory item);
    [StructLayout(LayoutKind.Sequential)] struct Bitmap32 { public int Type, Width, Height, Stride; public short Planes, Bits; public IntPtr Pixels; }
    [DllImport("gdi32.dll")] static extern int GetObject(IntPtr thing, int size, out Bitmap32 about);
    public static int Width, Height; public static byte[] Bytes;
    // The number that Windows answers with: 0 if there is a thumbnail. Icons do not count.
    public static int Get(string path, int side) {
        var kind = typeof(IShellItemImageFactory).GUID;
        SHCreateItemFromParsingName(path, IntPtr.Zero, ref kind, out var item);
        var result = item.GetImage(new Side { X = side, Y = side }, 8, out var bitmap);
        if (result != 0) return result;
        GetObject(bitmap, Marshal.SizeOf<Bitmap32>(), out var about);
        (Width, Height, Bytes) = (about.Width, about.Height, new byte[about.Stride * about.Height]);
        Marshal.Copy(about.Pixels, Bytes, 0, Bytes.Length);
        return 0;
    }
}
'@

function Assert($what, $is) { if (-not $is) { throw "Not so: $what" }; Write-Output "OK: $what" }

# The name of a picture in the cache, as crates/flesh-viewport/src/portrait.rs makes it.
Add-Type 'public static class Fnv { public static string Name(byte[] text) { ulong n = 0xcbf29ce484222325; foreach (var b in text) n = unchecked((n ^ b) * 0x100000001b3); return n.ToString("x16") + ".png"; } }'

function Setup($arguments) {
    $ended = Start-Process msiexec "$arguments /qn /l*v `"$PWD/target/logs/explorer-setup.txt`"" -Wait -PassThru
    Assert "$arguments went well, code $($ended.ExitCode)" ($ended.ExitCode -eq 0)
}
$msi = "$PWD\target\downloads\Flesh-Carver-Windows.msi"
Setup "/i `"$msi`""

$cache = "$env:LOCALAPPDATA\FleshCarver\Portraits\v1"
$folder = "$HOME\Chlo$([char]0xEB)'s pictures"
New-Item -ItemType Directory -Force $cache, $folder | Out-Null
$sample = [IO.File]::ReadAllBytes("$PWD/crates/flesh-viewport/samples/arm.flesh")
function Creature($name, $lines) {
    [byte[]] $text = $sample + (, [byte]10 * $lines)
    [IO.File]::WriteAllBytes("$folder\$name.flesh", $text)
    "$cache\$([Fnv]::Name($text))"
}
function Thumbnail($name, $side = 256) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $result = [Thumbnails]::Get("$folder\$name.flesh", $side)
    if ($result -eq 0) {
        $size = [Drawing.Rectangle]::new(0, 0, [Thumbnails]::Width, [Thumbnails]::Height)
        $image = [Drawing.Bitmap]::new($size.Width, $size.Height, 'Format32bppPArgb')
        $inside = $image.LockBits($size, 'WriteOnly', 'Format32bppPArgb')
        [Runtime.InteropServices.Marshal]::Copy([Thumbnails]::Bytes, 0, $inside.Scan0, [Thumbnails]::Bytes.Length)
        $image.UnlockBits($inside)
        $image.Save("$PWD/target/pictures/explorer-$name-$side.png")
    }
    Write-Host "${name}: 0x$($result.ToString('x8')) after $($clock.ElapsedMilliseconds) ms"
    $result
}

Copy-Item packaging/clay-ball.png (Creature 'with' 1)
Creature 'without' 2 | Out-Null
Set-Content (Creature 'broken' 3) 'not a picture'
[IO.File]::WriteAllBytes((Creature 'half' 4), [IO.File]::ReadAllBytes("$PWD/packaging/clay-ball.png")[0..5000])
[IO.File]::WriteAllBytes("$folder\empty.flesh", @())

Assert 'a creature with a picture has a thumbnail' ((Thumbnail 'with') -eq 0)
Assert 'also a small one' ((Thumbnail 'with' 48) -eq 0)
Assert 'also a large one' ((Thumbnail 'with' 1024) -eq 0)
foreach ($name in 'without', 'broken', 'half', 'empty') {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Assert "'$name' has none" ((Thumbnail $name) -ne 0)
    Assert "and says so soon" ($clock.ElapsedMilliseconds -lt 5000)
}
Assert 'one works after those as well' ((Thumbnail 'with' 128) -eq 0)

# It appears a moment after saving.
$late = Creature 'late' 5
Thumbnail 'late' | Out-Null
Copy-Item packaging/clay-ball.png $late
Assert 'a picture that comes later is found' ((Thumbnail 'late') -eq 0)
$inside = Get-Process explorer -ErrorAction Ignore | ForEach-Object Modules | Where-Object ModuleName -eq 'flesh-carver-explorer.dll'
Assert 'it does not run inside Explorer' (-not $inside)

Setup "/x `"$msi`""
Assert 'the helper is gone' (-not (Test-Path 'HKCU:\Software\Classes\CLSID\{748B3AC8-5D9D-41B0-B5E8-2AAAE51B1AA2}'))
Assert 'and creatures have no thumbnail any more' ((Thumbnail 'with' 64) -ne 0)
Write-Output 'It all works.'
