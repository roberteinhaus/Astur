param([string]$Tag)

$ErrorActionPreference = 'Stop'
# The first version in each manifest is the package (RSB: workspace) version.
$manifests = 'crates\astur\Cargo.toml', 'crates\astur-config\Cargo.toml',
             'crates\astur-settings\Cargo.toml', 'rsb\Cargo.toml'
$found = @(Select-String -List -Pattern '^version = "([^"]+)"' -Path $manifests)
$found += Select-String -List -Pattern '^#define AppVersion "([^"]+)"' -Path packaging\astur.iss
$found | ForEach-Object { "$($_.Path): $($_.Matches[0].Groups[1].Value)" }
$versions = @($found | ForEach-Object { $_.Matches[0].Groups[1].Value } | Sort-Object -Unique -CaseSensitive)
if ($found.Count -ne 5 -or $versions.Count -ne 1) {
    throw 'Versions disagree or one is missing'
}
if ($PSBoundParameters.ContainsKey('Tag') -and $Tag -cne "v$($versions[0])") {
    throw "Release tag '$Tag' must match v$($versions[0])"
}
