# Copia os instaladores gerados por `npm run tauri build` para release/v<versão>/.
# Uso (na raiz do projeto):  powershell -ExecutionPolicy Bypass -File scripts\package-release.ps1
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$conf = Get-Content (Join-Path $root "src-tauri\tauri.conf.json") -Raw | ConvertFrom-Json
$version = $conf.version
$name = $conf.productName

$bundle = Join-Path $root "src-tauri\target\release\bundle"
$exe = Join-Path $root "src-tauri\target\release\play-together-anywhere.exe"
$out = Join-Path $root "release\v$version"

if (-not (Test-Path $bundle)) {
    throw "Build não encontrado. Rode 'npm run tauri build' antes."
}

New-Item -ItemType Directory -Force $out | Out-Null

# (v0.5.6) Só os instaladores DESTA versão. A pasta bundle\ guarda os de todas as versões já
# compiladas, e antes todos iam para a release: a 0.5.5 levava junto os instaladores da 0.2.0 à
# 0.5.4, que ainda tinham o ícone padrão do Tauri. Instaladores de outras versões que tenham
# sobrado em release\v<versão>\ são removidos (são cópias; os originais continuam em bundle\).
$tag = "_${version}_"
Get-ChildItem (Join-Path $out "*") -File -Include *-setup.exe, *.msi -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -notlike "*$tag*" } |
    ForEach-Object { Write-Host " (removido de uma versão anterior) $($_.Name)"; Remove-Item $_.FullName -Force }

# Instaladores (NSIS .exe e MSI)
$installers = @(Get-ChildItem $bundle -Recurse -File -Include *-setup.exe, *.msi | Where-Object { $_.Name -like "*$tag*" })
if ($installers.Count -eq 0) {
    throw "Nenhum instalador da versão $version em $bundle. Rode 'npm run tauri build' antes."
}
$installers | Copy-Item -Destination $out -Force

# Versão portátil (executável sem instalador)
if (Test-Path $exe) {
    Copy-Item $exe (Join-Path $out "$name $version (portatil).exe") -Force
}

# Hashes SHA-256 para o usuário conferir o download
# (v0.5.6) Com `\*` no caminho: sem curinga, o -Exclude do PowerShell 5.1 não lista nada e o
# SHA256SUMS.txt saía vazio (não era criado).
Get-ChildItem (Join-Path $out "*") -File -Exclude SHA256SUMS.txt |
    ForEach-Object { "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name } |
    Set-Content (Join-Path $out "SHA256SUMS.txt") -Encoding utf8

Write-Host "Arquivos em $out"
Get-ChildItem $out | ForEach-Object { Write-Host " - $($_.Name)" }
