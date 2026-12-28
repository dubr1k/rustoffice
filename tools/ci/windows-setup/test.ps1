# Одноразовый пользователь на раннере. Мастер регистрирует приложение в HKCU.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Archive)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'RustOffice by dubr1k.lnk'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustOffice'
$folder = Join-Path $env:LOCALAPPDATA 'Programs\RustOffice'
$marker = Join-Path $folder 'installed-by-rustoffice.txt'
if ($env:GITHUB_ACTIONS -ne 'true' -or (Test-Path $key) -or (Test-Path $folder) -or
    (Test-Path $shortcut) -or (Test-Path 'HKCU:\Software\Classes\RustOffice.Document*')) {
    throw 'Only run this test in an empty GitHub Actions profile.'
}

Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -Name Wizard -Namespace RustOffice -MemberDefinition @'
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr window, int id);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, UIntPtr w, IntPtr l);
    [DllImport("kernel32.dll")] public static extern bool GetExitCodeProcess(IntPtr process, out uint exitCode);
'@
$wizard = (Get-Item -LiteralPath $Setup).FullName
$version = (Get-Item $wizard).VersionInfo.ProductVersion
if (!$version -or $wizard -notlike "*RustOffice-$version-windows-x64-Setup.exe") { throw 'Version' }

function Click-Next($Process, $Label) {
    $id = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::AutomationIdProperty, '1')
    $until = [DateTime]::UtcNow.AddSeconds(90)
    while ([DateTime]::UtcNow -lt $until) {
        Start-Sleep -Milliseconds 300
        $Process.Refresh()
        if ($Process.HasExited) { throw "Wizard exited early: $($Process.ExitCode)" }
        if ($Process.MainWindowHandle -eq [IntPtr]::Zero) { continue }
        $window = [Windows.Automation.AutomationElement]::FromHandle($Process.MainWindowHandle)
        $next = $window.FindFirst([Windows.Automation.TreeScope]::Descendants, $id)
        if ($next -and $next.Current.IsEnabled -and ($next.Current.Name -replace '&','') -match $Label) {
            Write-Output "Click: $($next.Current.Name)"
            # Кнопка NSIS видна через UI Automation, но не предоставляет InvokePattern.
            $button = [RustOffice.Wizard]::GetDlgItem($Process.MainWindowHandle, 1)
            if ($button -eq [IntPtr]::Zero -or
                ![RustOffice.Wizard]::PostMessageW($button, 0x00F5, [UIntPtr]::Zero, [IntPtr]::Zero)) {
                throw "BM_CLICK failed for $Label"
            }
            return
        }
    }
    throw "Timeout waiting for $Label in $($Process.MainWindowTitle), installed: $(Test-Path $marker)"
}

function Run-Silent([bool]$Success) {
    $p = Start-Process -FilePath $wizard -ArgumentList '/S' -PassThru
    if (!$p.WaitForExit(90000) -or (($p.ExitCode -eq 0) -ne $Success)) {
        throw "Unexpected setup result: $($p.ExitCode)"
    }
}

# Чужой каталог без маркера не даёт начать установку.
New-Item $folder -ItemType Directory -Force | Out-Null
$extra = Join-Path $folder 'extra.txt'
Set-Content -LiteralPath $extra -Value 'test'
Run-Silent $false
if ((Get-Content $extra) -ne 'test' -or (Test-Path $marker) -or (Test-Path $key)) { throw 'Foreign folder' }
Remove-Item $extra
Remove-Item $folder

