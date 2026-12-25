# Prepare une version signee dans dist\ : les trois fichiers a mettre en ligne.
# -Page : page des changements, montree avant l'installation. Deduite de l'adresse avec GitHub.
# La version est celle de loader\Cargo.toml. Il faut la cle privee (voir tools\sign).
param([string]$Page)
Set-Location $PSScriptRoot
$sign = 'tools\sign\target\release\sign.exe'
cmd /c "cargo build --release --manifest-path tools\sign\Cargo.toml 2>&1"
if ($LASTEXITCODE) { exit 1 }
# La cle integree doit etre celle qui signe, sinon les mises a jour seraient refusees.
if ((& $sign key) -ne (Get-Content loader\release.pub).Trim()) { 'ECHEC : loader\release.pub ne correspond pas a la cle privee'; exit 1 }
$url = "$(Get-Content loader\update-url.txt)".Trim()
if (-not $url) { 'ECHEC : loader\update-url.txt est vide, cette version ne trouverait jamais les suivantes'; exit 1 }
$version = [regex]::Match((Get-Content loader\Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
if (-not $Page -and $url -match '^(https://github\.com/[^/]+/[^/]+)/') { $Page = "$($Matches[1])/releases/tag/v$version" }
if (-not $Page) { 'ECHEC : indiquer -Page, la page qui presente les changements'; exit 1 }
& .\build.ps1
if ($LASTEXITCODE) { exit 1 }
Copy-Item loader\target\release\msimg32.dll dist\msimg32.dll
& $sign file $version dist\msimg32.dll dist\fs-plus.txt $Page
if ($LASTEXITCODE) { exit 1 }
"version $version prete : dist\FS-Plus-Setup.exe, dist\msimg32.dll, dist\fs-plus.txt"
