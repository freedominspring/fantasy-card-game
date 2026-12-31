# Run only on an ephemeral Windows runner. Never replace an existing installation.
param(
    [Parameter(Mandatory)][string] $SetupPath,
    [Parameter(Mandatory)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string] $ExpectedSha,
    [Parameter(Mandatory)][string] $SourceRoot
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or $env:FCG_TEST_RUNNER -ne 'github-hosted') {
    throw 'Setup tests require a clean GitHub-hosted Windows runner.'
}

$main = 'Fantasy Card Game'
$second = "$main (Second Copy)"
$base = Join-Path $env:LOCALAPPDATA 'Programs\Melodium House'
$game = Join-Path $base $main
$other = Join-Path $base $second
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MelodiumHouse.FantasyCardGame'
$otherKey = "$key.Second"
$desktop = [Environment]::GetFolderPath('DesktopDirectory')
$programs = [Environment]::GetFolderPath('Programs')
$archive = Join-Path $game 'Source Code\FantasyCardGame-source.zip'
$exe = 'fantasy-card-game.exe'

function Assert-Absent([string[]] $Paths) {
    foreach ($path in $Paths) {
        if (Test-Path -LiteralPath $path) { throw "Unexpected existing path $path" }
    }
}

function Invoke-Setup([string[]] $Options = @()) {
    $arguments = @('/S') + $Options
    Write-Host "Running Setup $arguments"
    $process = Start-Process -FilePath $SetupPath -ArgumentList $arguments -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "Setup $arguments failed with exit code $($process.ExitCode)" }
}

function Assert-Installed([string] $Folder, [string] $Registration) {
    $entry = Get-ItemProperty -LiteralPath $Registration
    if ($entry.InstallLocation -ne $Folder -or $entry.DisplayName -ne (Split-Path $Folder -Leaf)) {
        throw "Incorrect registration for $Folder"
    }
    if ($entry.ModifyPath -ne ('"{0}\Maintenance.exe"' -f $Folder) -or
        -not (Test-Path -LiteralPath "$Folder\Maintenance.exe" -PathType Leaf) -or
        -not (Test-Path -LiteralPath "$Folder\Uninstall.exe" -PathType Leaf)) {
        throw "Missing maintenance or uninstall tools in $Folder"
    }
    if ((Get-FileHash -LiteralPath "$Folder\$exe" -Algorithm SHA256).Hash -ne $ExpectedSha) {
        throw "Incorrect executable in $Folder"
    }
    if ((Get-ChildItem -LiteralPath "$Folder\assets\cards" -Filter '*.webp' -File).Count -ne 1000) {
        throw "Incomplete card pack in $Folder"
    }
    if ((Test-Path -LiteralPath "$Folder\second-copy.flag" -PathType Leaf) -ne ($Folder -eq $other)) {
        throw "Incorrect profile marker in $Folder"
    }
}

function Assert-Source {
    $version = Get-ItemPropertyValue -LiteralPath $key -Name DisplayVersion
    $prefix = "fantasy-card-game-v$version/"
    $zip = [IO.Compression.ZipFile]::OpenRead($archive)
    try {
        foreach ($name in 'Cargo.toml', 'Cargo.lock', 'crates/client/src/profile.rs', 'scripts/windows-setup.nsi') {
            $entry = $zip.GetEntry("$prefix$name")
            if (-not $entry) { throw "Missing $prefix$name" }
            $reader = [IO.StreamReader]::new($entry.Open())
            try { $text = $reader.ReadToEnd() } finally { $reader.Dispose() }
            $original = [IO.File]::ReadAllText((Join-Path $SourceRoot $name))
            if ($text.Replace("`r`n", "`n") -cne $original.Replace("`r`n", "`n")) {
                throw "Source archive differs from checkout for $name"
            }
        }
    } finally { $zip.Dispose() }
}

Assert-Absent $key, $otherKey, $game, $other, "$desktop\$main.lnk", "$programs\$main.lnk",
    "$desktop\$second.lnk", "$programs\$second.lnk"
Invoke-Setup
Assert-Installed $game $key
Assert-Absent $archive
foreach ($path in "$desktop\$main.lnk", "$programs\$main.lnk") {
    if (-not (Test-Path -LiteralPath $path)) { throw "Missing default shortcut $path" }
}
$smoke = Start-Process -FilePath "$game\$exe" -ArgumentList '--smoke-test' -WorkingDirectory $game -Wait -PassThru
if ($smoke.ExitCode -ne 0) { throw "Installed game failed with exit code $($smoke.ExitCode)" }

Invoke-Setup '/SOURCE', '/NODESKTOP', '/NOSTARTMENU'
Assert-Source
Assert-Absent "$desktop\$main.lnk", "$programs\$main.lnk"
$face = Join-Path $game 'assets\cards\0001.webp'
$faceHash = (Get-FileHash -LiteralPath $face).Hash
Remove-Item -LiteralPath $face
Invoke-Setup '/REPAIR'
Assert-Installed $game $key
if ((Get-FileHash -LiteralPath $face).Hash -ne $faceHash) { throw 'Repair did not restore the missing card.' }
Assert-Source
Assert-Absent "$desktop\$main.lnk", "$programs\$main.lnk"

Invoke-Setup '/SECOND'
Assert-Installed $other $otherKey
Assert-Installed $game $key
Assert-Absent "$other\Source Code\FantasyCardGame-source.zip"
foreach ($folder in $game, $other) {
    Set-Content -LiteralPath "$folder\unrelated.txt" -Value 'Keep this file.' -NoNewline
}
Invoke-Setup '/UNINSTALL', '/SECOND'
Assert-Absent $otherKey, "$other\$exe", "$other\second-copy.flag", "$other\Maintenance.exe",
    "$other\Uninstall.exe", "$desktop\$second.lnk", "$programs\$second.lnk"
Assert-Installed $game $key
Assert-Source
$maintenance = Start-Process -FilePath "$game\Maintenance.exe" -ArgumentList '/S', '/UNINSTALL' -Wait -PassThru
if ($maintenance.ExitCode -ne 0) { throw "Maintenance returned $($maintenance.ExitCode) on uninstall" }
Assert-Absent $key, "$game\$exe", "$game\Maintenance.exe", "$game\Uninstall.exe",
    $archive, "$desktop\$main.lnk", "$programs\$main.lnk"
foreach ($folder in $game, $other) {
    if ((Get-Content -LiteralPath "$folder\unrelated.txt" -Raw) -cne 'Keep this file.') {
        throw "Uninstall modified an unrelated file in $folder"
    }
}
Write-Host 'Windows setup, source, repair and both uninstall checks passed.'
