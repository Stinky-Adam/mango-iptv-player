# Makes the Windows installer, in src-tauri\target\installer\release\bundle\nsis.
# The README says which files it needs in src-tauri\lib.
$ErrorActionPreference = 'Stop'
$project = Split-Path $PSScriptRoot
$needed = 'libmpv-2.dll', 'libmpv-wrapper.dll', 'deps\mpv.exe', 'deps\ffmpeg.exe', 'deps\yt-dlp.exe', 'deps\vulkan-1.dll',
  'runtime\vulkan-1.dll', 'runtime\vcruntime140.dll'
$missing = $needed | Where-Object { -not (Test-Path "$project\src-tauri\lib\$_") }
if ($missing) { throw "Missing in src-tauri\lib: $($missing -join ', '). See the README." }

# Rust puts the place of its files in the program, which has the name of the Windows account in it.
$separator = [char]0x1f
$env:CARGO_ENCODED_RUSTFLAGS = @(
  "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo"
  "--remap-path-prefix=$env:USERPROFILE=home"
  "--remap-path-prefix=$project=mangoiptv"
  '-Clink-arg=/PDBALTPATH:%_PDB%'
) -join $separator
# The same for the parts in C.
$env:CL = "/d1trimfile:`"$env:USERPROFILE\\`""
# Its own folder, as other flags would make the development build start all over again.
$env:CARGO_TARGET_DIR = "$project\src-tauri\target\installer"
$env:NG_CLI_ANALYTICS = 'false'
Set-Location $project
# Progress counts as an error to Windows PowerShell when it's written to a file.
$ErrorActionPreference = 'Continue'
npm.cmd run tauri build '--' --config src-tauri\tauri.installer.conf.json
exit $LASTEXITCODE