# Пройти обычную установку и открыть приложение кнопкой «Готово».
$p = Start-Process -FilePath $wizard -PassThru
Click-Next $p 'Install|Установить'
Click-Next $p 'Finish|Готово|Завершить'
if (!$p.WaitForExit(30000) -or $p.ExitCode -ne 0) { throw 'Setup failed' }
$desktop = Join-Path $folder 'rustoffice-desktop.exe'
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
if ($link.TargetPath -ne $desktop -or (Get-Content $marker) -ne $version) { throw 'Shortcut or marker' }
# При инициализации графики может появиться временное окно без заголовка.
# Выбираем главное окно установленного процесса и исключаем диалоги ошибок.
$main = $null
for ($i = 0; $i -lt 100 -and !$main; $i++) {
    Start-Sleep -Milliseconds 300
    $app = Get-Process -Name rustoffice-desktop -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $desktop }
    if (!$app) { continue }
    $byId = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty, $app.Id)
    $windows = [Windows.Automation.AutomationElement]::RootElement.FindAll([Windows.Automation.TreeScope]::Children, $byId)
    foreach ($candidate in $windows) {
        $info = $candidate.Current
        if ($i % 20 -eq 0) { Write-Output "Window: $($info.ClassName) / $($info.Name)" }
        if ($info.ClassName -ne '#32770' -and $info.Name -like '*RustOffice*' -and $info.BoundingRectangle.Width -ge 400) {
            $main = [IntPtr]$info.NativeWindowHandle
            Write-Output "Opened: $($info.Name) ($($info.ClassName))"
            break
        }
    }
}
if (!$main) { throw 'No RustOffice window after Finish' }
# Процесс запущен мастером. Сохраняем дескриптор до закрытия окна.
$handle = $app.Handle
& "$PSScriptRoot\icons.ps1" -Wizard $wizard -Desktop $desktop -Window $main -Shortcut $shortcut -RegistryKey $key
Run-Silent $false
if (![RustOffice.Wizard]::PostMessageW($main, 0x0010, [UIntPtr]::Zero, [IntPtr]::Zero)) { throw 'WM_CLOSE failed' }
if (!$app.WaitForExit(30000)) { throw 'RustOffice still running after WM_CLOSE' }
[uint32]$code = 0
if (![RustOffice.Wizard]::GetExitCodeProcess($handle, [ref]$code)) { throw 'Cannot read RustOffice exit code' }
Write-Output "RustOffice exit code: $code"
if ($code -ne 0) { throw "RustOffice exited with code $code" }

# Обновление сохраняет чужой файл и его NTFS-метку.
Set-Content -LiteralPath $extra -Value 'test'
Set-Content -LiteralPath $extra -Stream Zone.Identifier -Value '[ZoneTransfer]', 'ZoneId=3'
$zone = Get-Content -LiteralPath $extra -Stream Zone.Identifier -Raw
# Имитируем старый значок в тестовом профиле. Установка той же версии должна заменить его.
Copy-Item (Join-Path $folder 'rustoffice-docx.ico') (Join-Path $folder 'rustoffice.ico') -Force
Run-Silent $true
Expand-Archive -LiteralPath $Archive -DestinationPath original
foreach ($file in 'rustoffice-desktop.exe','rustoffice.exe','rustoffice-mcp.exe','rustoffice.ico','LICENSE','NOTICE') {
    $source = if ($file -in 'LICENSE','NOTICE') { $file } else { "original\RustOffice-$version-windows-x64\$file" }
    if ((Get-FileHash $source).Hash -ne (Get-FileHash (Join-Path $folder $file)).Hash) { throw "Changed $file" }
}
$versions = @{
    'rustoffice' = "rustoffice $version (RustOffice by dubr1k)"
    'rustoffice-mcp' = "rustoffice-mcp $version"
}
foreach ($tool in $versions.Keys) {
    $actual = & "$folder\$tool.exe" --version
    if ($LASTEXITCODE -ne 0 -or $actual -ne $versions[$tool]) { throw "Unexpected version: $tool ($actual)" }
    Write-Output $actual
}

$registration = Get-ItemProperty $key
if ($registration.DisplayVersion -ne $version -or $registration.InstallLocation -ne $folder) { throw 'Registration' }
$command = '-NoProfile -ExecutionPolicy Bypass -File "{0}\install.ps1" -Uninstall' -f $folder
if ($registration.UninstallString -ne "powershell.exe $command") { throw 'Uninstall command' }
$p = Start-Process powershell.exe -ArgumentList $command -Wait -PassThru
if ($p.ExitCode -or (Test-Path $shortcut) -or (Test-Path $key) -or (Test-Path $marker) -or
    (Test-Path $desktop) -or (Get-Content $extra) -ne 'test' -or
    (Get-Content $extra -Stream Zone.Identifier -Raw) -ne $zone) { throw 'Uninstall or NTFS data' }
Write-Output 'Installed files, CLI, MCP, reinstallation, foreign data and removal OK'
