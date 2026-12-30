# Test dymny MiniSkryba (bez człowieka): start, tray, hotkey Mouse4, przeciąganie, zrzut.
# Użycie:  powershell -NoProfile -ExecutionPolicy Bypass -File narzedzia/testy/smoke.ps1 [-Shot <png>]
# Wymaga: out/aplikacja/miniskryba.exe, modele w out/aplikacja/models, skonfigurowany hotkey = Mouse4.
param([string]$Shot = "$env:TEMP\miniskryba_overlay.png")
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class TD {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("shell32.dll")] public static extern int Shell_NotifyIconGetRect(ref NID id, out RECT r);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct GUID { public uint d1; public ushort d2, d3; public byte b0,b1,b2,b3,b4,b5,b6,b7; }
  [StructLayout(LayoutKind.Sequential)] public struct NID { public uint cbSize; public IntPtr hWnd; public uint uID; public GUID guid; }
}
"@
function M4 { [TD]::mouse_event(0x0080,0,0,1,[UIntPtr]::Zero); Start-Sleep -Milliseconds 50; [TD]::mouse_event(0x0100,0,0,1,[UIntPtr]::Zero) }
$dir = '$dir'
Remove-Item "$dir\window_pos.txt" -ErrorAction SilentlyContinue
$p = Start-Process -FilePath "$dir\miniskryba.exe" -WorkingDirectory $dir -PassThru
Start-Sleep -Seconds 6
$w = [TD]::FindWindowW([NullString]::Value, 'miniskryba-overlay')
$tray = [TD]::FindWindowW('MiniSkrybaTrayClass', [NullString]::Value)
$fail = 0
function Check($name, $cond) { if ($cond) { Write-Output "PASS $name" } else { Write-Output "FAIL $name"; $script:fail++ } }
Check 'overlay window exists' ($w -ne [IntPtr]::Zero)
Check 'tray window exists' ($tray -ne [IntPtr]::Zero)
Check 'starts hidden' (-not [TD]::IsWindowVisible($w))
$id = New-Object TD+NID; $id.cbSize = [System.Runtime.InteropServices.Marshal]::SizeOf($id); $id.hWnd = $tray; $id.uID = 1
$tr = New-Object TD+RECT
Check 'tray icon registered' (([TD]::Shell_NotifyIconGetRect([ref]$id, [ref]$tr)) -eq 0)
# tray left click (WM_APP+1, lparam WM_LBUTTONUP)
[TD]::PostMessageW($tray, 0x8001, [IntPtr]::Zero, [IntPtr]0x0202) | Out-Null
Start-Sleep -Milliseconds 1500
Check 'tray click shows+records' ([TD]::IsWindowVisible($w))
$r = New-Object TD+RECT; [TD]::GetWindowRect($w, [ref]$r) | Out-Null
Add-Type -AssemblyName System.Drawing
$ww = $r.R - $r.L; $hh = $r.B - $r.T
$bmp = New-Object System.Drawing.Bitmap $ww, $hh
[System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen($r.L, $r.T, 0, 0, (New-Object System.Drawing.Size $ww, $hh))
$bmp.Save($Shot, [System.Drawing.Imaging.ImageFormat]::Png)
Write-Output "shot: $Shot (${ww}x${hh}) rect=($($r.L),$($r.T))-($($r.R),$($r.B))"
# drag header by (-150,-90)
$sx = [int](($r.L + $r.R) / 2); $sy = $r.T + 18
[TD]::SetCursorPos($sx, $sy) | Out-Null; Start-Sleep -Milliseconds 250
[TD]::mouse_event(0x0002,0,0,0,[UIntPtr]::Zero); Start-Sleep -Milliseconds 150
for ($i = 1; $i -le 9; $i++) { [TD]::SetCursorPos($sx - 16 * $i, $sy - 10 * $i) | Out-Null; Start-Sleep -Milliseconds 25 }
[TD]::mouse_event(0x0004,0,0,0,[UIntPtr]::Zero); Start-Sleep -Milliseconds 700
$r2 = New-Object TD+RECT; [TD]::GetWindowRect($w, [ref]$r2) | Out-Null
# Dolna krawędź jest zakotwiczona (okno rośnie w górę, gdy dojdzie linia podglądu z szumu mikrofonu) —
# porównujemy L/R/B: przeciągnięcie okna przesunęłoby je, samo zwiększenie wysokości zmienia tylko T.
Check 'drag does not move window (drag removed)' ($r2.L -eq $r.L -and $r2.R -eq $r.R -and $r2.B -eq $r.B)
Check 'no window_pos.txt (drag removed)' (-not (Test-Path "$dir\window_pos.txt"))
# Mouse4: stop (transcribe+pasted/hide) ; second toggle starts again
M4; Start-Sleep -Milliseconds 2500
Check 'Mouse4 stops (hidden after short/empty recording)' (-not [TD]::IsWindowVisible($w))
M4; Start-Sleep -Milliseconds 1200
Check 'Mouse4 starts recording again' ([TD]::IsWindowVisible($w))
M4; Start-Sleep -Milliseconds 1200
$ps = Get-Process miniskryba -ErrorAction SilentlyContinue | Select-Object -First 1
Write-Output ("info: RAM=" + [math]::Round($ps.WorkingSet64/1MB,1) + " MB")
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
if ($fail -eq 0) { Write-Output 'SMOKE OK' } else { Write-Output "SMOKE FAILED ($fail)"; exit 1 }
