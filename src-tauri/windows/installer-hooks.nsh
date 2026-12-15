; (v0.5.6) Hooks do instalador NSIS (bundle.windows.nsis.installerHooks no tauri.conf.json).
;
; O Windows guarda o ícone de cada atalho num cache (iconcache.db) indexado pelo caminho do .exe.
; Instalando por cima de uma versão antiga (mesmo caminho), o atalho da Área de Trabalho e do menu
; Iniciar continuava com o ícone antigo (o padrão do Tauri) até o cache expirar ou o PC reiniciar.
; Depois de instalar, avisamos o Explorer que os ícones mudaram e pedimos para ele recarregá-los.

!macro NSIS_HOOK_POSTINSTALL
  ; SHCNE_ASSOCCHANGED (0x08000000) com SHCNF_IDLIST (0): o Explorer relê os ícones.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ; Windows 10 e 11: renova o cache de ícones do usuário (não existe em versões antigas; o erro
  ; é ignorado e a instalação continua).
  IfFileExists "$SYSDIR\ie4uinit.exe" 0 +2
    nsExec::Exec '"$SYSDIR\ie4uinit.exe" -show'
!macroend
