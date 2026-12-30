# Test wyciszania innych aplikacji na czas nagrywania (mute_others).
# Użycie:  powershell -NoProfile -ExecutionPolicy Bypass -File narzedzia/testy/mute_test.ps1
# Wymaga: ffplay (ffmpeg, w PATH) — tworzy prawdziwą sesję WASAPI z własnym PID;
#         zbudowane example audio_sessions (cargo build --release --example audio_sessions).
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class MT {
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, UIntPtr e);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
}
"@
function M4 { [MT]::mouse_event(0x0080,0,0,1,[UIntPtr]::Zero); Start-Sleep -Milliseconds 50; [MT]::mouse_event(0x0100,0,0,1,[UIntPtr]::Zero) }
function MuteOf([int]$procId) {
  $out = & (Join-Path $PSScriptRoot '..\tiny-dictate\target\release\examples\audio_sessions.exe')
  foreach ($l in $out) { if ($l -match "^$procId\tactive\tmute=(\d)") { return [int]$Matches[1] } }
  return -1
}
$dir = '$dir'
$ffplay = (Get-Command ffplay -ErrorAction Stop).Source
$fail = 0
function Check($name, $cond) { if ($cond) { Write-Output "PASS $name" } else { Write-Output "FAIL $name"; $script:fail++ } }

# „film w tle": ffplay w pętli = prawdziwa sesja audio z własnym PID
$p1 = Start-Process -FilePath $ffplay -ArgumentList '-nodisp','-loop','0','-loglevel','quiet','C:\Windows\Media\tada.wav' -PassThru -WindowStyle Hidden
Start-Sleep -Seconds 2
$m0 = MuteOf $p1.Id
Write-Output "player pid=$($p1.Id) mute_before=$m0"
Check 'player session active and unmuted' ($m0 -eq 0)

$app = Start-Process -FilePath "$dir\miniskryba.exe" -WorkingDirectory $dir -PassThru
Start-Sleep -Seconds 6
$tray = [MT]::FindWindowW('MiniSkrybaTrayClass', [NullString]::Value)

M4   # start nagrywania
Start-Sleep -Milliseconds 1800
$m1 = MuteOf $p1.Id
Check 'recording mutes other app' ($m1 -eq 1)

# nowa sesja audio uruchomiona już w trakcie nagrywania -> ticker też wycisza
$p2 = Start-Process -FilePath $ffplay -ArgumentList '-nodisp','-loop','0','-loglevel','quiet','C:\Windows\Media\chimes.wav' -PassThru -WindowStyle Hidden
Start-Sleep -Milliseconds 1800
$m2 = MuteOf $p2.Id
Check 'session started during recording also muted (ticker)' ($m2 -eq 1)
Check 'first session still muted' ((MuteOf $p1.Id) -eq 1)
Stop-Process -Id $p2.Id -Force -ErrorAction SilentlyContinue

M4   # stop -> transkrypcja (pusto) -> unmute
Start-Sleep -Milliseconds 2000
$m3 = MuteOf $p1.Id
Check 'stop restores other app audio' ($m3 -eq 0)

# wyjście z tray (Zakończ) w trakcie nagrywania musi przywrócić dźwięk
M4; Start-Sleep -Milliseconds 1500
Check 'muted again while recording' ((MuteOf $p1.Id) -eq 1)
if ($tray -ne [IntPtr]::Zero) { [MT]::PostMessageW($tray, 0x0111, [IntPtr]2, [IntPtr]::Zero) | Out-Null }  # WM_COMMAND, CMD_EXIT=2
Start-Sleep -Milliseconds 1800
$alive = [bool](Get-Process miniskryba -ErrorAction SilentlyContinue)
$m5 = MuteOf $p1.Id
Check 'tray exit stops app' (-not $alive)
Check 'tray exit restores audio' ($m5 -eq 0)

Stop-Process -Id $p1.Id -Force -ErrorAction SilentlyContinue
Get-Process miniskryba -ErrorAction SilentlyContinue | Stop-Process -Force
if ($fail -eq 0) { Write-Output 'MUTE TEST OK' } else { Write-Output "MUTE TEST FAILED ($fail)"; exit 1 }
