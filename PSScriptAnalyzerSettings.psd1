@{
    # Run PSScriptAnalyzer's default rule set at Error and Warning severity.
    # Information-level rules stay advisory for now so style nits do not block CI.
    # Formatting rules (off by default) and compatibility rules
    # (PSUseCompatibleSyntax / PSUseCompatibleCmdlets) remain disabled until the
    # repo adopts a minimum PowerShell 7.x version and formatter baseline.
    Severity = @('Error', 'Warning')
}
