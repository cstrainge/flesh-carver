# Asks Windows for the thumbnails of creatures the way Explorer does, with Flesh Carver installed.
# Pictures go to target/pictures. This writes to the cache of whoever runs it, so it is for
# GitHub's computers.
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/../.."
New-Item -ItemType Directory -Force target/pictures | Out-Null

# Whoever has administrator rights in use, as on GitHub, gets no helpers that are installed for one
# person only. So this gives those rights up first, and then runs the way Explorer normally does.
Add-Type @'
using System; using System.ComponentModel; using System.Runtime.InteropServices;
public static class Rights {
    [StructLayout(LayoutKind.Sequential)] struct Label { public IntPtr Sid; public int Attributes; }
    [DllImport("kernel32.dll")] static extern IntPtr GetCurrentProcess();
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool OpenProcessToken(IntPtr process, int access, out IntPtr token);
    [DllImport("advapi32.dll", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool ConvertStringSidToSid(string text, out IntPtr sid);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool SetTokenInformation(IntPtr token, int kind, ref Label label, int size);
    public static void GiveUp() {
        if (!OpenProcessToken(GetCurrentProcess(), 0x88, out var token)) throw new Win32Exception();
        if (!ConvertStringSidToSid("S-1-16-8192", out var sid)) throw new Win32Exception();
        var label = new Label { Sid = sid, Attributes = 0x20 };
        if (!SetTokenInformation(token, 25, ref label, Marshal.SizeOf<Label>() + 12)) throw new Win32Exception();
    }
}
'@
[Rights]::GiveUp()
whoami /groups | Select-String 'Label'
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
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

explorer.exe $folder
Start-Sleep -Seconds 12
$screen = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$image = New-Object Drawing.Bitmap $screen.Width, $screen.Height
[Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size)
$image.Save("$PWD/target/pictures/explorer.png")
Write-Output 'It all works.'
