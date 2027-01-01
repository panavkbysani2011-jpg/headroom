# Makes the package for the Microsoft Store out of the finished program: Headroom.msix in -Out. Needs the Windows SDK,
# which GitHub's computers have. Microsoft signs it after its own check. Without -Name and -Publisher, which only Partner
# Center can give, the package is good for tests and nothing else.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Out, [string]$Name, [string]$Publisher, [string]$Shown)
$ErrorActionPreference = 'Stop'
if (-not $Name) { $Name = 'Test.Headroom'; $Publisher = 'CN=Headroom Test'; $Shown = 'Headroom' }
$kit = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
$version = (Get-Item $Exe).VersionInfo.ProductVersion
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "No plain version in the program: $version" }
$null = New-Item -ItemType Directory -Force $Out
$Out = (Resolve-Path $Out).Path
$folder = Join-Path $Out 'content'
if (Test-Path $folder) { throw "$folder is already there" }
$null = New-Item -ItemType Directory $folder
Copy-Item $Exe "$folder\headroom.exe"
Copy-Item "$PSScriptRoot\pictures" $folder -Recurse
$text = [IO.File]::ReadAllText("$PSScriptRoot\AppxManifest.xml")
foreach ($pair in @(('@NAME@', $Name), ('@PUBLISHER@', $Publisher), ('@VERSION@', $version), ('@SHOWN@', $Shown))) {
    $text = $text.Replace($pair[0], [Security.SecurityElement]::Escape($pair[1]))
}
[IO.File]::WriteAllText("$folder\AppxManifest.xml", $text)
# Lets Windows choose the picture with the right size.
& "$($kit.DirectoryName)\makepri.exe" createconfig /cf "$Out\pri.xml" /dq en-us /pv 10.0.0 /o | Out-Null
& "$($kit.DirectoryName)\makepri.exe" new /pr $folder /cf "$Out\pri.xml" /mn "$folder\AppxManifest.xml" /of "$folder\resources.pri" /o | Out-Null
if ($LASTEXITCODE) { throw 'makepri failed' }
& $kit.FullName pack /d $folder /p "$Out\Headroom.msix" /o
if ($LASTEXITCODE) { throw 'makeappx failed' }
"Headroom.msix $version, $([math]::Round((Get-Item "$Out\Headroom.msix").Length / 1MB)) MB, $Name"
