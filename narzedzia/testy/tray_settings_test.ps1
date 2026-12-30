# Test ustawień z tray: „Tryb oszczędny" (low_cpu) i „Szybkie dekodowanie" (beam 1 <-> 4).
# Użycie:  powershell -NoProfile -ExecutionPolicy Bypass -File narzedzia/testy/tray_settings_test.ps1
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class TS {
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr e);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
}
"@
function M4 { [TS]::mouse_event(0x0080,0,0,1,[UIntPtr]::Zero); Start-Sleep -Milliseconds 50; [TS]::mouse_event(0x0100,0,0,1,[UIntPtr]::Zero) }
function CfgVal([string]$key) {
  $l = Select-String -Path "$dir\config.toml" -Pattern "^$key\s*=" | Select-Object -First 1
  if ($l) { return (($l.Line -split '=', 2)[1]).Trim() } else { return '' }
}
$dir = '$dir'
$cfg = "$dir\config.toml"
$orig = Get-Content $cfg -Raw
$fail = 0
function Check($name, $cond) { if ($cond) { Write-Output "PASS $name" } else { Write-Output "FAIL $name"; $script:fail++ } }

$low0 = CfgVal 'low_cpu'
$beam0 = CfgVal 'beam'
Write-Output ("start: low_cpu=$low0 beam=$beam0")
Check 'config has low_cpu and beam keys' ($low0 -in @('true','false') -and $beam0 -in @('1','2','3','4'))

$app = Start-Process -FilePath "$dir\miniskryba.exe" -WorkingDirectory $dir -PassThru
Start-Sleep -Seconds 6
$w = [TS]::FindWindowW([NullString]::Value, 'miniskryba-overlay')
$tray = [TS]::FindWindowW('MiniSkrybaTrayClass', [NullString]::Value)

# CMD_LOWCPU = 4 -> przełącza tryb oszczędny (relatywnie do stanu początkowego)
$low1 = if ($low0 -eq 'true') { 'false' } else { 'true' }
[TS]::PostMessageW($tray, 0x0111, [IntPtr]4, [IntPtr]::Zero) | Out-Null
Start-Sleep -Milliseconds 700
Check 'tray toggles low_cpu (saved to config)' ((CfgVal 'low_cpu') -eq $low1)
[TS]::PostMessageW($tray, 0x0111, [IntPtr]4, [IntPtr]::Zero) | Out-Null
Start-Sleep -Milliseconds 700
Check 'tray toggles low_cpu back' ((CfgVal 'low_cpu') -eq $low0)

# CMD_FAST_BEAM = 5 -> przełącznik „Szybkie dekodowanie": 4 -> 1 -> 4
[TS]::PostMessageW($tray, 0x0111, [IntPtr]5, [IntPtr]::Zero) | Out-Null
Start-Sleep -Milliseconds 700
$b1 = CfgVal 'beam'
$expect1 = if ($beam0 -eq '4') { '1' } else { '4' }
Check 'fast decode toggle switches beam 1<->4' ($b1 -eq $expect1)
[TS]::PostMessageW($tray, 0x0111, [IntPtr]5, [IntPtr]::Zero) | Out-Null
Start-Sleep -Milliseconds 700
Check 'fast decode toggle back to start value' ((CfgVal 'beam') -eq $(if ($b1 -eq '1') { '4' } else { '1' }))

# CMD_TOP = 7 -> przełącznik „Okno na górze" (position top-center <-> bottom-center)
$pos0 = CfgVal 'position'
$pos1 = if ($pos0 -like '*top*') { '"bottom-center"' } else { '"top-center"' }
[TS]::PostMessageW($tray, 0x0111, [IntPtr]7, [IntPtr]::Zero) | Out-Null
Start-Sleep -Milliseconds 700
Check 'Okno na gorze toggles position in config' ((CfgVal 'position') -eq $pos1)
[TS]::PostMessageW($tray, 0x0111, [IntPtr]7, [IntPtr]::Zero) | Out-Null
Start-Sleep -Milliseconds 700
Check 'position toggled back' ((CfgVal 'position') -eq $pos0)

# dyktowanie nadal działa (start/stop)
M4; Start-Sleep -Milliseconds 1500
Check 'recording still works' ([TS]::IsWindowVisible($w))
M4; Start-Sleep -Milliseconds 2200
Check 'stop works' (-not [TS]::IsWindowVisible($w))

# Informacje… (CMD_ABOUT = 6) -> karta z opisem opcji i licencjami; Mouse4/skrót zamyka
[TS]::PostMessageW($tray, 0x0111, [IntPtr]6, [IntPtr]::Zero) | Out-Null
Start-Sleep -Milliseconds 900
Check 'Informacje opens card' ([TS]::IsWindowVisible($w))
M4; Start-Sleep -Milliseconds 900
Check 'toggle closes Informacje' (-not [TS]::IsWindowVisible($w))

$alive = -not $app.HasExited
Check 'app still running' $alive
Get-Process miniskryba -ErrorAction SilentlyContinue | Stop-Process -Force
Set-Content -Path $cfg -Value $orig -NoNewline
if ($fail -eq 0) { Write-Output 'TRAY SETTINGS TEST OK' } else { Write-Output "TRAY SETTINGS TEST FAILED ($fail)"; exit 1 }
