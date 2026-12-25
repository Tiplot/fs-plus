# Compile tout : la page (WebAssembly), le composant, puis l'installateur dans dist\.
# -Test : composant d'essai, qui peut s'ouvrir a cote de l'application deja lancee.
param([switch]$Test)
Set-Location $PSScriptRoot
function Run($command) { cmd /c "$command 2>&1"; if ($LASTEXITCODE) { Write-Output "ECHEC : $command"; exit 1 } }
# Les chemins de ce PC (donc le nom d'utilisateur) ne doivent pas finir dans les fichiers publies.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$sysroot = "$(rustc --print sysroot)"
$remap = "--remap-path-prefix=$PSScriptRoot=fs-plus", "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$sysroot=rust"
$sep = [string][char]31
$env:CARGO_ENCODED_RUSTFLAGS = $remap -join $sep
Run 'cargo build --manifest-path glass\Cargo.toml --target wasm32-unknown-unknown --release'
if (-not (Test-Path node_modules)) { Run 'npm install --no-audit --no-fund' }
New-Item -ItemType Directory -Force glass\pkg | Out-Null
Run 'node tools\convert.mjs strip glass\target\wasm32-unknown-unknown\release\glass.wasm glass\pkg\glass.raw.wasm'
Run 'wasm-bindgen --target no-modules --no-typescript --out-dir glass\pkg --out-name glass glass\pkg\glass.raw.wasm'
Run 'node tools\convert.mjs js glass\pkg\glass_bg.wasm glass\pkg\glass_module.js'
Run 'cargo build --manifest-path tools\check\Cargo.toml --target wasm32-unknown-unknown --release'
$check = 'tools\check\target\wasm32-unknown-unknown\release\check.wasm'
Run "node tools\convert.mjs js $check glass\pkg\check.js"
Run "node tools\check.mjs $check glass\pkg\check.js"
$env:CARGO_ENCODED_RUSTFLAGS = ($remap + '-C' + 'target-feature=+crt-static') -join $sep
Set-Location loader
if ($Test) { Run 'cargo build --release --features side-by-side --target-dir target\essai'; exit 0 }
Run 'cargo build --release'
Set-Location ..\setup
Run 'cargo build --release'
Set-Location ..
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item setup\target\release\fs-plus-setup.exe dist\FS-Plus-Setup.exe
Get-FileHash dist\FS-Plus-Setup.exe -Algorithm SHA256 | ForEach-Object { "dist\FS-Plus-Setup.exe $($_.Hash)" }
