# (v0.5.6) Copia os APKs de release já gerados pelo Gradle para release\v<versão>\android\, com o
# nome final, confere a assinatura e gera o SHA256SUMS.txt. É a última etapa do build-apk.ps1,
# separada para quando o build terminou mas a cópia não aconteceu. Não compila nada.
# Uso (na raiz do projeto):  powershell -ExecutionPolicy Bypass -File scripts\collect-apk.ps1
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$version = (Get-Content (Join-Path $root "src-tauri\tauri.conf.json") -Raw | ConvertFrom-Json).version
$apkDir = Join-Path $root "src-tauri\gen\android\app\build\outputs\apk"
$out = Join-Path $root "release\v$version\android"
$abi = @{ arm64 = "arm64-v8a"; arm = "armeabi-v7a"; x86 = "x86"; x86_64 = "x86_64"; universal = "universal" }

if (-not $env:JAVA_HOME -and -not (Get-Command java -ErrorAction SilentlyContinue)) {
    $jbr = "C:\Program Files\Android\Android Studio\jbr"
    if (Test-Path (Join-Path $jbr "bin\java.exe")) { $env:JAVA_HOME = $jbr; $env:PATH = "$jbr\bin;$env:PATH" }
}
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android\Sdk" }
$apksigner = Get-ChildItem (Join-Path $sdk "build-tools\*\apksigner.bat") -ErrorAction SilentlyContinue |
    Sort-Object { [version]($_.Directory.Name -replace '[^0-9.]', '') } | Select-Object -Last 1

New-Item -ItemType Directory -Force $out | Out-Null
$found = @(Get-ChildItem $apkDir -Recurse -File -Filter "app-*-release.apk")
if ($found.Count -eq 0) { throw "Nenhum APK de release assinado em $apkDir. Rode scripts\build-apk.ps1 antes." }

foreach ($apk in $found) {
    $flavor = $apk.Directory.Parent.Name
    $tag = if ($abi.ContainsKey($flavor)) { $abi[$flavor] } else { $flavor }
    $dest = Join-Path $out "Play-Together-Anywhere_${version}_${tag}.apk"
    Copy-Item $apk.FullName $dest -Force
    $ok = "não conferida (apksigner não encontrado)"
    if ($apksigner) {
        # O Java do apksigner escreve avisos ("restricted method") na saída de erro. Com "Stop", o
        # PowerShell 5.1 tratava esses avisos como erro fatal; só o código de saída importa.
        $ErrorActionPreference = "Continue"
        $null = & $apksigner.FullName verify $dest 2>&1
        $code = $LASTEXITCODE
        $ErrorActionPreference = "Stop"
        $ok = if ($code -eq 0) { "assinatura OK" } else { "ASSINATURA COM PROBLEMA" }
    }
    Write-Host ("{0}  {1:N1} MB  ({2}, gerado {3})" -f (Split-Path $dest -Leaf), ($apk.Length / 1MB), $ok, $apk.LastWriteTime.ToString("dd/MM HH:mm"))
}

Get-ChildItem (Join-Path $out "*.apk") |
    ForEach-Object { "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name } |
    Set-Content (Join-Path $out "SHA256SUMS.txt") -Encoding utf8
Write-Host "Pronto: $out"
