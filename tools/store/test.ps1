# Installs the package for the Store and tries what is different there. Only for GitHub's computers, which are thrown away
# afterwards: it trusts a certificate made for this one test. -Kit runs Microsoft's own check instead.
param([Parameter(Mandatory)][string]$Msix, [string]$Out = $env:TEMP, [switch]$Kit)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { 'Only on GitHub, because it changes whom Windows trusts.'; exit 1 }
$Msix = (Resolve-Path $Msix).Path
$script:fail = 0
function Test-That($what, $ok) { if ($ok) { "ok $what" } else { "FAIL $what"; $script:fail++ } }
$own = New-SelfSignedCertificate -Type Custom -Subject 'CN=Headroom Test' -KeyUsage DigitalSignature -CertStoreLocation Cert:\CurrentUser\My -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
$null = Export-Certificate -Cert $own -FilePath "$Out\test.cer"
$null = Import-Certificate "$Out\test.cer" -CertStoreLocation Cert:\LocalMachine\TrustedPeople
$sign = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\signtool.exe" | Select-Object -Last 1
& $sign.FullName sign /fd SHA256 /sha1 $own.Thumbprint $Msix
if ($LASTEXITCODE) { throw 'signtool failed' }
if ($Kit) {
    $check = "${env:ProgramFiles(x86)}\Windows Kits\10\App Certification Kit\appcert.exe"
    if (-not (Test-Path $check)) { 'The check of Microsoft is not on this computer.'; exit 1 }
    & $check reset | Out-Null
    & $check test -appxpackagepath $Msix -reportoutputpath "$Out\kit.xml" | Select-Object -Last 8
    [xml]$report = Get-Content "$Out\kit.xml" -Raw
    "Overall: $($report.REPORT.OVERALL_RESULT)"
    foreach ($test in $report.SelectNodes('//TEST')) {
        $result = $test.SelectSingleNode('RESULT').InnerText.Trim()
        "$result`t$($test.NAME)"
        if ($result -ne 'PASS') { $test.SelectNodes('MESSAGES/MESSAGE') | Select-Object -First 12 | ForEach-Object { "`t`t$($_.TEXT)" } }
    }
    exit 0
}
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, System.Windows.Forms
$A = [Windows.Automation.AutomationElement]
function Find-Named($name) { $script:w.FindFirst('Descendants', (New-Object Windows.Automation.PropertyCondition ($A::NameProperty), $name)) }
function Wait-Named($name) { $t = [Diagnostics.Stopwatch]::StartNew(); while ($t.Elapsed.TotalSeconds -lt 15) { $e = Find-Named $name; if ($e) { return $e }; Start-Sleep -Milliseconds 200 }; $null }
function Push-Button($name) {
    if (-not (Wait-Named $name)) { return $false }
    foreach ($e in $script:w.FindAll('Descendants', (New-Object Windows.Automation.PropertyCondition ($A::NameProperty), $name))) {
        $p = $null
        if ($e.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$p)) { $p.Invoke(); Start-Sleep 1; return $true }
        if ($e.TryGetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern, [ref]$p)) { $p.Select(); Start-Sleep 1; return $true }
        if ($e.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$p)) { $p.Toggle(); Start-Sleep 1; return $true }
    }
    $false
}
function Save-Picture($n) {
    $s = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $b = New-Object Drawing.Bitmap $s.Width, $s.Height
    $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $b.Save("$Out\store-$n.png"); $g.Dispose(); $b.Dispose()
}
function Get-Start($family) { (Get-ItemProperty "HKCU:\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData\$family\Headroom" -EA 0).State }
# In the package, as Headroom itself is. What it leaves behind is looked at from outside.
function Invoke-Inside($family, $program, $words) { Invoke-CommandInDesktopPackage -PackageFamilyName $family -AppId Headroom -Command $program -Args $words; Start-Sleep 4 }

