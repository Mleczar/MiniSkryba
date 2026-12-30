# Test poprawek z audytu r2 (etap 11):
#  (A) druga instancja nie startuje (mutex jednej instancji),
#  (B) „Zmień skrót": przechwycenie nowej kombinacji klawiatury zapisuje config dopiero po udanej rejestracji i działa od razu,
#  (C) powrót na Mouse4 przez tryb edycji,
#  (D) „Informacje…" w trakcie „Zmień skrót": tryb przechwytywania domknięty (M4 zamyka kartę, potem nagrywa).
#  Rollback po nieudanej rejestracji (kombinacja zajęta) jest w testach jednostkowych cargo: `reg_result_*` (ui.rs).
# Użycie: powershell -NoProfile -ExecutionPolicy Bypass -File narzedzia/testy/audyt_r2_test.ps1
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class R2 {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
}
"@
function M4 { [R2]::mouse_event(0x0080,0,0,1,[UIntPtr]::Zero); Start-Sleep -Milliseconds 60; [R2]::mouse_event(0x0100,0,0,1,[UIntPtr]::Zero) }
function Combo([byte[]]$mods, [byte]$key) {
  foreach ($m in $mods) { [R2]::keybd_event($m, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 30 }
  [R2]::keybd_event($key, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60
  [R2]::keybd_event($key, 0, 2, [UIntPtr]::Zero)
  [array]::Reverse($mods); foreach ($m in $mods) { [R2]::keybd_event($m, 0, 2, [UIntPtr]::Zero); Start-Sleep -Milliseconds 30 }
}
function HotkeyCfg { $l = Select-String -Path "$dir\config.toml" -Pattern '^hotkey\s*=' | Select-Object -First 1; if ($l) { return ($l.Line -replace '^hotkey\s*=\s*"','' -replace '"\s*$','') } else { return '' } }
$dir = '$dir'
$cfg = "$dir\config.toml"
$orig = Get-Content $cfg -Raw
$fail = 0
function Check($name, $cond) { if ($cond) { Write-Output "PASS $name" } else { Write-Output "FAIL $name"; $script:fail++ } }
function KillApp { Get-Process miniskryba -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Milliseconds 500 }

KillApp
if ((HotkeyCfg) -ne 'Mouse4') { Write-Output "UWAGA: config hotkey=$(HotkeyCfg) (test zaklada Mouse4)" }

# --- (A) druga instancja ---
$app = Start-Process -FilePath "$dir\miniskryba.exe" -WorkingDirectory $dir -PassThru
Start-Sleep -Seconds 6
$w = [R2]::FindWindowW([NullString]::Value, 'miniskryba-overlay')
$tray = [R2]::FindWindowW('MiniSkrybaTrayClass', [NullString]::Value)
$p2 = Start-Process -FilePath "$dir\miniskryba.exe" -WorkingDirectory $dir -PassThru
Start-Sleep -Seconds 3
$count = @(Get-Process miniskryba -ErrorAction SilentlyContinue).Count
Check 'second instance exits (single-instance mutex)' ($count -eq 1)

# --- (B) zmiana skrotu na klawiature (Ctrl+Shift+J) ---
[R2]::PostMessageW($tray, 0x0111, [IntPtr]3, [IntPtr]::Zero) | Out-Null   # CMD_HOTKEY
Start-Sleep -Milliseconds 1500
Combo @(0x11, 0x10) 0x4A
Start-Sleep -Milliseconds 1500
Check 'new keyboard combo saved to config after registering' ((HotkeyCfg) -eq 'Ctrl+Shift+J')
Check 'edit card hidden after capture' (-not [R2]::IsWindowVisible($w))
Combo @(0x11, 0x10) 0x4A; Start-Sleep -Milliseconds 1300
Check 'new keyboard combo starts recording immediately' ([R2]::IsWindowVisible($w))
Combo @(0x11, 0x10) 0x4A; Start-Sleep -Milliseconds 2000

# --- (C) powrot na Mouse4 ---
[R2]::PostMessageW($tray, 0x0111, [IntPtr]3, [IntPtr]::Zero) | Out-Null
Start-Sleep -Milliseconds 1500
M4; Start-Sleep -Milliseconds 1300
Check 'mouse button captured back (Mouse4 in config)' ((HotkeyCfg) -eq 'Mouse4')

# --- (D) Informacje w trakcie Zmien skrot ---
[R2]::PostMessageW($tray, 0x0111, [IntPtr]3, [IntPtr]::Zero) | Out-Null   # CMD_HOTKEY (tryb edycji)
Start-Sleep -Milliseconds 1300
[R2]::PostMessageW($tray, 0x0111, [IntPtr]6, [IntPtr]::Zero) | Out-Null   # CMD_ABOUT
Start-Sleep -Milliseconds 900
Check 'Informacje card opens during edit mode' ([R2]::IsWindowVisible($w))
M4; Start-Sleep -Milliseconds 900
Check 'M4 closes Informacje (capturing was cleared)' (-not [R2]::IsWindowVisible($w))
M4; Start-Sleep -Milliseconds 1300
Check 'M4 records again after Informacje-during-edit' ([R2]::IsWindowVisible($w))
M4; Start-Sleep -Milliseconds 1600

KillApp
Set-Content -Path $cfg -Value $orig -NoNewline
if ($fail -eq 0) { Write-Output 'AUDYT R2 TEST OK' } else { Write-Output "AUDYT R2 TEST FAILED ($fail)"; exit 1 }
