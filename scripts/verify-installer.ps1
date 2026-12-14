param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
$setupPath = (Resolve-Path -LiteralPath $Setup).Path
$root = Join-Path $env:LOCALAPPDATA 'Programs\Xach'
$exe = Join-Path $root 'Xach.exe'
$icon = Join-Path $root 'Xach-Tripwire.ico'
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'Xach.lnk'
$desktop = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Xach.lnk'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Xach_is1'
$flags = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-')
$shell = New-Object -ComObject WScript.Shell
$marker = Join-Path $root ([guid]::NewGuid().ToString() + '.txt')
$uninstaller = Join-Path $root 'unins000.exe'
$markerWritten = $false

function Invoke-XachSetup([string]$Path, [string[]]$Options, [int]$Expected = 0) {
    $process = Start-Process -FilePath $Path -ArgumentList $Options -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -ne $Expected) {
        throw "$Path $Options exited with $($process.ExitCode), expected $Expected"
    }
}

function Assert-XachLink([string]$Path, [bool]$Enabled) {
    if ((Test-Path -LiteralPath $Path) -ne $Enabled) { throw "Unexpected shortcut state at $Path" }
    if ($Enabled) {
        $link = $shell.CreateShortcut($Path)
        if ($link.TargetPath -ne $exe -or $link.Arguments -or $link.WorkingDirectory -ne $root -or
            -not (Test-Path -LiteralPath $icon -PathType Leaf) -or
            ($link.IconLocation -replace ',\s*0$', '') -ne $icon) {
            throw "Invalid shortcut at $Path"
        }
    }
}

foreach ($path in @($root, $menu, $desktop, $key)) {
    if (Test-Path -LiteralPath $path) { throw "Use a clean test account. Found $path" }
}
$checksum = (Get-Content -Raw -LiteralPath (Join-Path (Split-Path $setupPath) 'SHA256SUMS.txt')).Trim()
if ($checksum -ne "$((Get-FileHash -LiteralPath $setupPath).Hash)  $(Split-Path $setupPath -Leaf)") {
    throw 'Setup checksum mismatch'
}
$binaryHash = (Get-FileHash -LiteralPath "$PSScriptRoot\..\target\release\Xach.exe").Hash
$other = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString() + ' other')
try {
    Invoke-XachSetup $setupPath ($flags + "/DIR=""$other""") 7
    if ((Test-Path -LiteralPath $other) -or (Test-Path -LiteralPath $root)) { throw 'Unexpected install folder' }
    Invoke-XachSetup $setupPath $flags
    $entry = Get-ItemProperty -LiteralPath $key
    if ($entry.DisplayName -ne 'Xach' -or $entry.DisplayIcon -ne $icon -or
        $entry.UninstallString.Trim('"') -ne $uninstaller -or
        $entry.DisplayVersion -ne (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion) {
        throw 'Incorrect Apps & Features entry'
    }
    if ((Get-FileHash -LiteralPath $exe).Hash -ne $binaryHash) { throw 'Installed executable mismatch' }
    foreach ($file in 'LICENSE', 'README.md', 'THIRD-PARTY.txt', 'docs\aba-comparison.md',
                      'source\installer\Xach.iss', 'source\Cargo.lock', 'source\engine\src\insights.rs',
                      'source\docs\aba-comparison.md') {
        if (!(Test-Path -LiteralPath (Join-Path $root $file) -PathType Leaf)) { throw "Missing $file" }
    }
    Invoke-XachSetup $exe @('--self-test')
    # Stand in for an existing tray instance so the real installed app can
    # acknowledge each relaunch without starting a monitor on the test account.
    $created = $false
    $reopen = [System.Threading.EventWaitHandle]::new(
        $false, [System.Threading.EventResetMode]::AutoReset, 'Local\Exortal.Xach.Open', [ref]$created)
    try {
        if (!$created) { throw 'An Xach instance already owns the reopen event' }
        $update = $flags + '/XACHUPDATE=1'
        Invoke-XachSetup $setupPath $update
        if (!$reopen.WaitOne(5000)) { throw 'Setup did not relaunch Xach after a tray update' }
        Invoke-XachSetup $setupPath ($update + '/XACHOPEN=1')
        if (!$reopen.WaitOne(5000)) { throw 'Setup did not relaunch Xach after a dashboard update' }
    } finally {
        $reopen.Dispose()
    }
    # Reproduce the tray app's sharing violation without starting a monitor.
    $locked = [IO.File]::Open($exe, 'Open', 'Read', 'Read')
    try {
        Invoke-XachSetup $setupPath ($flags + '/TASKS=desktop') 7
        if ((Get-FileHash -LiteralPath $exe).Hash -ne $binaryHash) { throw 'Locked executable changed' }
    } finally {
        $locked.Dispose()
    }
    Assert-XachLink $menu $true
    Assert-XachLink $desktop $false
    Set-Content -LiteralPath $marker -Value 'keep'
    $markerWritten = $true
    Invoke-XachSetup $setupPath ($flags + '/TASKS=startmenu,desktop')
    Assert-XachLink $menu $true
    Assert-XachLink $desktop $true
    Invoke-XachSetup $setupPath $flags
    Assert-XachLink $desktop $true
    Invoke-XachSetup $setupPath ($flags + '/TASKS=desktop')
    Assert-XachLink $menu $false
    Assert-XachLink $desktop $true
    Invoke-XachSetup $setupPath ($flags + '/TASKS=""')
    Assert-XachLink $menu $false
    Assert-XachLink $desktop $false
    Invoke-XachSetup $setupPath ($flags + '/TASKS=startmenu,desktop')
    Assert-XachLink $menu $true
    Assert-XachLink $desktop $true
    if ((Get-FileHash -LiteralPath $exe).Hash -ne $binaryHash) { throw 'Reinstalled executable mismatch' }
} finally {
    if ((Test-Path -LiteralPath $key) -and (Test-Path -LiteralPath $uninstaller) -and
        (Get-ItemProperty -LiteralPath $key).UninstallString.Trim('"') -eq $uninstaller) {
        Invoke-XachSetup $uninstaller $flags
    }
    if (Test-Path -LiteralPath $marker) {
        if ((Get-Content -LiteralPath $marker) -ne 'keep') { throw 'Unrelated file modified' }
        Remove-Item -LiteralPath $marker
        if (!(Get-ChildItem -LiteralPath $root -Force)) { [IO.Directory]::Delete($root) }
    } elseif ($markerWritten) {
        throw 'Unrelated file missing after uninstall'
    }
}
foreach ($path in @($root, $menu, $desktop, $key)) {
    if (Test-Path -LiteralPath $path) { throw "Uninstall left $path" }
}
Write-Output 'Passed setup, update relaunches, reinstall, shortcuts, self-test, file preservation and uninstall.'
