# Test P1: (1) uszkodzony config -> kopia config.toml.bad + naprawa; (2) zajęty skrót -> komunikat w nakładce.
# Użycie: powershell -NoProfile -ExecutionPolicy Bypass -File narzedzia/testy/p1_fixes_test.ps1
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class P1 {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool RegisterHotKey(IntPtr h, int id, uint mods, uint vk);
  [DllImport("user32.dll")] public static extern bool UnregisterHotKey(IntPtr h, int id);
}
"@
$dir = '$dir'
$cfg = "$dir\config.toml"
$bad = "$dir\config.toml.bad"
$orig = Get-Content $cfg -Raw
$fail = 0
function Check($name, $cond) { if ($cond) { Write-Output "PASS $name" } else { Write-Output "FAIL $name"; $script:fail++ } }
function KillApp { Get-Process miniskryba -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep -Milliseconds 500 }

# --- (1) uszkodzony config ---
KillApp
Remove-Item $bad -ErrorAction SilentlyContinue
Set-Content -Path $cfg -Value "hotkey = [`nbroken toml" -NoNewline
$app = Start-Process -FilePath "$dir\miniskryba.exe" -WorkingDirectory $dir -PassThru
Start-Sleep -Seconds 6
Check 'broken config backed up to config.toml.bad' (Test-Path $bad)
Check 'bad backup keeps broken content' ((Get-Content $bad -Raw) -match 'broken toml')
$repaired = Get-Content $cfg -Raw
Check 'config.toml repaired (has hotkey line)' ($repaired -match 'hotkey\s*=\s*"')
KillApp
Remove-Item $bad -ErrorAction SilentlyContinue
Set-Content -Path $cfg -Value $orig -NoNewline

# --- (2) zajęty skrót klawiaturowy ---
$cfgTmp = $orig -replace 'hotkey\s*=\s*"[^"]*"', 'hotkey = "Ctrl+Shift+Space"'
Set-Content -Path $cfg -Value $cfgTmp -NoNewline
$ok = [P1]::RegisterHotKey([IntPtr]::Zero, 77, 0x0002 -bor 0x0004, 0x20)   # MOD_CONTROL|MOD_SHIFT + VK_SPACE
Check 'test registered Ctrl+Shift+Space (occupies it)' $ok
$app = Start-Process -FilePath "$dir\miniskryba.exe" -WorkingDirectory $dir -PassThru
$w = [IntPtr]::Zero
$seen = $false
for ($i = 0; $i -lt 40; $i++) {
  Start-Sleep -Milliseconds 250
  $w = [P1]::FindWindowW([NullString]::Value, 'miniskryba-overlay')
  if ($w -ne [IntPtr]::Zero -and [P1]::IsWindowVisible($w)) { $seen = $true; break }
}
Check 'occupied hotkey shows error card' $seen
[P1]::UnregisterHotKey([IntPtr]::Zero, 77) | Out-Null
KillApp
Set-Content -Path $cfg -Value $orig -NoNewline
if ($fail -eq 0) { Write-Output 'P1 FIXES TEST OK' } else { Write-Output "P1 FIXES TEST FAILED ($fail)"; exit 1 }