Add-AppxPackage $Msix
$app = Get-AppxPackage Test.Headroom
Test-That 'Windows installs the package' ($null -ne $app)
$family = $app.PackageFamilyName; $exe = Join-Path $app.InstallLocation 'headroom.exe'
$data = "$env:LOCALAPPDATA\Packages\$family\LocalState"
Start-Process "shell:AppsFolder\$family!Headroom"
$t = [Diagnostics.Stopwatch]::StartNew(); $script:w = $null
while (-not $script:w -and $t.Elapsed.TotalSeconds -lt 40) {
    $script:w = $A::RootElement.FindFirst('Children', (New-Object Windows.Automation.PropertyCondition ($A::NameProperty), 'Headroom')); Start-Sleep -Milliseconds 100
}
Test-That "the window opens ($($t.ElapsedMilliseconds) ms)" ($null -ne $script:w)
Save-Picture 1
Get-Process headroom -EA 0 | ForEach-Object { "$($_.Id) $($_.Path) $([math]::Round($_.WorkingSet64 / 1MB)) MB" }
if (-not $script:w) { Get-WinEvent -LogName Application -MaxEvents 10 | Format-List TimeCreated, ProviderName, Message; exit 1 }
Test-That 'it is the one from the package' ((Get-Process headroom)[0].Path -eq $exe)
Test-That 'the first page is there' ($null -ne (Wait-Named 'Find out what slows your laptop down'))
Test-That 'start' (Push-Button 'Start'); Test-That 'next' (Push-Button 'Next')
$null = Wait-Named 'Share a few numbers'; $p = $null
# The words beside the switch have the same name.
foreach ($e in $script:w.FindAll('Descendants', (New-Object Windows.Automation.PropertyCondition ($A::NameProperty), 'Share a few numbers'))) { if ($e.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$p)) { break } }
Test-That 'sharing starts switched off' ($p -and $p.Current.ToggleState -eq 'Off')
Save-Picture 2
Test-That 'the steps end' (Push-Button 'Check my laptop'); Start-Sleep 10; Save-Picture 3
$said = Get-Content "$data\settings.toml" -Raw -EA 0
Test-That 'the settings lie in the folder that Windows deletes with the app' ($said -match 'toured = true')
Test-That 'nothing is shared' ($said -match 'sharing = false' -and -not (Test-Path "$data\log-waiting.json"))
Test-That 'nothing lies in the folder of the other version' (-not (Test-Path "$env:LOCALAPPDATA\Headroom"))
Test-That 'Settings open' (Push-Button 'Settings')
$before = Get-Start $family
Test-That "it does not start with Windows by itself ($before)" ($before -ne 2)
Test-That 'the switch is there' (Push-Button 'Start with Windows'); Start-Sleep 2; Save-Picture 4
Test-That "Windows starts it from now on ($(Get-Start $family))" ((Get-Start $family) -eq 2)
Test-That 'and switched off again' ((Push-Button 'Start with Windows') -and $(Start-Sleep 2; (Get-Start $family) -ne 2))
Test-That 'no entry of the other version' ($null -eq (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -EA 0).Headroom)
# The helper that undoes everything after a crash is a second program from the same package.
Test-That "the helper runs ($(@(Get-Process headroom -EA 0).Count))" (@(Get-Process headroom -EA 0).Count -ge 2)
Invoke-Inside $family 'reg.exe' 'add HKCU\Software\HeadroomStoreTest /v a /d 1 /f'
Test-That 'a changed setting reaches Windows itself' ((Get-ItemProperty 'HKCU:\Software\HeadroomStoreTest' -EA 0).a -eq '1')
Invoke-Inside $family 'cmd.exe' "/c echo 1 > `"$env:LOCALAPPDATA\headroom-store-test.txt`""
Test-That 'a file reaches the real folder' (Test-Path "$env:LOCALAPPDATA\headroom-store-test.txt")
foreach ($word in '--install --quiet', '--clear-on', '--uninstall --quiet') {
    Invoke-Inside $family $exe $word
    Test-That "$word does nothing" (-not (Test-Path "$env:LOCALAPPDATA\Programs\Headroom") -and -not (Test-Path "$env:ProgramFiles\Headroom") -and (Get-Process headroom -EA 0))
}
$null = [Threading.EventWaitHandle]::OpenExisting('Local\Headroom.quit').Set()
$t = [Diagnostics.Stopwatch]::StartNew(); while ((Get-Process headroom -EA 0) -and $t.Elapsed.TotalSeconds -lt 20) { Start-Sleep -Milliseconds 300 }
Test-That 'it ends when asked' (-not (Get-Process headroom -EA 0))
Remove-AppxPackage $app.PackageFullName
Test-That 'Windows removes it with its data' (-not (Get-AppxPackage Test.Headroom) -and -not (Test-Path $data))
"$script:fail failed"
exit $script:fail
