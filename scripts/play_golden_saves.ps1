#!/usr/bin/env pwsh
# Build and launch all golden saves in the game's Load Game picker.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $repoRoot

& python3 scripts/saves/golden_saves.py
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

$saveDir = 'target/golden-saves'
$saveFiles = @(Get-ChildItem -LiteralPath $saveDir -Filter '*.save' -File)
# Match the game's Load Game order: LastWriteTime descending, then path
# descending with ordinal (not culture-aware) string comparison.
$saveTimes = @($saveFiles.LastWriteTime | Sort-Object -Descending -Unique)
$saves = @(
    foreach ($saveTime in $saveTimes) {
        $group = @($saveFiles | Where-Object { $_.LastWriteTime -eq $saveTime })
        $names = [string[]]($group.FullName)
        [System.Array]::Sort($names, [System.StringComparer]::Ordinal)
        [System.Array]::Reverse($names)
        foreach ($name in $names) {
            $group | Where-Object { $_.FullName -eq $name } | Select-Object -First 1
        }
    }
)
Write-Output 'Golden saves (match the number to the Load Game row):'
for ($index = 0; $index -lt $saves.Count; $index++) {
    Write-Output ("  {0}. {1}" -f ($index + 1), $saves[$index].BaseName)
}

& cargo run --locked -- --save-dir $saveDir
exit $LASTEXITCODE
