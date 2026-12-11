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
$saves = @(
    Get-ChildItem -LiteralPath $saveDir -Filter '*.save' -File |
        Sort-Object -Property @(
            @{ Expression = 'LastWriteTime'; Descending = $true }
            @{ Expression = 'FullName'; Descending = $true }
        )
)
Write-Output 'Golden saves (match the number to the Load Game row):'
for ($index = 0; $index -lt $saves.Count; $index++) {
    Write-Output ("  {0}. {1}" -f ($index + 1), $saves[$index].BaseName)
}

& cargo run --locked -- --save-dir $saveDir
exit $LASTEXITCODE
