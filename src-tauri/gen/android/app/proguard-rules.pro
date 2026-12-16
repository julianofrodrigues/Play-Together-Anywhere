# (v0.5.7) Regras do release. O R8 (encolhimento/ofuscação) renomeia e remove o que nenhum código
# Java/Kotlin chama diretamente. Os plugins do Tauri são chamados por reflexão (nome da classe vindo
# do Rust), os argumentos dos comandos são lidos por Jackson (campos e genéricos) e a ponte com o
# Rust é JNI (nome do método). Sem estas regras o APK de release derrubava o app ao abrir a câmera.

# Jackson e as anotações dos plugins leem estes atributos em tempo de execução.
-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod,RuntimeVisibleAnnotations,RuntimeVisibleParameterAnnotations
# Nomes de arquivo e linha nos relatórios de falha.
-keepattributes SourceFile,LineNumberTable

# API do Tauri e todos os plugins (leitor de QR Code, Deep Link, haptics e o pta-controller).
-keep class app.tauri.** { *; }
-keep class app.tauri.ptacontroller.** { *; }
-keep class app.tauri.barcodescanner.** { *; }
-keep class org.playtogetheranywhere.app.** { *; }

# Jackson (argumentos dos comandos).
-keep class com.fasterxml.jackson.** { *; }
-dontwarn com.fasterxml.jackson.**
-dontwarn java.beans.**
-dontwarn javax.lang.model.**

# Qualquer método nativo (JNI) mantém o nome.
-keepclasseswithmembernames class * { native <methods>; }