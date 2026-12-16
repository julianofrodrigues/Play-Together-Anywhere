# (v0.5.6) Gera o APK de release LEVE do Android, assinado, pronto para instalar no celular/tablet e
# para anexar a uma Release do GitHub. Uso (na raiz do projeto):
#
#   powershell -ExecutionPolicy Bypass -File scripts\build-apk.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\build-apk.ps1 -Targets aarch64        # só 64 bits
#   powershell -ExecutionPolicy Bypass -File scripts\build-apk.ps1 -Targets aarch64,armv7,x86_64
#
# Por que o APK antigo tinha ~1 GB: era o de DEPURAÇÃO (`--debug`), com os símbolos de depuração do
# Rust, sem otimização e com as 4 arquiteturas num arquivo só. Este script gera o de RELEASE
# (otimizado, sem símbolos: `[profile.release]` do Cargo.toml) e UM APK POR ARQUITETURA
# (`--split-per-abi`): cada aparelho baixa só o código do processador dele.
#
# Arquiteturas: aarch64 = arm64-v8a (quase todos os celulares e tablets de 2017 para cá);
# armv7 = armeabi-v7a (aparelhos antigos de 32 bits); x86_64 = emuladores e alguns Chromebooks.
#
# Assinatura: o Android só instala APK assinado, e uma atualização só instala por cima se a
# assinatura for a mesma. Na primeira vez o script cria a chave em %USERPROFILE%\.android-keys\
# (FORA do projeto) e o src-tauri\gen\android\keystore.properties (fora do Git). Guarde a chave e a
# senha: sem elas, a próxima versão não instala por cima da atual (é preciso desinstalar antes).
param(
    [string[]]$Targets = @("aarch64", "armv7")
)
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$conf = Get-Content (Join-Path $root "src-tauri\tauri.conf.json") -Raw | ConvertFrom-Json
$version = $conf.version
$android = Join-Path $root "src-tauri\gen\android"
$props = Join-Path $android "keystore.properties"
$valid = @("aarch64", "armv7", "i686", "x86_64")
$Targets = @($Targets | ForEach-Object { $_ -split "," } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
foreach ($t in $Targets) {
    if ($valid -notcontains $t) { throw "Arquitetura desconhecida: $t (use $($valid -join ', '))." }
}

function Find-Tool([string]$name, [string[]]$candidates) {
    foreach ($c in $candidates) {
        if ($c -and (Test-Path $c)) { return $c }
    }
    $cmd = Get-Command $name -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    return $null
}

# ---------------------------------------------------------------- 1. chave de assinatura
if (-not (Test-Path $props)) {
    $keytool = Find-Tool "keytool.exe" @(
        $(if ($env:JAVA_HOME) { Join-Path $env:JAVA_HOME "bin\keytool.exe" }),
        "C:\Program Files\Android\Android Studio\jbr\bin\keytool.exe"
    )
    if (-not $keytool) { throw "keytool não encontrado. Defina JAVA_HOME (o JDK do Android Studio fica em 'Android Studio\jbr')." }
    $keyDir = Join-Path $env:USERPROFILE ".android-keys"
    $keyFile = Join-Path $keyDir "play-together-anywhere.jks"
    New-Item -ItemType Directory -Force $keyDir | Out-Null
    Write-Host "Primeira vez: criando a chave de assinatura em $keyFile"
    $secure = Read-Host "Escolha uma senha para a chave (mínimo 6 caracteres; ANOTE-A)" -AsSecureString
    $plain = [Runtime.InteropServices.Marshal]::PtrToStringAuto([Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure))
    if ($plain.Length -lt 6) { throw "A senha precisa de pelo menos 6 caracteres." }
    # A senha vai por variável de ambiente (`:env`), e não pela linha de comando.
    $env:PTA_KEY_PASS = $plain
    try {
        if (-not (Test-Path $keyFile)) {
            & $keytool -genkeypair -keystore $keyFile -alias pta -keyalg RSA -keysize 2048 -validity 10000 `
                -storepass:env PTA_KEY_PASS -keypass:env PTA_KEY_PASS -dname "CN=Play Together Anywhere, O=Play Together Anywhere"
            if ($LASTEXITCODE -ne 0) { throw "O keytool não conseguiu criar a chave." }
        }
    } finally {
        Remove-Item Env:PTA_KEY_PASS -ErrorAction SilentlyContinue
    }
    # Arquivo de propriedades do Java: barras normais no caminho; a senha fica só neste arquivo,
    # que o .gitignore mantém fora do repositório (keystore.properties).
    @(
        "storeFile=$($keyFile -replace '\\', '/')",
        "storePassword=$plain",
        "keyAlias=pta",
        "keyPassword=$plain"
    ) | Set-Content $props -Encoding ascii
    $plain = $null
    Write-Host "Chave criada. Faça uma cópia de $keyFile e de $props em um lugar seguro."
}

# ---------------------------------------------------------------- 2. build
Write-Host "Gerando o APK de release $version para: $($Targets -join ', ') (a primeira vez pode levar mais de 20 minutos)"
Push-Location $root
try {
    $npmArgs = @("run", "tauri", "--", "android", "build", "--apk", "--split-per-abi", "--target") + $Targets
    & npm.cmd @npmArgs
    if ($LASTEXITCODE -ne 0) { throw "O build do Android falhou (veja as mensagens acima)." }
} finally {
    Pop-Location
}

# ---------------------------------------------------------------- 3. coleta
$abi = @{ arm64 = "arm64-v8a"; arm = "armeabi-v7a"; x86 = "x86"; x86_64 = "x86_64"; universal = "universal" }
$outputs = Join-Path $android "app\build\outputs\apk"
$out = Join-Path $root "release\v$version\android"
New-Item -ItemType Directory -Force $out | Out-Null
Get-ChildItem (Join-Path $out "*") -File -Include *.apk, SHA256SUMS.txt -ErrorAction SilentlyContinue | Remove-Item -Force

# (v0.5.8) Escolhe os APKs pelas arquiteturas pedidas, não pela hora do arquivo. Antes, um APK que
# o Gradle considerou atualizado (sem mudança desde o build anterior) não era copiado, e a pasta
# saía só com o outro. O build acima terminou sem erro, então os dois estão em dia.
$flavorOf = @{ aarch64 = "arm64"; armv7 = "arm"; i686 = "x86"; x86_64 = "x86_64" }
$wanted = @($Targets | ForEach-Object { if ($flavorOf.ContainsKey($_)) { $flavorOf[$_] } else { $_ } })
$apks = @(Get-ChildItem $outputs -Recurse -File -Filter "*-release*.apk" | Where-Object { $wanted -contains $_.Directory.Parent.Name })
$missing = @($wanted | Where-Object { $f = $_; -not ($apks | Where-Object { $_.Directory.Parent.Name -eq $f }) })
if ($missing.Count -gt 0) { throw "O Gradle não gerou o APK de: $($missing -join ', ') (em $outputs)." }

# O apksigner precisa de Java. Sem JAVA_HOME (o Tauri acha o Java do Android Studio sozinho, mas o
# apksigner não), a verificação falhava com "JAVA_HOME is not set" e o aviso parecia problema de assinatura.
if (-not $env:JAVA_HOME -and -not (Get-Command java -ErrorAction SilentlyContinue)) {
    $jbr = "C:\Program Files\Android\Android Studio\jbr"
    if (Test-Path (Join-Path $jbr "bin\java.exe")) {
        $env:JAVA_HOME = $jbr
        $env:PATH = "$jbr\bin;$env:PATH"
    }
}
# Sem ANDROID_HOME, o Tauri usa o SDK padrão do Android Studio; aqui também.
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android\Sdk" }
$apksigner = Get-ChildItem (Join-Path $sdk "build-tools\*\apksigner.bat") -ErrorAction SilentlyContinue |
    Sort-Object { [version]($_.Directory.Name -replace '[^0-9.]', '') } -ErrorAction SilentlyContinue |
    Select-Object -Last 1

foreach ($apk in $apks) {
    $flavor = $apk.Directory.Parent.Name
    $tag = if ($abi.ContainsKey($flavor)) { $abi[$flavor] } else { $flavor }
    if ($apk.Name -like "*unsigned*") {
        Write-Warning "$($apk.Name) saiu SEM assinatura (confira $props). O Android não instala APK sem assinatura."
        $tag = "$tag-SEM-ASSINATURA"
    }
    $dest = Join-Path $out "Play-Together-Anywhere_${version}_${tag}.apk"
    Copy-Item $apk.FullName $dest -Force
    if ($apksigner -and $apk.Name -notlike "*unsigned*") {
        # Avisos do Java na saída de erro não podem parar o script (PowerShell 5.1 + "Stop").
        $ErrorActionPreference = "Continue"
        $check = & $apksigner.FullName verify $dest 2>&1 | Out-String
        $code = $LASTEXITCODE
        $ErrorActionPreference = "Stop"
        if ($code -ne 0) {
            Write-Warning "A assinatura de $dest não passou no apksigner verify:`n$($check.Trim())"
        } else {
            Write-Host "Assinatura conferida: $(Split-Path $dest -Leaf)"
        }
    }
}

Get-ChildItem (Join-Path $out "*.apk") |
    ForEach-Object { "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name } |
    Set-Content (Join-Path $out "SHA256SUMS.txt") -Encoding utf8

Write-Host ""
Write-Host "APKs em $out"
Get-ChildItem (Join-Path $out "*.apk") | ForEach-Object { Write-Host (" - {0}  ({1:N1} MB)" -f $_.Name, ($_.Length / 1MB)) }
Write-Host "Para o tablet/celular: use o arm64-v8a (aparelhos de 32 bits: armeabi-v7a)."
