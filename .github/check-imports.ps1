# Added by Robert Einhaus in 2026 (fork of Page011/Astur).
# Fails when an exe needs the Visual C++ runtime, which Windows does not come
# with (.cargo/config.toml links it in), or does not limit its DLLs to System32
# (build.rs). Usage: check-imports.ps1 <exe>...
$ErrorActionPreference = 'Stop'
$bad = $false
foreach ($exe in $args) {
    $bytes = [IO.File]::ReadAllBytes((Resolve-Path $exe).Path)
    $text = [Text.Encoding]::Latin1.GetString($bytes)
    $needs = [regex]::Matches($text, '(?i)\b(vcruntime|msvcp|concrt)\d+\w*\.dll') | ForEach-Object Value | Sort-Object -Unique
    # DependentLoadFlags: the load config directory (10), 78 bytes in (PE32+).
    $pe = [BitConverter]::ToInt32($bytes, 60)
    $opt = $pe + 24
    $rva = [BitConverter]::ToInt32($bytes, $opt + 112 + 80)
    $sections = $opt + [BitConverter]::ToUInt16($bytes, $pe + 20)
    $flags = 0
    for ($i = 0; $i -lt [BitConverter]::ToUInt16($bytes, $pe + 6); $i++) {
        $s = $sections + 40 * $i
        $va = [BitConverter]::ToInt32($bytes, $s + 12)
        if ($rva -ge $va -and $rva -lt $va + [BitConverter]::ToInt32($bytes, $s + 16)) {
            $flags = [BitConverter]::ToUInt16($bytes, $rva - $va + [BitConverter]::ToInt32($bytes, $s + 20) + 78)
        }
    }
    '{0}: runtime {1}, load flags 0x{2:x}' -f $exe, ($(if ($needs) { $needs -join ' ' } else { 'built in' })), $flags
    if ($needs -or $flags -ne 0x800) { $bad = $true }
}
if ($bad) { Write-Error 'An exe needs the Visual C++ runtime or loads DLLs from its own folder.' }
