<p align="center">
  <img src="docs/banner.svg" alt="FS Plus, un addon pour FranceStudent IA" width="100%">
</p>

<p align="center">
  <b><a href="../../releases/download/v0.3.0-alpha.1/FS-Plus-Setup.exe">⬇️ Télécharger l'alpha pour Windows</a></b>
  &nbsp;·&nbsp; <a href="../../releases">Nouveautés</a>
  &nbsp;·&nbsp; <a href="../../issues/new/choose">Signaler un problème</a>
</p>

**FS Plus** ajoute des fonctions à l'application Windows **FranceStudent IA** déjà installée sur ton
PC. Il ne modifie pas le fichier de l'application, ne contient pas son code et se retire quand tu veux.

> [!WARNING]
> **Version alpha.** Des bugs sont possibles et tout peut encore changer. Projet indépendant, testé
> avec FranceStudent IA 0.3.2 sur Windows 11.

## Ce qu'il ajoute

| | |
|---|---|
| 🫧 **Liquid Glass** | L'interface devient du verre et déforme en direct ce qui se trouve derrière. Trois styles (Regular, Frosted, Dome) et 11 réglages. |
| 🔗 **Styles à partager** | Ton réglage tient dans un code : envoie-le, l'autre le colle. |
| 📌 **Premier plan** | Une épingle garde l'application au-dessus des autres fenêtres. |
| 🔔 **Mises à jour au choix** | FS Plus te prévient, tu décides. Rien n'est téléchargé sans ton accord. |

## Installer

1. Installe d'abord **FranceStudent IA**.
2. Télécharge [**FS-Plus-Setup.exe**](../../releases/download/v0.3.0-alpha.1/FS-Plus-Setup.exe) et lance-le.
3. Ferme l'application, puis rouvre-la.

Les réglages sont dans **Paramètres > Apparence**.

**Désinstaller ou réinstaller :** relance `FS-Plus-Setup.exe`.

## Questions fréquentes

<details>
<summary><b>Windows ou mon antivirus affiche une alerte, est-ce normal ?</b></summary><br>

C'est possible : l'installateur n'a pas de certificat payant, et la façon dont l'addon se branche sur
l'application peut être signalée par un antivirus. Ne contourne pas l'alerte les yeux fermés. Compare
d'abord l'empreinte de ton fichier à celle de la page de la version :

```powershell
Get-FileHash .\FS-Plus-Setup.exe
```

Tu peux aussi lire le code et [compiler l'addon toi-même](CONTRIBUTING.md).
</details>

<details>
<summary><b>FS Plus voit-il mes conversations ?</b></summary><br>

L'addon s'exécute dans la page de l'application, mais il ne lit, n'enregistre et n'envoie ni tes
conversations ni tes identifiants. Le code est public pour que chacun puisse le vérifier.
</details>

<details>
<summary><b>Que fait-il sur Internet ?</b></summary><br>

Une seule chose : chercher si une nouvelle version existe, sur GitHub. Cette recherche se coupe dans
**Paramètres > Apparence > FS Plus**.
</details>

<details>
<summary><b>Pourquoi capture-t-il les fenêtres derrière l'application ?</b></summary><br>

Pour dessiner l'effet de verre. Il capture jusqu'à 4 fenêtres. Les images restent sur ta carte
graphique, elles ne sont ni enregistrées ni envoyées. Si tu coupes Liquid Glass, la capture s'arrête.
</details>

<details>
<summary><b>L'application ne s'ouvre plus correctement, que faire ?</b></summary><br>

Après trois démarrages ratés, FS Plus se désactive tout seul. Tu peux aussi le désinstaller avec
`FS-Plus-Setup.exe`, puis [signaler le problème](../../issues/new/choose).
</details>

## Participer

Une idée ou un bug ? [Ouvre un ticket](../../issues/new/choose). Pour le code, tout est dans
[CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

[MIT](LICENSE). Les formules de réfraction viennent de
[LiquidGlass](https://github.com/ybouane/liquidglass) de ybouane (MIT).
FranceStudent IA appartient à France Student et n'est pas inclus dans ce dépôt.
