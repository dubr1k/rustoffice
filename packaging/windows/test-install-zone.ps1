# Windows PowerShell 5.1, отдельный профиль тестовой ВМ, TEMP на NTFS.
# .\test-install-zone.ps1 -Package C:\qa\RustOffice-0.1.0-windows-x64
# Берём готовый сценарий из пакета. Он меняет HKCU и ярлык текущего профиля.
param([Parameter(Mandatory)][string]$Package)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3

$installer = (Resolve-Path -LiteralPath (Join-Path $Package 'install.ps1')).Path
$name = 'RustOffice by dubr1k'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) "$name.lnk"
$registered = 'HKCU:\Software\RegisteredApplications'
if ((Test-Path -LiteralPath $shortcut) -or
    (Test-Path 'HKCU:\Software\Classes\RustOffice.Document*') -or
    (Test-Path 'HKCU:\Software\Classes\Applications\rustoffice-desktop.exe') -or
    (Test-Path 'HKCU:\Software\RustOffice\Capabilities') -or
    (Test-Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustOffice') -or
    ((Test-Path $registered) -and (Get-Item $registered).GetValue($name))) {
    throw 'Нужен отдельный профиль без установленного RustOffice.'
}

function Run-Installer([switch]$Remove) {
    $options = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $installer)
    if ($Remove) { $options += '-Uninstall' }
    & powershell.exe @options
    if ($LASTEXITCODE -ne 0) { throw "Сбой установщика, код $LASTEXITCODE" }
}

$previous = $env:LOCALAPPDATA
$root = Join-Path ([IO.Path]::GetTempPath()) "ro-zone-$([guid]::NewGuid())"
$folder = Join-Path $root 'Programs\RustOffice'
$extra = Join-Path $folder 'extra.txt'
$marker = Join-Path $folder 'installed-by-rustoffice.txt'
try {
    $env:LOCALAPPDATA = $root
    Run-Installer
    Set-Content -LiteralPath $extra -Value 'test'
    Set-Content -LiteralPath $extra -Stream Zone.Identifier -Value '[ZoneTransfer]', 'ZoneId=3'
    $before = Get-Content -LiteralPath $extra -Stream Zone.Identifier -Raw
    Run-Installer
    foreach ($file in 'LICENSE', 'NOTICE') {
        $source = Get-FileHash -LiteralPath (Join-Path $Package $file)
        $installed = Get-FileHash -LiteralPath (Join-Path $folder $file)
        if ($source.Hash -ne $installed.Hash) { throw "Содержимое $file изменилось при установке." }
    }
    $after = Get-Content -LiteralPath $extra -Stream Zone.Identifier -Raw -ErrorAction SilentlyContinue
    if ($before -cne $after -or (Get-Content -LiteralPath $extra) -cne 'test') {
        throw 'Обновление изменило посторонний файл или его метку Zone.Identifier.'
    }
} finally {
    try {
        if (Test-Path -LiteralPath $marker) { Run-Installer -Remove }
    } finally {
        $env:LOCALAPPDATA = $previous
        if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force }
    }
}
Write-Output 'Содержимое постороннего файла и Zone.Identifier сохранились.'
