# O método nativo é resolvido por nome (JNI): não pode ser renomeado nem removido no release.
# (v0.5.7) O pacote inteiro: ScreenBridge (captura de tela), serviços e argumentos dos comandos
# também eram renomeados pelo R8, e o ControllerPlugin é carregado por reflexão.
-keep class app.tauri.ptacontroller.** { *; }