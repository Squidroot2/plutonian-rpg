@{
    # Run PSScriptAnalyzer's default rule set at Error and Warning severity.
    # Information-level rules stay advisory for now so style nits do not block CI.
    # Formatting rules (off by default) remain disabled until the repo adopts a
    # formatter baseline.
    Severity = @('Error', 'Warning')

    Rules = @{
        # Target PowerShell 7.6 (note: PSScriptAnalyzer 1.25.0 matches major
        # version only, so '7.6' maps to 7.0 internally).
        # PSUseCompatibleCmdlets / PSUseCompatibleCommands / PSUseCompatibleTypes
        # remain disabled because PSScriptAnalyzer 1.25.0 ships no built-in 7.6
        # profiles (newest are core-6.1.0 and 7.0.0).
        PSUseCompatibleSyntax = @{
            Enable         = $true
            TargetVersions = @('7.6')
        }
    }
}
