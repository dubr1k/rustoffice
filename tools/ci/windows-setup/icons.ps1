# Проверяем то, что Windows вернула для EXE и окна. Системные значки могут
# отличаться от исходного PNG размером, сглаживанием и обработкой прозрачности.
param([string]$Wizard, [string]$Desktop, [IntPtr]$Window, [string]$Shortcut, [string]$RegistryKey)

Add-Type -AssemblyName System.Drawing
Add-Type -Name WindowIcons -Namespace RustOffice -MemberDefinition @'
    [DllImport("user32.dll")] public static extern IntPtr SendMessageTimeoutW(
        IntPtr hwnd, uint msg, UIntPtr w, IntPtr l, uint flags, uint timeout, out IntPtr result);
'@

function Assert-Ink([string]$Label, [Drawing.Icon]$Icon) {
    $image = $Icon.ToBitmap()
    try {
        $red = 0
        $blue = 0
        for ($y = 0; $y -lt $image.Height; $y++) {
            for ($x = 0; $x -lt $image.Width; $x++) {
                $c = $image.GetPixel($x, $y)
                if ($c.A -lt 128) { continue }
                if ($c.R -gt 150 -and $c.G -lt 130 -and $c.B -lt 95) { $red++ }
                if ($c.B -gt $c.R + 50) { $blue++ }
            }
        }
        $area = $image.Width * $image.Height
        Write-Output "$Label $($image.Width)x$($image.Height) red=$red blue=$blue"
        if ($red -lt 0.25 * $area -or $red -gt 0.65 * $area -or $blue -gt 0.03 * $area) {
            throw "Unexpected RustOffice Ink icon: $Label"
        }
    } finally {
        $image.Dispose()
        $Icon.Dispose()
    }
}

$ico = Join-Path (Split-Path $Desktop) 'rustoffice.ico'
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($Shortcut)
if (($link.IconLocation -replace ',\s*0$', '').Trim('"') -ne $ico -or
    (Get-ItemProperty $RegistryKey).DisplayIcon -ne "$ico,0" -or
    (Get-ItemProperty 'HKCU:\Software\RustOffice\Capabilities').ApplicationIcon -ne ('"{0}",0' -f $ico) -or
    (Get-FileHash $ico).Hash -ne (Get-FileHash 'packaging/windows/rustoffice.ico').Hash) {
    throw 'Wrong icon for the Start menu or installed apps'
}
$cli = Join-Path (Split-Path $Desktop) 'rustoffice.exe'
$mcp = Join-Path (Split-Path $Desktop) 'rustoffice-mcp.exe'
foreach ($file in $Wizard, $Desktop, $cli, $mcp) {
    Assert-Ink (Split-Path $file -Leaf) ([Drawing.Icon]::ExtractAssociatedIcon($file))
}

# WM_GETICON, ICON_SMALL и ICON_BIG. Дескриптор остаётся во владении окна.
foreach ($kind in 0, 1) {
    $until = [DateTime]::UtcNow.AddSeconds(15)
    do {
        $iconHandle = [IntPtr]::Zero
        $sent = [RustOffice.WindowIcons]::SendMessageTimeoutW(
            $Window, 0x007F, [UIntPtr]::new([uint32]$kind), [IntPtr]::Zero, 2, 2000, [ref]$iconHandle)
        if ($sent -ne [IntPtr]::Zero -and $iconHandle -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 250
    } while ([DateTime]::UtcNow -lt $until)
    if ($iconHandle -eq [IntPtr]::Zero) { throw "No window icon $kind" }
    Assert-Ink "WM_GETICON $kind" ([Drawing.Icon]::FromHandle($iconHandle))
}
