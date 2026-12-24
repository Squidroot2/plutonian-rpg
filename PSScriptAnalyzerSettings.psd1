@{
    # Run PSScriptAnalyzer's default rule set at Error and Warning severity.
    # Information-level rules stay advisory for now so style nits do not block CI.
    # Formatting rules (off by default) remain disabled until the repo adopts a
    # formatter baseline.
    Severity = @('Error', 'Warning')

    Rules = @{
        # Target PowerShell 7.0 across Linux and Windows.
        # PSUseCompatibleCmdlets stays disabled because its newest built-in
        # profile is core-6.1.0; PSUseCompatibleCommands covers PowerShell 7.0.
        PSUseCompatibleSyntax = @{
            Enable         = $true
            TargetVersions = @('7.0')
        }

        PSUseCompatibleCommands = @{
            Enable         = $true
            TargetProfiles = @(
                'ubuntu_x64_18.04_7.0.0_x64_3.1.2_core'
                'win-8_x64_10.0.17763.0_7.0.0_x64_3.1.2_core'
            )
        }

        PSUseCompatibleTypes = @{
            Enable         = $true
            TargetProfiles = @(
                'ubuntu_x64_18.04_7.0.0_x64_3.1.2_core'
                'win-8_x64_10.0.17763.0_7.0.0_x64_3.1.2_core'
            )
        }
    }
}
