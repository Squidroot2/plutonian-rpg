#!/usr/bin/env pwsh
# Run one desktop smoke scenario: scripts/smoke.ps1 <test|world|nemi|quest-tracking|drill|statuses|audio|console> [game arguments...]
#
# The scenarios render the real game and need the GPU. Agent sandboxes
# (Codex's bubblewrap sandbox, for one) present a synthetic /dev without
# /dev/dri, so a sandboxed run dies with Bevy's "could not detect a GPU"
# even on a host with a working GPU. Check for the devices first and say
# that plainly, instead of letting the misleading error through: this
# script must run outside the sandbox.
#
# The /dev/dri check is Linux-only: Windows and macOS have no /dev/dri,
# and a sandbox that hides GPU devices there does not present this way.
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [string]$Scenario,

    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$GameArguments
)

$ErrorActionPreference = 'Stop'

if ($Scenario -cnotin @('test', 'world', 'nemi', 'quest-tracking', 'drill', 'statuses', 'audio', 'console')) {
    [Console]::Error.WriteLine("usage: scripts/smoke.ps1 <test|world|nemi|quest-tracking|drill|statuses|audio|console> [game arguments...]")
    exit 2
}

if ($IsLinux -and -not (Test-Path -LiteralPath '/dev/dri')) {
    [Console]::Error.WriteLine('smoke.ps1: no GPU devices at /dev/dri - this process is running in a')
    [Console]::Error.WriteLine('smoke.ps1: sandbox that hides the GPU. Rerun outside the sandbox')
    [Console]::Error.WriteLine('smoke.ps1: (escalated); do not report the scenario as un-runnable')
    [Console]::Error.WriteLine('smoke.ps1: on this host based on this failure.')
    exit 1
}

Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)

& cargo run --locked --features smoke -- "--smoke-$Scenario" @GameArguments
exit $LASTEXITCODE
