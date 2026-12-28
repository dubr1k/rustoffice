<#
.SYNOPSIS
Устанавливает RustOffice by dubr1k @VERSION@ для текущего пользователя.

.DESCRIPTION
Копирует программы в %LOCALAPPDATA%\Programs\RustOffice, создаёт ярлык в меню
«Пуск», добавляет RustOffice в «Открыть с помощью» для офисных файлов,
Markdown и PDF и записывает удаление в «Параметры → Приложения». Программы по
умолчанию не меняются. Права администратора не нужны.

Запуск из распакованного архива:
    powershell -NoProfile -ExecutionPolicy Bypass -File install.ps1
Удаление:
    powershell -NoProfile -ExecutionPolicy Bypass -File install.ps1 -Uninstall

.PARAMETER Uninstall
Удаляет файлы, ярлык и записи реестра, созданные этим сценарием.
#>
param([switch]$Uninstall)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3

$version = '@VERSION@'
$name = 'RustOffice by dubr1k'
$folder = Join-Path $env:LOCALAPPDATA 'Programs\RustOffice'
$marker = Join-Path $folder 'installed-by-rustoffice.txt'
$files = @('rustoffice-desktop.exe', 'rustoffice.exe', 'rustoffice-mcp.exe', 'rustoffice.ico', 'install.ps1')
$files += 'LICENSE'
$files += 'NOTICE'
$files += 'SPACE-GROTESK-LICENSE.txt'
$files += 'AGENT-ICONS-NOTICES.txt'
$files += 'SPELLING-LICENSE_ru_RU.txt'
$files += 'SPELLING-LICENSE_en_US.txt'
# Общий идентификатор прежней версии остаётся доступен для старых
# назначений и Markdown. Выбранный пользователем обработчик не меняем.
$legacyId = 'RustOffice.Document'
$types = [ordered]@{ '.md' = $legacyId; '.markdown' = $legacyId }
$icons = [ordered]@{ $legacyId = 'rustoffice.ico' }
foreach ($ext in ('@FORMATS@' -split ' ')) {
    $id = "RustOffice.Document.$ext"
    $types[".$ext"] = $id
    $icons[$id] = "rustoffice-$ext.ico"
    $files += $icons[$id]
}
$classes = 'HKCU:\Software\Classes'
$application = "$classes\Applications\rustoffice-desktop.exe"
$registered = 'HKCU:\Software\RegisteredApplications'
$capabilities = 'Software\RustOffice\Capabilities'
$capKey = "HKCU:\$capabilities"
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustOffice'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) "$name.lnk"

# Проводник перечитывает сопоставления типов файлов после этого уведомления.
function Update-Shell {
    $signature = '[DllImport("shell32.dll")] public static extern void SHChangeNotify(int e, uint f, IntPtr a, IntPtr b);'
    $shell = Add-Type -MemberDefinition $signature -Name Notify -Namespace RustOffice -PassThru
    $shell::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)
}

# Создаёт ключ, только если его нет. New-Item -Force стёр бы значения в
# существующем ключе, например записи других программ в OpenWithProgids.
function Ensure-Key([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) {
        New-Item -Path $Path -Force | Out-Null
    }
}

# Запущенную программу нельзя заменить или удалить: файлы остались бы
# наполовину старыми, а запись в «Параметрах» — без файлов.
function Assert-NotRunning {
    $running = Get-Process -Name 'rustoffice-desktop', 'rustoffice', 'rustoffice-mcp' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith($folder, [StringComparison]::OrdinalIgnoreCase) }
    if ($running) {
        throw "Закройте RustOffice и повторите: программа запущена из $folder"
    }
}

function Remove-Registration {
    foreach ($extension in $types.Keys) {
        $key = "$classes\$extension\OpenWithProgids"
        if (Test-Path -LiteralPath $key) {
            Remove-ItemProperty -LiteralPath $key -Name $types[$extension] -ErrorAction SilentlyContinue
            # Пустой ключ без значений и подключей больше ничего не значит.
            $item = Get-Item -LiteralPath $key
            if ($item.ValueCount -eq 0 -and $item.SubKeyCount -eq 0) {
                Remove-Item -LiteralPath $key -Force
            }
        }
    }
    foreach ($id in $icons.Keys) {
        $key = "$classes\$id"
        if (Test-Path -LiteralPath $key) { Remove-Item -LiteralPath $key -Recurse -Force }
    }
    if ((Test-Path -LiteralPath $registered) -and
        ((Get-Item -LiteralPath $registered).GetValue($name) -eq $capabilities)) {
        Remove-ItemProperty -LiteralPath $registered -Name $name
    }
    foreach ($key in @($capKey, $application, $uninstallKey)) {
        if (Test-Path -LiteralPath $key) { Remove-Item -LiteralPath $key -Recurse -Force }
    }
    if (Test-Path -LiteralPath $shortcut) { Remove-Item -LiteralPath $shortcut -Force }
}

if ($Uninstall) {
    if (-not (Test-Path -LiteralPath $marker)) {
        throw "RustOffice не установлен этим сценарием: нет $marker"
    }
    Assert-NotRunning
    # Сначала файлы: если удалить их не получится, запись в «Параметрах» останется.
    foreach ($file in $files + @('installed-by-rustoffice.txt')) {
        $path = Join-Path $folder $file
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Force }
    }
    if (-not (Get-ChildItem -LiteralPath $folder -Force)) { Remove-Item -LiteralPath $folder -Force }
    Remove-Registration
    Update-Shell
    Write-Output "Удалено: $folder"
    exit 0
}

