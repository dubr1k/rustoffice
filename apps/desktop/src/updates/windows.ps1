# Пути приходят через окружение. Пока открыто окно, Windows удерживает EXE.
$ErrorActionPreference = 'Stop'
$app = $env:RO_DEST
$parent = Split-Path -LiteralPath $app
$id = [guid]::NewGuid().ToString('N')
$temp = Join-Path $parent ".rustoffice-$id"
$backup = Join-Path $parent "RustOffice-$env:RO_PREVIOUS-$id.backup"
try {
    Get-Process -Id $env:RO_WAIT -ErrorAction SilentlyContinue | Wait-Process -Timeout 60
    if (Get-Process -Name rustoffice,rustoffice-mcp,rustoffice-desktop -ErrorAction SilentlyContinue |
        Where-Object { (Split-Path -LiteralPath $_.Path) -eq $app }) { throw 'RustOffice is running' }
    New-Item -ItemType Directory -Path $temp | Out-Null
    $zip = Join-Path $temp 'package.zip'
    Copy-Item -LiteralPath $env:RO_PACKAGE -Destination $zip
    if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $env:RO_HASH) { throw 'SHA256' }
    Expand-Archive -LiteralPath $zip -DestinationPath $temp
    $new = Join-Path $temp "RustOffice-$env:RO_VERSION-windows-x64"
    foreach ($file in 'rustoffice.exe','rustoffice-mcp.exe','rustoffice-desktop.exe','install.ps1') {
        if (!(Test-Path -LiteralPath (Join-Path $new $file) -PathType Leaf)) { throw $file }
    }
    Set-Content -LiteralPath (Join-Path $new 'installed-by-rustoffice.txt') -Value $env:RO_VERSION -Encoding UTF8
    # Посторонние файлы и их метки NTFS остаются на месте.
    New-Item -ItemType Directory -Path $backup | Out-Null
    $changed = @()
    try {
        foreach ($file in (Get-ChildItem -LiteralPath $new -File)) {
            $to = Join-Path $app $file.Name
            $old = Join-Path $backup $file.Name
            if (Test-Path -LiteralPath $to) {
                [IO.File]::Replace($file.FullName, $to, $old)
            } else {
                [IO.File]::Move($file.FullName, $to)
            }
            $changed += $file.Name
        }
        Set-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustOffice' -Name DisplayVersion -Value $env:RO_VERSION
    } catch {
        foreach ($name in $changed) {
            $to = Join-Path $app $name
            $old = Join-Path $backup $name
            if (Test-Path -LiteralPath $old) { [IO.File]::Replace($old, $to, $null) }
            else { [IO.File]::Delete($to) }
        }
        throw
    }
} catch {
    Add-Type -AssemblyName System.Windows.Forms
    $message = if ($env:RO_LANGUAGE -eq 'ru') { 'Не удалось обновить RustOffice. Проверьте папку установки и резервную копию.' } else { 'Update failed. Check the installation folder and backup.' }
    [System.Windows.Forms.MessageBox]::Show("$message $($_.Exception.Message)", 'RustOffice')
} finally {
    if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp -Recurse -Force }
}
