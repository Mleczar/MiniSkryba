# Test „Zmień hotkey…" z tray: przechwycenie Ctrl+Shift+Space, zapis do config.toml,
# przełączenie na żywo, potem powrót na Mouse4 przez hook myszy.
# Użycie:  powershell -NoProfile -ExecutionPolicy Bypass -File narzedzia/testy/hotkey_test.ps1
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class HT {
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr e);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
}
"@
function M4 { [HT]::mouse_event(0x0080,0,0,1,[UIntPtr]::Zero); Start-Sleep -Milliseconds 50; [HT]::mouse_event(0x0100,0,0,1,[UIntPtr]::Zero) }
function KeyCombo([byte[]]$mods, [byte]$key) {
  foreach ($m in $mods) { [HT]::keybd_event($m, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 30 }
  [HT]::keybd_event($key, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60
  [HT]::keybd_event($key, 0, 2, [UIntPtr]::Zero)
  [array]::Reverse($mods); foreach ($m in $mods) { [HT]::keybd_event($m, 0, 2, [UIntPtr]::Zero); Start-Sleep -Milliseconds 30 }
}
function HotkeyCfg { $l = Select-String -Path "$dir\config.toml" -Pattern '^hotkey\s*=' | Select-Object -First 1; if ($l) { return ($l.Line -replace '^hotkey\s*=\s*"','' -replace '"\s*$','') } else { return '' } }
$dir = '$dir'
$cfg = "$dir\config.toml"
$orig = (Get-Content $cfg -Raw)
$fail = 0
function Check($name, $cond) { if ($cond) { Write-Output "PASS $name" } else { Write-Output "FAIL $name"; $script:fail++ } }

$app = Start-Process -FilePath "$dir\miniskryba.exe" -WorkingDirectory $dir -PassThru
Start-Sleep -Seconds 6
$w = [HT]::FindWindowW([NullString]::Value, 'miniskryba-overlay')
$tray = [HT]::FindWindowW('MiniSkrybaTrayClass', [NullString]::Value)
Write-Output ("start hotkey=" + (HotkeyCfg))

# tray -> „Zmień hotkey…" (WM_COMMAND, CMD_HOTKEY = 3)
[HT]::PostMessageW($tray, 0x0111, [IntPtr]3, [IntPtr]::Zero) | Out-Null
Start-Sleep -Milliseconds 1500
$fg = [HT]::GetForegroundWindow()
Write-Output ("edit mode: overlay_visible=" + [HT]::IsWindowVisible($w) + " focused=" + ($fg -eq $w))

# podaj Ctrl+Shift+Space
KeyCombo @(0x11, 0x10) 0x20
Start-Sleep -Milliseconds 1500
$hk1 = HotkeyCfg
Write-Output "po zmianie hotkey=$hk1"
Check 'captured keyboard combo saved to config' ($hk1 -eq 'Ctrl+Shift+Space')

# nowy hotkey ma działać od razu: wciśnij Ctrl+Shift+Space -> nagrywanie
KeyCombo @(0x11, 0x10) 0x20
Start-Sleep -Milliseconds 1200
Check 'new keyboard hotkey starts recording live' ([HT]::IsWindowVisible($w))
KeyCombo @(0x11, 0x10) 0x20
Start-Sleep -Milliseconds 2200
Check 'new keyboard hotkey stops recording' (-not [HT]::IsWindowVisible($w))

# zmiana na Mouse4 przez tryb edycji + przycisk boczny myszy
[HT]::PostMessageW($tray, 0x0111, [IntPtr]3, [IntPtr]::Zero) | Out-Null
Start-Sleep -Milliseconds 1500
M4
Start-Sleep -Milliseconds 1500
$hk2 = HotkeyCfg
Write-Output "po zmianie hotkey=$hk2"
Check 'captured mouse button saved to config' ($hk2 -eq 'Mouse4')

# Mouse4 ma znów działać
M4; Start-Sleep -Milliseconds 1200
Check 'Mouse4 hotkey active again' ([HT]::IsWindowVisible($w))
M4; Start-Sleep -Milliseconds 2200
Check 'Mouse4 stops recording' (-not [HT]::IsWindowVisible($w))

# Esc anuluje edycję (config bez zmian)
[HT]::PostMessageW($tray, 0x0111, [IntPtr]3, [IntPtr]::Zero) | Out-Null
Start-Sleep -Milliseconds 1200
[HT]::keybd_event(0x1B, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60; [HT]::keybd_event(0x1B, 0, 2, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 800
Check 'Esc cancels edit (config unchanged)' ((HotkeyCfg) -eq 'Mouse4')

Get-Process miniskryba -ErrorAction SilentlyContinue | Stop-Process -Force
Set-Content -Path $cfg -Value $orig -NoNewline   # przywróć config sprzed testu
if ($fail -eq 0) { Write-Output 'HOTKEY TEST OK' } else { Write-Output "HOTKEY TEST FAILED ($fail)"; exit 1 }