$here = Split-Path -Parent $MyInvocation.MyCommand.Path
foreach ($file in $files) {
    if (-not (Test-Path -LiteralPath (Join-Path $here $file))) {
        throw "Запустите сценарий из распакованного архива: нет $file"
    }
}
# Чужую папку с тем же именем не трогаем.
if ((Test-Path -LiteralPath $folder) -and -not (Test-Path -LiteralPath $marker) -and
    (Get-ChildItem -LiteralPath $folder -Force)) {
    throw "Папка уже занята другой программой: $folder"
}
Assert-NotRunning
New-Item -ItemType Directory -Force -Path $folder | Out-Null
foreach ($file in $files) {
    $target = Join-Path $folder $file
    Copy-Item -LiteralPath (Join-Path $here $file) -Destination $target -Force
    # Метку архива снимаем только с установленного файла из нашего списка.
    Unblock-File -LiteralPath $target
}
Set-Content -LiteralPath $marker -Value $version -Encoding UTF8

$program = Join-Path $folder 'rustoffice-desktop.exe'
$icon = Join-Path $folder 'rustoffice.ico'
$open = "`"$program`" `"%1`""

foreach ($id in $icons.Keys) {
    $key = "$classes\$id"
    $path = Join-Path $folder $icons[$id]
    $label = if ($id -eq $legacyId) { 'Документ' } else { $id.Split('.')[-1].ToUpperInvariant() }
    Ensure-Key "$key\DefaultIcon"
    Ensure-Key "$key\shell\open\command"
    Set-ItemProperty -Path $key -Name '(default)' -Value "$label — $name"
    Set-ItemProperty -Path "$key\DefaultIcon" -Name '(default)' -Value "`"$path`",0"
    Set-ItemProperty -Path "$key\shell\open\command" -Name '(default)' -Value $open
}

Ensure-Key "$capKey\FileAssociations"
Set-ItemProperty -Path $capKey -Name ApplicationName -Value $name
Set-ItemProperty -Path $capKey -Name ApplicationDescription -Value 'Документы, таблицы, презентации, Markdown и PDF'
Set-ItemProperty -Path $capKey -Name ApplicationIcon -Value "`"$icon`",0"

Ensure-Key "$application\shell\open\command"
Ensure-Key "$application\SupportedTypes"
Ensure-Key "$application\DefaultIcon"
Set-ItemProperty -Path $application -Name 'FriendlyAppName' -Value $name
Set-ItemProperty -Path "$application\shell\open\command" -Name '(default)' -Value $open
Set-ItemProperty -Path "$application\DefaultIcon" -Name '(default)' -Value "`"$icon`",0"
foreach ($extension in $types.Keys) {
    $progId = $types[$extension]
    Set-ItemProperty -Path "$capKey\FileAssociations" -Name $extension -Value $progId
    New-ItemProperty -Path "$application\SupportedTypes" -Name $extension -Value '' -PropertyType String -Force | Out-Null
    Ensure-Key "$classes\$extension\OpenWithProgids"
    New-ItemProperty -Path "$classes\$extension\OpenWithProgids" -Name $progId -PropertyType None -Value ([byte[]]@()) -Force | Out-Null
    if ($progId -ne $legacyId) {
        Remove-ItemProperty -LiteralPath "$classes\$extension\OpenWithProgids" -Name $legacyId -ErrorAction SilentlyContinue
    }
}
Ensure-Key $registered
Set-ItemProperty -Path $registered -Name $name -Value $capabilities

$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut($shortcut)
$link.TargetPath = $program
$link.WorkingDirectory = $folder
$link.IconLocation = "$icon,0"
$link.Description = 'Документы, таблицы, презентации, Markdown и PDF в одном окне'
$link.Save()

$size = (Get-ChildItem -LiteralPath $folder -File | Measure-Object -Property Length -Sum).Sum
Ensure-Key $uninstallKey
# Имена переменных PowerShell не различают регистр: $uninstall — это параметр.
$uninstallCommand = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$(Join-Path $folder 'install.ps1')`" -Uninstall"
$values = @{
    DisplayName = $name; DisplayVersion = $version; Publisher = 'dubr1k'
    DisplayIcon = "$icon,0"; InstallLocation = $folder; UninstallString = $uninstallCommand
}
foreach ($entry in $values.GetEnumerator()) {
    Set-ItemProperty -Path $uninstallKey -Name $entry.Key -Value $entry.Value
}
foreach ($flag in @('NoModify', 'NoRepair')) {
    New-ItemProperty -Path $uninstallKey -Name $flag -Value 1 -PropertyType DWord -Force | Out-Null
}
New-ItemProperty -Path $uninstallKey -Name 'EstimatedSize' -Value ([int]($size / 1KB)) -PropertyType DWord -Force | Out-Null

Update-Shell
Write-Output "Установлено: $folder"
Write-Output 'RustOffice добавлен в меню «Пуск» и в «Открыть с помощью». Программы по умолчанию не изменены.'
