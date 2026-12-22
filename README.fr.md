# winforge-rs

[English](README.md)

**Installer un PC Windows d'un coup : choisir les applications, regarder le plan, laisser
faire.**

WinForge est un dossier portable qui installe et met à jour des applications
Windows depuis un catalogue qui vous appartient. Posez-le dans un dossier avec un fichier
`profile.toml`, donnez le dossier à quelqu'un, et un double-clic sur `winforge-gui.exe`
(aujourd'hui la fenêtre ; `winforge.exe` est la ligne de commande) affiche le plan de la
sélection. La fenêtre écrit ce fichier, et `winforge save-profile` aussi.

État : **une deuxième pré-version, v0.1.0-pre.2, est publiée sur [GitHub Releases](https://github.com/VBlackJack/winforge-rs/releases).** C'est une
version préliminaire : les formats de fichiers (profil, reçus, état de reprise, configuration)
peuvent changer dans une version ultérieure, sans migration. Les binaires ne sont pas signés,
donc Windows SmartScreen avertit ("Windows a protégé votre ordinateur" : Informations
complémentaires, puis Exécuter quand même). Les limites connues, et ce qui n'a pas été essayé sur
un vrai ordinateur, sont dans les
[notes de version](docs/fr/release-notes/v0.1.0-pre.2.md), et
[docs/fr/format.md](docs/fr/format.md) dit ce qu'est chaque fichier sur disque, quels numéros
chaque lecteur accepte, et ce qui n'est délibérément pas promis.

## Pourquoi un de plus

| | Ninite | winget / UniGetUI | WinForge |
| --- | --- | --- | --- |
| Catalogue qu'on peut enrichir | non | oui | oui |
| Fonctionne sans rien de préinstallé | oui | exige App Installer | l'amorce |
| Hors ligne ou réseau isolé | non | partiellement | première tranche, en ligne de commande seulement |
| Mises à jour sans payer | non | oui | oui |
| Dit ce qu'il ne sait pas faire | non | partiellement | oui, par conception |
| Portable, aucun runtime à installer | oui | .NET pour UniGetUI | oui |
| Open source | non | oui | Apache 2.0 |

## Ce qu'il ne prétendra pas faire

Ce sont des limites assumées, écrites pour que personne n'ait à les découvrir.

- **Il ne refuse pas les logiciels embarqués.** Le faire suppose d'utiliser l'installeur
  entreprise de l'éditeur, et la plupart des applications n'en ont pas. Quand le
  catalogue en a un, c'est celui-là qui est utilisé.
- **Il ne désinstalle que ce qu'il sait désinstaller silencieusement.** La désinstallation se
  fait en ligne de commande, avec `winforge uninstall <application>` : la fenêtre n'a pas de
  bouton pour cela, et seule une application installée par WinForge peut être retirée. Une
  application installée pour tout l'ordinateur se retire depuis un terminal ouvert avec
  l'autorisation administrateur, une application propre à un seul compte depuis un terminal
  ouvert sans elle. Environ un tiers
  des paquets installés publient une commande de désinstallation silencieuse. Pour les
  autres, la commande vous est affichée, pas exécutée dans votre dos. Avant d'en lancer
  une, il vérifie que Windows liste encore l'application avec cette même commande. Si ce n'est
  plus le cas, ce qui arrive après certaines mises à jour, il le dit et laisse l'application en
  place. La seule exception est une application installée par Windows Installer dont l'entrée a
  disparu : quand un seul autre produit de la même famille est là, il le nomme et demande, depuis
  un terminal avec l'autorisation administrateur s'il est installé pour tout l'ordinateur. Avec
  `--yes`, il laisse aussi de côté une application quand rien ne montre que son
  entrée Windows est apparue pendant l'installation, sauf si un gestionnaire de paquets la
  retire : relancez la commande sans `--yes`, vérifiez le nom affiché, et répondez. Avec
  l'autorisation administrateur, winget n'est chargé de retirer que ce qui est installé pour
  tout l'ordinateur. Une application installée pour votre seul compte, comme beaucoup de celles
  du Store, se retire depuis un terminal sans cette autorisation.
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
  nativement, et il sait faire ce que fait la fenêtre. Il n'ouvre pas lui-même l'invite
  administrateur : quand un plan demande cette autorisation, ce qui est le cas courant, lancez-le
  depuis un terminal ouvert avec "Exécuter en tant qu'administrateur". Il ne change pas non plus
  les Préférences de la fenêtre ; sa propre langue est l'option `--language`. `winforge profiles`
  liste les
  sélections que propose la fenêtre et `winforge install --profile <nom>` en exécute une.

## Comment il fonctionne

1. Le catalogue est un fichier par application sous `catalog/apps`, compilé dans
   l'exécutable, vos ajouts étant lus par la commande `winforge` dans
   `%APPDATA%\WinForge\config\catalog` (ou dans le dossier donné par `--catalog`). La fenêtre
   n'utilise que le catalogue livré et ignore ce dossier.
2. Un plan est construit et affiché d'abord : ce qui sera installé, dans quel ordre, et
   tout ce qui sera écarté avec la raison.
3. Les téléchargements sont simultanés ; les installations se font une par une, parce
   qu'une seconde transaction Windows Installer échoue tant que la première tient le
   mutex de l'installeur.
4. Chaque application est revérifiée ensuite. L'exécution écrit un seul reçu contenant ce
   qui s'est passé et comment chaque application pourrait être retirée.

La source de chaque application est choisie à la construction du plan, dans un ordre
configuré : winget d'abord, puis l'installeur de l'éditeur. Si l'outil choisi par le plan
manque, l'exécution ne démarre pas (code de sortie 6) ; s'il disparaît pendant l'exécution,
l'opération échoue. Aucun des deux cas ne bascule sur l'autre source. Le catalogue livré atteint 200 de ses 209 applications par
winget et 21 par une URL d'éditeur ; l'ordre inverse imposerait de maintenir un résolveur <!-- figure: catalog-applications = 209 --> <!-- figure: winget-sources = 200 --> <!-- figure: direct-sources = 21 -->
par éditeur pour tout le catalogue.

## Préparer un PC familial, pas à pas

Pour qui : une personne qui installe les applications d'un proche. Le principe est dans
l'introduction ci-dessus et dans [Installer n'est pas avoir installé](#ce-quil-ne-prétendra-pas-faire).
Le détail de la fenêtre est dans [docs/fr/interface.md](docs/fr/interface.md).

### 1. Récupérer le dossier

- [ ] Télécharger la pré-version la plus récente sur GitHub Releases, ou compiler depuis les sources (voir [Compiler](#compiler)).
- [ ] Repérer `winforge-gui.exe` dans le dossier : c'est lui, la fenêtre.
- [ ] Noter que `winforge.exe` est la ligne de commande : il affiche le plan du profil dans une console et demande avant d'installer. Il n'ouvre jamais lui-même l'invite administrateur. Quand le plan demande cette autorisation, ce qui est le cas courant, le lancer avec "Exécuter en tant qu'administrateur" : sinon il le dit et n'installe rien.
- [ ] Poser `profile.toml` à côté de `winforge-gui.exe` si vous en avez un.

### 2. Premier lancement

- [ ] Double-cliquer sur `winforge-gui.exe`.
- [ ] Si Windows affiche un avertissement SmartScreen, c'est normal : le programme n'est pas encore signé (Informations complémentaires, puis Exécuter quand même).
- [ ] Avec un `profile.toml` à côté, la fenêtre s'ouvre sur le plan.
- [ ] Sans profil, elle s'ouvre sur Applications.
- [ ] Pour changer l'apparence ou la langue de la fenêtre : ouvrir Préférences, la dernière entrée de la liste de gauche. Le thème ("Dracula (sombre)" ou "Clair") change tout de suite, la langue à la prochaine ouverture de WinForge.
- [ ] Le faire dans la fenêtre que vous ouvrez vous-même : celle que WinForge rouvre en administrateur montre la page, mais ses choix sont désactivés.

### 3. Choisir quoi installer

- [ ] Ouvrir Applications dans la liste de gauche.
- [ ] Au choix : dans la rangée de boutons "Profil :", appuyer sur "Base", "Bureautique", "Jeux", "Entreprise" ou "Geek / Dev / IA" (en ligne de commande : `base`, `office`, `gaming`, `enterprise`, `personnel`).
- [ ] Au choix : écrire dans "Rechercher une application" et cocher les applications une à une.
- [ ] Un profil du dossier s'affiche avec "(de ce dossier)" ; "Aucun (tout décocher)" décoche tout.
- [ ] Quand la fenêtre est agrandie par le zoom (Ctrl et +), à partir de 140 % à la taille où elle s'ouvre et plus tôt dans une fenêtre plus petite, la rangée "Profil :" défile avec la liste (remonter en haut pour la voir) et les catégories sont derrière un seul bouton, "Catégorie : ...". La recherche et "Voir le plan" restent visibles.
- [ ] Appuyer sur "Voir le plan".

### 4. Lire le plan

- [ ] Lire la ligne du type "N à installer, N ignorées".
- [ ] Lire la raison écrite sous chaque application ignorée.
- [ ] Pour changer d'avis : "Retour aux applications".

### 5. Autorisation administrateur et winget

- [ ] Si le plan dit "Cette exécution demandera une fois l'autorisation administrateur, avant de commencer.", accepter l'invite Windows. Il n'y en a qu'une par exécution ([détail](docs/fr/interface.md#autorisation-administrateur)).
- [ ] Si ce compte n'est pas administrateur, Windows demande le mot de passe d'un compte administrateur.
- [ ] Si l'invite est refusée, le bandeau dit "Rien n'a été installé." : appuyer de nouveau sur le bouton d'installation et répondre "Oui".
- [ ] winget est vérifié quand on appuie sur "Installer N applications". S'il manque, un bandeau le dit.
- [ ] Appuyer sur "Ouvrir la page d'installation de winget", l'installer, puis revenir appuyer à nouveau sur "Installer N applications".
- [ ] WinForge demande à winget une installation pour tous les comptes, mais ce n'est pas garanti : certaines applications (Microsoft Store, Electron, MSI direct) restent propres à un compte. Une ligne du plan signale celles qu'on sait propres à un compte.

### 6. Lancer et surveiller

- [ ] Appuyer sur "Installer N applications".
- [ ] Quand l'exécution demande l'autorisation administrateur, la fenêtre se ferme dès que vous acceptez l'invite Windows, et WinForge se rouvre en administrateur. Si le plan reconstruit est celui que vous avez approuvé, l'exécution démarre toute seule ; si le plan a changé, un bandeau le dit et rien ne démarre.
- [ ] Regarder Progression : plusieurs téléchargements en même temps, mais une seule installation à la fois.
- [ ] Pour voir le détail : "Afficher le journal".
- [ ] Pour arrêter : "Arrêter après l'installation en cours". L'installeur en cours n'est pas coupé.
- [ ] Fermer la fenêtre pendant une exécution l'arrête aussi après l'étape en cours (les téléchargements ou l'installation en cours). Contrairement au bouton, cela enregistre ce qui reste pour un lancement ultérieur, puis la fenêtre se ferme toute seule. Ne pas la fermer une seconde fois : elle quitterait tout de suite sans enregistrer ce qui reste, et un installeur déjà lancé peut se terminer sans reçu.
- [ ] Une seule exécution à la fois par compte : tant qu'une autre exécution de WinForge est en cours, dans une fenêtre ou en ligne de commande, une exécution lancée depuis la fenêtre ne démarre pas, et Résultat le dit.
- [ ] À la fin, la fenêtre ouvre Résultat toute seule. Si vous aviez quitté Progression pour une autre page, ouvrir Résultat dans la liste de gauche.

### 7. Lire le résultat

- [ ] Ouvrir Résultat.
- [ ] Les groupes sont : "Installées", "Déjà présentes", "En échec", "Non installées".
- [ ] Une application "En échec" donne sa raison. Le code de sortie seul ne décide rien : c'est la détection.
- [ ] "Non installées" : écartées par le plan, ou pas atteintes ; chaque ligne dit pourquoi.
- [ ] "Laissée pour une exécution sans l'autorisation administrateur" nomme les applications qui ne s'installent que pour un seul compte ; sous "Non installées", chacune dit "Non installée ici". Relancer WinForge normalement (pas avec "Exécuter en tant qu'administrateur"), les cocher de nouveau et les installer.

### 8. Redémarrage

- [ ] Si Résultat dit "Redémarrez votre ordinateur pour terminer", redémarrer quand l'exécution est finie (code 3010 : l'exécution continue).
- [ ] Si un installeur lance lui-même le redémarrage (code 1641), l'exécution s'arrête.
- [ ] Après ce redémarrage, relancer `winforge-gui.exe` depuis le même dossier.

### 9. Reprendre une exécution interrompue

- [ ] Relancer depuis le même dossier.
- [ ] Si le reste correspond au profil, il est couvert par le plan du profil, sans bandeau.
- [ ] Sinon un bandeau propose "Ouvrir le plan pour elles", "Plus tard" (il revient au prochain lancement) ou "Ne plus proposer".
- [ ] En ligne de commande : `winforge resume --list`, puis `winforge resume`, ou `winforge resume --forget` pour mettre de côté la plus récente.
- [ ] Limite connue : après l'invite administrateur, la marque de reprise peut se perdre ([détail](docs/fr/interface.md#3-progression)).

### 10. Garder la sélection pour le PC suivant

- [ ] Le faire avant d'installer. Quand l'exécution demande l'autorisation administrateur, ce qui est le cas courant, WinForge se rouvre en administrateur, et cette fenêtre n'enregistre aucun profil : sa page Résultat n'a pas de bouton pour cela.
- [ ] Sur Applications, appuyer d'abord sur un profil de la ligne "Profil :" (il remplace les cases cochées), puis cocher ou décocher des applications. "Enregistrer sous" n'est proposé que si un profil est choisi ; une fenêtre ouverte sur un `profile.toml` a déjà celui-là de choisi.
- [ ] Appuyer sur "Enregistrer sous", taper un nom, appuyer sur "Valider".
- [ ] Après une installation qui n'a pas rouvert la fenêtre en administrateur, Résultat propose aussi "Enregistrer cette sélection comme profil".
- [ ] Lire le chemin dans le bandeau, ou appuyer sur "Afficher le dossier".
- [ ] Le fichier est dans un dossier WinForge des Documents du compte courant, déjà nommé `profile.toml`.
- [ ] Le copier à côté du programme pour le PC suivant.
- [ ] En ligne de commande : `winforge save-profile <dossier>\profile.toml --profile base git`. Le dossier est créé s'il n'existe pas encore.

### 10b. Modifier un profil

- [ ] Sur Applications, appuyer sur un profil de la ligne "Profil :", puis cocher ou décocher des applications.
- [ ] Un profil fourni n'est jamais modifié : appuyer sur "Enregistrer sous", taper un nom (lettres minuscules, chiffres, traits d'union, points), appuyer sur "Valider".
- [ ] Un profil enregistré : "Mettre à jour le profil" garde les nouvelles cases, "Renommer" change son nom, "Supprimer" l'efface (après confirmation).
- [ ] Une application cochée qui ne s'installe que pour le compte qui lance WinForge le dit sous sa ligne : les autres comptes du PC ne l'auront pas.
- [ ] En ligne de commande : `winforge profiles save famille --from office vlc`, puis `winforge profiles save famille git --update`.
- [ ] Et : `winforge profiles rename famille maison`, `winforge profiles delete maison`.
- [ ] `winforge profiles` liste les profils fournis et enregistrés, avec leur origine.

### 10c. Les réglages de Windows

- [ ] En ligne de commande seulement : la fenêtre ne montre et ne change aucun réglage de Windows.
- [ ] `winforge settings` liste les réglages du catalogue, `winforge settings status` montre ce qui est en place pour chacun.
- [ ] `winforge settings apply show-file-extensions` montre la valeur demandée, pose la question, puis met cette valeur en place pour le compte qui lance la commande et aucun autre : la lancer depuis le compte qui doit avoir le réglage.
- [ ] Les valeurs remplacées sont conservées dans un enregistrement, que `winforge settings show <identifiant du plan>` affiche. WinForge n'a pas de commande qui les remet.
- [ ] Un profil peut aussi nommer des réglages. L'installer ne les applique pas : `winforge settings apply --profile <nom>` le fait.

### 11. Sans réseau

- [ ] Suivre [Archive hors ligne](#archive-hors-ligne) : `winforge pack D:\archive <applications>`, puis sur l'autre PC, dans un terminal ouvert avec "Exécuter en tant qu'administrateur", `D:\archive\winforge.exe install --from D:\archive`.
- [ ] Ne pas double-cliquer sur l'exécutable du dossier d'archive : il n'installe rien, affiche la commande `install --from` à taper et se termine avec le code 2. Utiliser `install --from`.
- [ ] C'est tout ou rien : `pack` refuse l'archive entière si une application n'est pas empaquetable.

### 12. Les mises à jour, plus tard

- [ ] Ouvrir Mises à jour dans la liste de gauche.
- [ ] Appuyer sur "Chercher les mises à jour", lire le plan, puis appuyer sur le bouton "Mettre à jour N applications".
- [ ] Un résultat peut être "Mise à jour effectuée", "Version inchangée" ou "Non vérifiée" ([détail](docs/fr/interface.md#5-mises-à-jour)).
- [ ] Une mise à jour interrompue ne se reprend pas depuis la fenêtre : ouvrir Mises à jour et appuyer sur "Chercher les mises à jour", ou utiliser la commande `winforge update` que donne le bandeau. WinForge ne remarque pas que c'est fait : le bandeau revient à chaque lancement tant que vous n'avez pas appuyé sur "Ne plus proposer" (en ligne de commande : `winforge resume --forget`).

## Archive hors ligne

Pour un ordinateur sans réseau, récupérez une fois les installeurs sur un ordinateur qui en
a un :

```powershell
winforge pack D:\archive git steam google-chrome
```

puis emportez le dossier sur l'autre ordinateur, ouvrez-y un terminal avec "Exécuter en tant
qu'administrateur" et lancez `D:\archive\winforge.exe install --from D:\archive`.
Le dossier contient `profile.toml`, une copie de `winforge.exe` et
`artifacts/<id-application>/<fichier>`, avec `artifacts/manifest.json` qui dit ce qu'est
chaque fichier.

- **C'est tout ou rien.** L'archive ne contient que des installeurs d'éditeur, parce qu'un
  gestionnaire de paquets a besoin du réseau. Si une application choisie (ou une dépendance
  requise) n'a pas d'URL d'éditeur que ce programme sait suivre, ou a un installeur qui ne
  peut pas s'exécuter sans fenêtre, `pack` refuse toute l'archive, nomme chaque application
  avec la raison, et n'écrit rien. Aujourd'hui cela couvre 7 des 209 applications. <!-- figure: direct-resolvable-unattended = 7 -->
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

## Codes de sortie

Pour les scripts : la commande `winforge` se termine par l'un de ces codes.

| Code | Sens |
| --- | --- |
| 0 | La commande a fait ce qui était demandé. |
| 1 | La commande a échoué, ou une installation ou un retrait s'est terminé sur un problème. Une autre exécution du même compte déjà en cours donne aussi 1 : une seule exécution à la fois, et la seconde ne fait rien. |
| 2 | La ligne de commande n'a pas été comprise. |
| 3 | Le plan demande l'autorisation administrateur et cette exécution ne l'a pas. |
| 4 | Il reste quelque chose à faire à la main, par exemple une commande de désinstallation à lancer. |
| 5 | On vous a demandé de confirmer et vous ne l'avez pas fait. |
| 6 | Le plan demande un programme que cet ordinateur n'a pas, comme winget. |
| 7 | L'exécution n'a pas tenté tout ce qui lui était demandé : une installation ou une mise à jour qui a laissé un état de reprise contenant du travail, ou un retrait qui a laissé des entrées non tentées. Un second Ctrl+C arrête le processus aussitôt avec ce code. |

Un échec n'est jamais masqué : quand plusieurs cas s'appliquent, 1 l'emporte sur 7, et 7 sur 4.

Un lancement sans commande qui ne trouve aucun profil, ou qui trouve une archive, attend la touche Entrée avant de se fermer seulement quand l'entrée et la sortie sont des terminaux, et jamais avec `--json`. Un lancement qui exécute le profil placé à côté de l'exécutable demande Entrée dès que `--json` est absent, comme avant ; il lit une seule ligne, donc une entrée fermée met fin à l'attente tout de suite. Le verrou d'exécution est libéré avant l'attente.

## Compiler

```powershell
cargo xtask check
```

Cette commande enchaîne le formatage, clippy, les tests, `cargo deny` et la garde
typographique. La CI lance les mêmes étapes avec `cargo xtask ci`, qui échoue quand `cargo deny`
n'est pas installé, là où `check` le saute. La version de la chaîne d'outils est figée dans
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
