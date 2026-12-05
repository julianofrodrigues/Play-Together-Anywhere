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

# Instaladores (NSIS .exe e MSI)
Get-ChildItem $bundle -Recurse -File -Include *-setup.exe, *.msi | Copy-Item -Destination $out -Force

# Versão portátil (executável sem instalador)
if (Test-Path $exe) {
    Copy-Item $exe (Join-Path $out "$name $version (portatil).exe") -Force
}

# Hashes SHA-256 para o usuário conferir o download
Get-ChildItem $out -File -Exclude SHA256SUMS.txt |
    ForEach-Object { "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name } |
    Set-Content (Join-Path $out "SHA256SUMS.txt") -Encoding utf8

Write-Host "Arquivos em $out"
Get-ChildItem $out | ForEach-Object { Write-Host " - $($_.Name)" }
