; Только мастер. Установку, обновление и удаление выполняет тот же install.ps1, что и в ZIP.
Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor zlib
CRCCheck force
Name "RustOffice"
OutFile "RustOffice-${VERSION}-windows-x64-Setup.exe"
BrandingText "RustOffice by dubr1k  ·  ${VERSION}  ·  x64"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "RustOffice by dubr1k"
VIAddVersionKey "FileDescription" "RustOffice Setup (x64)"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright 2026 dubr1k"

!include "MUI2.nsh"
!include "x64.nsh"
!define MUI_ICON "files\rustoffice.ico"
!define MUI_WELCOMEPAGE_TITLE "RustOffice ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "$(Welcome)"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "$(Ready)"
!define MUI_FINISHPAGE_TEXT "$(Installed)"
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION Launch
!define MUI_FINISHPAGE_RUN_TEXT "$(StartApp)"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"

LangString Welcome ${LANG_RUSSIAN} "Мастер установит RustOffice для вашей учётной записи и добавит ярлык в меню «Пуск». Программы по умолчанию сохранятся.$\r$\n$\r$\nЕсли вы обновляете RustOffice, сохраните документы и закройте программу.$\r$\n$\r$\nЧтобы продолжить, нажмите «Установить»."
LangString Welcome ${LANG_ENGLISH} "Setup will install RustOffice for your account and add a shortcut to the Start menu. Your default apps will stay the same.$\r$\n$\r$\nIf you are updating RustOffice, save your documents and close the app first.$\r$\n$\r$\nClick Install to continue."
LangString Ready ${LANG_RUSSIAN} "RustOffice установлен"
LangString Ready ${LANG_ENGLISH} "RustOffice is ready"
LangString Installed ${LANG_RUSSIAN} "Нажмите «Готово», чтобы открыть RustOffice. В следующий раз выберите «RustOffice by dubr1k» в меню «Пуск»."
LangString Installed ${LANG_ENGLISH} "Click Finish to open RustOffice. Next time, choose RustOffice by dubr1k from the Start menu."
LangString StartApp ${LANG_RUSSIAN} "Запустить RustOffice"
LangString StartApp ${LANG_ENGLISH} "Launch RustOffice"
LangString WrongOS ${LANG_RUSSIAN} "Для установки нужна 64-разрядная Windows на процессоре Intel или AMD."
LangString WrongOS ${LANG_ENGLISH} "This installer requires 64-bit Windows on an Intel or AMD processor."
LangString Failed ${LANG_RUSSIAN} "Установка не завершена. Закройте RustOffice, CLI и сервер MCP. Проверьте доступ к папке установки."
LangString Failed ${LANG_ENGLISH} "Setup could not finish. Close RustOffice, the CLI and the MCP server. Check access to the installation folder."
LangString CannotStart ${LANG_RUSSIAN} "Не удалось запустить RustOffice. Откройте программу из меню «Пуск»."
LangString CannotStart ${LANG_ENGLISH} "RustOffice could not start. Open it from the Start menu."

Var AppDir
Function .onInit
  ${IfNot} ${IsNativeAMD64}
    MessageBox MB_ICONSTOP|MB_OK "$(WrongOS)" /SD IDOK
    SetErrorLevel 3
    Abort
  ${EndIf}
  ; install.ps1 берёт тот же путь. Параметр /D не должен менять запускаемую программу.
  ReadEnvStr $AppDir "LOCALAPPDATA"
  ${If} $AppDir == ""
    SetErrorLevel 4
    Abort
  ${EndIf}
  StrCpy $AppDir "$AppDir\Programs\RustOffice"
FunctionEnd

Section
  InitPluginsDir
  SetOutPath "$PLUGINSDIR\package"
  File "files\*"
  ; Мастер 32-разрядный. Через Sysnative запускаем системный PowerShell x64.
  nsExec::ExecToStack /OEM '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\package\install.ps1"'
  Pop $0
  Pop $1
  ${If} $0 != "0"
  ${OrIfNot} ${FileExists} "$AppDir\installed-by-rustoffice.txt"
  ${OrIfNot} ${FileExists} "$AppDir\rustoffice-desktop.exe"
    MessageBox MB_ICONSTOP|MB_OK "$(Failed)$\r$\n$AppDir$\r$\n$\r$\n$1" /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  SetOutPath "$AppDir"
SectionEnd

Function Launch
  Exec '"$AppDir\rustoffice-desktop.exe"'
  IfErrors 0 +2
    MessageBox MB_ICONEXCLAMATION|MB_OK "$(CannotStart)"
FunctionEnd
