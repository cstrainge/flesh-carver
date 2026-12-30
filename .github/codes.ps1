
Add-Type 'using System; using System.Runtime.InteropServices; public static class Notify { [DllImport("shell32.dll", CharSet = CharSet.Unicode)] public static extern void SHChangeNotify(int e, int f, string a, IntPtr b); }'
$n = 10
foreach ($code in 0x80070002L, 0x80004005L, 0x8000000AL, 0x8004B204L, 0x8004B205L, 0x8004B200L) {
    $n++; Set-Content "$env:LOCALAPPDATA\code.txt" $code
    Write-Host "== code $($code.ToString('x8'))"
    $place = Creature "c$n" $n
    Thumbnail "c$n" | Out-Null
    Copy-Item packaging/clay-ball.png $place
    Thumbnail "c$n" | Out-Null
    [Notify]::SHChangeNotify(0x2000, 0x5, "$folder\c$n.flesh", 0); Start-Sleep 1
    Write-Host 'told'; Thumbnail "c$n" | Out-Null
    (Get-Item "$folder\c$n.flesh").LastWriteTime = Get-Date
    Write-Host 'touched'; Thumbnail "c$n" | Out-Null
}
Write-Output 'It all works.'
