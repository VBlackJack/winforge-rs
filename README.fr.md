# winforge-rs

[English](README.md)

**Installer un PC Windows d'un coup : choisir les applications, regarder le plan, laisser
faire.**

winforge-rs est un exécutable portable unique qui installe et met à jour des applications
Windows depuis un catalogue qui vous appartient. Posez-le dans un dossier avec un fichier
`profile.toml`, donnez le dossier à quelqu'un, et un double-clic installe la sélection. La
fenêtre écrit ce fichier, et `winforge save-profile` aussi.

État : **en développement, aucune version publiée.** Rien de ce qui suit n'est une
promesse sur une version publiée ; ce qui fonctionne est ce que les tests couvrent.

## Pourquoi un de plus

| | Ninite | winget / UniGetUI | winforge-rs |
| --- | --- | --- | --- |
| Catalogue qu'on peut enrichir | non | oui | oui |
| Fonctionne sans rien de préinstallé | oui | exige App Installer | l'amorce |
| Hors ligne ou réseau isolé | non | partiellement | première tranche, v0.3 |
| Mises à jour sans payer | non | oui | oui |
| Dit ce qu'il ne sait pas faire | non | partiellement | oui, par conception |
| Portable, aucun runtime à installer | oui | .NET pour UniGetUI | oui |
| Open source | non | oui | Apache 2.0 |

## Ce qu'il ne prétendra pas faire

Ce sont des limites assumées, écrites pour que personne n'ait à les découvrir.

- **Il ne refuse pas les logiciels embarqués.** Le faire suppose d'utiliser l'installeur
  entreprise de l'éditeur, et la plupart des applications n'en ont pas. Quand le
  catalogue en a un, c'est celui-là qui est utilisé.
- **Il ne désinstalle que ce qu'il sait désinstaller silencieusement.** Environ un tiers
  des paquets installés publient une commande de désinstallation silencieuse. Pour les
  autres, la commande vous est affichée, pas exécutée dans votre dos.
- **Il ne restaure ni une version antérieure ni un réglage Windows.** La désinstallation
  retire ce qui a été installé. C'est tout ce qu'elle affirme.
- **Installer n'est pas avoir installé.** C'est la détection qui décide si une application
  est bien arrivée sur la machine ; le code de sortie d'un installeur explique seulement
  un échec.
- **Un lecteur d'écran ne peut pas lire la fenêtre.** La boîte à outils avec laquelle elle
  est construite ne publie aucun arbre d'accessibilité : pour un logiciel d'assistance, la
  fenêtre est un rectangle opaque. Elle se pilote entièrement au clavier et chaque état
  s'y lit en mots plutôt qu'en couleur, mais si vous utilisez un lecteur d'écran, passez
  par `winforge` en ligne de commande : c'est un programme console, votre lecteur le gère
  nativement, et il sait tout ce que la fenêtre sait faire. `winforge profiles` liste les
  sélections que propose la fenêtre et `winforge install --profile <nom>` en exécute une.

## Comment il fonctionne

1. Le catalogue est un fichier par application sous `catalog/apps`, compilé dans
   l'exécutable, vos ajouts étant lus sur le disque à côté.
2. Un plan est construit et affiché d'abord : ce qui sera installé, dans quel ordre, et
   tout ce qui sera écarté avec la raison.
3. Les téléchargements sont simultanés ; les installations se font une par une, parce
   qu'une seconde transaction Windows Installer échoue tant que la première tient le
   mutex de l'installeur.
4. Chaque application est revérifiée ensuite. L'exécution écrit un seul reçu contenant ce
   qui s'est passé et comment chaque application pourrait être retirée.

Les sources sont essayées dans un ordre configuré, winget d'abord et l'installeur de
l'éditeur en secours. Le catalogue livré atteint 201 de ses 210 applications par
winget et 21 par une URL d'éditeur ; l'ordre inverse imposerait de maintenir un résolveur
par éditeur pour tout le catalogue.

## Archive hors ligne

Pour un ordinateur sans réseau, récupérez une fois les installeurs sur un ordinateur qui en
a un :

```powershell
winforge pack D:\archive git steam google-chrome
```

puis emportez le dossier sur l'autre ordinateur et lancez-y `winforge install --from D:\archive`.
Le dossier contient `profile.toml`, une copie de `winforge.exe` et
`artifacts/<id-application>/<fichier>`, avec `artifacts/manifest.json` qui dit ce qu'est
chaque fichier.

- **C'est tout ou rien.** L'archive ne contient que des installeurs d'éditeur, parce qu'un
  gestionnaire de paquets a besoin du réseau. Si une application choisie (ou une dépendance
  requise) n'a pas d'URL d'éditeur que ce programme sait suivre, ou a un installeur qui ne
  peut pas s'exécuter sans fenêtre, `pack` refuse toute l'archive, nomme chaque application
  avec la raison, et n'écrit rien. Aujourd'hui cela couvre 7 des 210 applications.
- **Il vérifie avant d'installer.** `install --from` recalcule l'empreinte et inspecte chaque
  fichier avant que le premier ne s'exécute, et refuse toute l'exécution si l'un manque, a
  changé, n'est pas un installeur ou ne correspond plus à l'URL du catalogue. Il n'appelle
  jamais winget, et ne se combine pas avec `--install-winget`.
- **Une empreinte prouve moins qu'il n'y paraît.** 2 de ces 7 entrées (`git`, `epic-games-launcher`) fixent
  une empreinte dans le catalogue. Pour les 5 autres, l'empreinte du manifeste montre qu'un fichier n'a pas changé
  depuis l'empaquetage, pas que c'est celui que l'éditeur a publié, et une URL "latest" est
  figée au moment de l'empaquetage.
- **Il n'y a pas de reprise hors ligne.** Si un installeur redémarre l'ordinateur, relancez
  ensuite `winforge install --from <dossier>` : `winforge resume` refait un plan depuis le
  réseau.

## Compiler

```powershell
cargo xtask check
```

Cette commande enchaîne le formatage, clippy, les tests, `cargo deny` et la garde
typographique, soit ce que lance la CI. La version de la chaîne d'outils est figée dans
`rust-toolchain.toml`.

## Organisation

| Crate | Contenu |
| --- | --- |
| `winforge-core` | Types du domaine, catalogue, profils. Aucun code de plateforme. |
| `winforge-detect` | Ce qui est installé, lu dans le registre et le système de fichiers. |
| `winforge-engine` | Construction du plan, téléchargement, installation, reçus. |
| `winforge-i18n` | Localisation partagée par les crates qui affichent du texte. |
| `winforge-cli` | La commande `winforge`, qui est aussi le chemin accessible. |
| `winforge-gui` | La fenêtre. |
| `xtask` | Outillage de développement. |

## Licence

Apache 2.0. Voir [LICENSE](LICENSE).
