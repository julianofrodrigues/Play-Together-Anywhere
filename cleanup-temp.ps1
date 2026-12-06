# Remove só os arquivos temporários criados durante o desenvolvimento da v0.4 (logs, scripts de apoio
# e o diretório de build separado). Não toca em código, docs, target/ nem release/.
$root = $PSScriptRoot
$files = @(
  "tsc.log", "vite.log", "grep-ver.txt", "ps.json",
  "src-tauri\build.ps1", "src-tauri\test.ps1", "src-tauri\grep-api.ps1", "src-tauri\grep-api.txt",
  "src-tauri\ps-list.ps1", "src-tauri\ps-list.txt", "src-tauri\ping.txt", "src-tauri\build.log",
  "src-tauri\test.log", "src-tauri\test-copy.log", "src-tauri\fetch.log", "src-tauri\dirs.txt", "src-tauri\b2.log"
)
foreach ($f in $files) {
  $p = Join-Path $root $f
  if (Test-Path -LiteralPath $p -PathType Leaf) { Remove-Item -LiteralPath $p -Force }
}
$dir = Join-Path $root "src-tauri\target-v04"
if (Test-Path -LiteralPath $dir -PathType Container) { Remove-Item -LiteralPath $dir -Recurse -Force }
"limpo" | Set-Content (Join-Path $root "cleanup-done.txt")
