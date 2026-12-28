# Writes the Start menu entry that the installer ships (wix/main.wxs).
#
# Windows Installer's own Shortcut table cannot ask for "Run as
# administrator", so the entry is an ordinary .lnk file with that box ticked.
# Windows then shows its confirmation prompt at every start from the Start
# menu. cleancraft.exe itself stays "asInvoker".
#
# Build tooling only: it runs before "cargo wix" and is not shipped.
# Usage: ./wix/make-shortcut.ps1 -Output target/shortcut/CleanCraft.lnk

param([Parameter(Mandatory = $true)][string]$Output)

$ErrorActionPreference = 'Stop'

$full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
New-Item -ItemType Directory -Force (Split-Path $full) | Out-Null

# The installer always installs into Program Files\CleanCraft. The variable is
# kept in the file, so the entry also works where Program Files is elsewhere.
$folder = '%ProgramFiles%\CleanCraft'
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($full)
$link.TargetPath = "$folder\cleancraft.exe"
$link.WorkingDirectory = $folder
$link.IconLocation = "$folder\cleancraft.exe,0"
$link.Description = 'Local PC clean-up tool without telemetry'
$link.Save()

# LinkFlags is the 32-bit field at offset 0x14 of the header ([MS-SHLLINK]
# 2.1.1). RunAsUser is 0x2000: bit 0x20 of the second byte.
$bytes = [IO.File]::ReadAllBytes($full)
$bytes[0x15] = $bytes[0x15] -bor 0x20
[IO.File]::WriteAllBytes($full, $bytes)

Write-Host "Wrote $full"
