# Comprendre, compiler, publier

## Fonctionnement

| Dossier | Rôle |
|---|---|
| `loader/` | `msimg32.dll`, chargé par l'application au démarrage. Transmet les appels au vrai composant Windows, se branche sur WebView2 et dessine le verre. |
| `glass/` | Partie affichée dans la page, écrite en Rust puis convertie en JavaScript, car la page interdit le WebAssembly. |
| `setup/` | Installateur. |
| `tools/` | Conversion, contrôle de la conversion et signature. |

Journal technique : `%LOCALAPPDATA%\FS Plus\fs-plus.log`.

Pour ouvrir l'application une fois sans l'addon, définir la variable d'environnement `FS_PLUS_OFF=1`.

## Compiler

Il faut Rust (avec la cible `wasm32-unknown-unknown`), `wasm-bindgen-cli` 0.2.100 et Node.js, puis :

```powershell
.\build.ps1
```

L'installateur est créé dans `dist\`.

## Publier une version

1. Vérifier l'adresse dans `loader/update-url.txt`. Avec GitHub :
   `https://github.com/COMPTE/fs-plus/releases/latest/download`
2. Augmenter la version dans `loader/Cargo.toml` et `setup/Cargo.toml`.
3. Lancer `.\release.ps1`, puis mettre en ligne les trois fichiers de `dist\`.

Le tag GitHub doit être `v` suivi de la version, car l'addon y renvoie pour montrer les changements.
Sans GitHub, indiquer la page avec `.\release.ps1 -Page https://…`.

## Signature des mises à jour

Chaque version est signée (Ed25519). L'addon refuse un fichier non signé, modifié ou plus ancien.
`Get-FileHash msimg32.dll` doit donner l'empreinte affichée par l'addon.

La clé privée est dans `%USERPROFILE%\.fs-plus\release.key`, hors du dépôt : elle ne doit jamais être
publiée. Perdue, elle oblige chacun à réinstaller l'addon à la main.

Pour publier son propre dérivé, remplacer `loader/release.pub` par sa clé (`sign key`).
