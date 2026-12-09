# Audit du code du 2026-12-08

[English](../../audits/2026-12-08-full-audit.md)

Instantané a0a0504. Méthode : le code a été lu sur cet instantané, chaque constat a été contesté par une seconde lecture indépendante avant toute modification, chaque correctif a été relu avant la fusion, et la barrière locale `cargo xtask check` (fmt, clippy pedantic avec les avertissements traités comme des erreurs, tests, cargo deny, typographie) était verte avant chaque fusion, parce que GitHub Actions est bloqué par un problème de facturation. La suite comptait 1097 tests au départ, dont 1 ignoré (l'import de l'ancien format, justifié).

## Résumé

- 23 constats : 3 P1, 8 P2, 12 P3.
- 2026-12-09, après les premiers lots : 15 corrigés en entier (A-01, A-02, A-05, A-06, A-07, A-10, A-11, A-13, A-14, A-16, A-17, A-18, A-19, A-22, A-23), plus A-12, qui est réglé (partie a corrigée, partie b conservée par décision), par les PR #21, #22, #23, #25, #27, #32, #33, #34, #35 (moteur : verrou d'exécution, identifiant de plan avec les millisecondes, téléchargements supprimés, ALLUSERS, battle-net), #36 (catalogue : A-01) et #37 (interfaces : verrou, double-clic sur l'archive, téléchargements supprimés). Le lot 1 (A-02 et le re-hachage du téléchargement de A-04) est la PR #27, fusionnée.
- Corrigés en partie : 2 (A-03, A-04). A-04 partie a est acceptée et documentée (l'exécutable élevé est lui-même dans un dossier modifiable, donc durcir ses entrées ne ferme rien aujourd'hui) ; la partie c, la course jusqu'à la création du processus, reste une mesure sur la VM.
- Mesurés, rien à changer : 2 (A-08, Discord via winget s'installe et est confirmé en 30 s environ sur la VM ; A-15, correspondance par suffixe conservée après avoir mesuré chaque redirection).
- Réfuté : 1 (A-21, décision consignée).
- En attente du propriétaire : 2 en entier (A-09, l'épinglage de l'amorçage est refusé et les deux épingles propres des URL versionnées ont été ajoutées dans #39 et la paire limite est son choix ; A-20, les notes privées et la ratification de `clap`), plus le reste de trois points corrigés en entier ou en partie : les deux identifiants winget morts d'A-01, A-03 et A-04.
- 2026-12-09, plus tard : A-20 est clos (Julien a ratifié `clap`, les notes privées sont rafraîchies), et les deux identifiants winget morts d'A-01 sont retirés par sa décision (#38). En attente du propriétaire en entier : A-09 seul.
- Les 18 décisions du 2026-12-09 ont été contestées le jour même par une relecture indépendante du code : aucune n'a été renversée, 14 tiennent avec un amendement et 4 telles quelles, et toutes restent à valider par Julien (`docs/decisions.md`).
- Les décisions du 2026-12-09 sur ces points ont été arbitrées en l'absence de Julien et sont marquées "Revue, à valider par Julien" dans `docs/decisions.md`.
- Fusionné la même nuit, hors liste d'audit : la PR #26, détection des applications du Store (MSIX) par l'API de paquets de Windows. Elle fait passer Bitwarden, Notion et Slack à la détection par paquet, après le faux "absent" mesuré sur la VM ; la détection elle-même n'est pas encore mesurée sur la VM. Sans élévation, un paquet provisionné seulement pour la machine répond "ne sait pas" plutôt qu'"absent". La dépendance `windows` 0.58.0 a été ratifiée par Julien le 2026-12-09.

## Constats

| Id | Priorité | Constat | Statut |
|---|---|---|---|
| A-01 | P1 | Environ 37 entrées ne sont pas par utilisateur mais ne sont détectées que dans le profil utilisateur : une installation élevée peut atterrir dans le profil de l'administrateur | Corrigé par #36 : les 34 entrées sont réglées une à une (neuf marquées par utilisateur, 23 dotées d'un candidat machine) ; les deux identifiants winget morts restent, leur retrait revient au propriétaire |
| A-02 | P1 | La branche d'installation réinstalle quand la détection est non prise en charge ou échoue à l'exécution | Corrigé par #27 |
| A-03 | P1 | Les programmes lancés par nom nu (msiexec, winget, choco, chaînes de désinstallation) sont cherchés d'abord dans le dossier de l'application | Corrigé par #22 pour msiexec et les commandes publiées à nom nu ; le reste est reporté (chemins absolus connus pour winget et choco, décision de produit) |
| A-04 | P2 | Une exécution élevée consomme des entrées modifiables par l'utilisateur : reçus, catalogue de surcharge, installeurs téléchargés | Re-hachage avant lancement corrigé par #27 ; re-hachage avant chaque nouvelle tentative 1618 (partie b) et avant chaque étape d'amorçage de winget (partie d) corrigés le 2026-12-09 ; partie a (reçus et catalogue de surcharge en exécution élevée) acceptée et documentée le 2026-12-09, parce que l'exécutable élevé est lui-même dans un dossier modifiable ; la course jusqu'à la création du processus (partie c, mesure sur la VM) reste ouverte |
| A-05 | P2 | Aucun verrou entre processus : la fenêtre et la ligne de commande, ou deux lignes de commande, peuvent exécuter des plans en même temps | Corrigé par #35 (le verrou) et #37 (les deux interfaces) : `run.lock` dans le dossier des reçus, une seconde exécution est refusée avec le code 1 |
| A-06 | P2 | Une commande de désinstallation sans guillemets dont le chemin contient des espaces est coupée au premier espace | Corrigé par #22 |
| A-07 | P2 | L'étape de téléchargement de la fenêtre n'ajoutait jamais les hôtes de téléchargement livrés | Corrigé par #21 |
| A-08 | P2 | Le sondage de détection ne couvre que les sources directes ; une application Squirrel via winget (Discord) peut être signalée mais non détectée | Mesuré le 2026-12-09 sur la VM : `winforge install discord` via winget, sans élévation, installé et confirmé (1.0.9272), code 0, 30 s environ ; le détachement de Squirrel n'a causé aucun faux échec |
| A-09 | P2 | Seules 4 sources directes sur 21 sont épinglées ; les URL GitHub versionnées et le téléchargement d'amorçage de winget ne le sont pas | Mesuré le 2026-12-09 : l'épinglage de l'amorçage est refusé (les liens bougent) ; `balena-etcher` et `tabby` pourraient être épinglés, `insomnia` et `ultimaker-cura` n'ont que l'empreinte de GitHub, quatre n'ont aucune valeur indépendante ; aucune épingle ajoutée, en attente du propriétaire. Suite dans #39 : `balena-etcher` et `tabby` sont maintenant épinglés |
| A-10 | P2 | L'identifiant de plan a une résolution d'une seconde et nomme le fichier de reçu : deux plans dans la même seconde s'écrasent | Corrigé par #35 : les identifiants de plan portent les millisecondes (`YYYYMMDDTHHMMSSmmmZ`) |
| A-11 | P2 | La fenêtre écrit un reçu à une entrée, puis réécrit le reçu fusionné ; un plantage entre les deux perd des entrées | Corrigé le 2026-12-09 : le moteur écrit lui-même le reçu fusionné |
| A-12 | P3 | Une entrée "déjà présente" compte comme un succès et son reçu le plus récent masque une vraie installation plus ancienne lors de la suppression | Partie a corrigée le 2026-12-09 : la suppression préfère une vraie installation et ignore celle déjà supprimée ; partie b, la formulation des totaux : "déjà présente" reste un succès, décidé le 2026-12-09 (les deux interfaces disent déjà "déjà installé") |
| A-13 | P3 | Les installeurs téléchargés et les copies d'archive ne sont jamais supprimés | Corrigé par #35 et #37 : les téléchargements sont supprimés après une exécution sans échec ni redémarrage en attente, conservés sinon |
| A-14 | P3 | ALLUSERS=1 est ajouté même pour les entrées par utilisateur (latent) | Corrigé par #35 : `ALLUSERS=1` n'est ajouté que si l'application n'est pas par utilisateur |
| A-15 | P3 | La liste d'hôtes autorisés accorde tous les sous-domaines et ignore le port | Conservé, mesuré le 2026-12-09 : chaque redirection utilise le port 443 et les miroirs de SourceForge demandent la correspondance par suffixe |
| A-16 | P3 | Le README plaçait le catalogue de surcharge au mauvais endroit et un commentaire disait que la fenêtre lit la surcharge | Corrigé par #21 (commentaire) et #23 (README) |
| A-17 | P3 | Le README appelait "repli" l'installeur de l'éditeur | Corrigé par #23 |
| A-18 | P3 | Les codes de sortie 0 à 7 n'étaient pas documentés pour les utilisateurs | Corrigé par #23 |
| A-19 | P3 | Un double-clic sur winforge.exe dans le dossier d'archive installe en ligne ; le mode portable pourrait détecter le manifeste de l'archive | Corrigé par #37 : un lancement sans commande à côté d'un manifeste d'archive n'installe rien, affiche la commande `install --from` et se termine avec le code 2 |
| A-20 | P3 | La liste des dépendances en attente dans les notes privées du projet est périmée | En attente du propriétaire (notes privées, hors dépôt) ; ratifier `clap` est son acte. Clos le 2026-12-09 : notes rafraîchies, `clap` ratifié par Julien |
| A-21 | P3 | Du texte anglais du moteur à l'intérieur de phrases traduites | Réfuté (décision consignée) |
| A-22 | P3 | battle-net passe un argument de langue inopérant | Corrigé par #35 : `--locale=frFR` retiré de `battle-net` |
| A-23 | P3 | Un identifiant de plan se désérialise depuis n'importe quelle chaîne ; un reçu falsifié pouvait écrire hors de son dossier | Côté écriture corrigé par #25, et un reçu falsifié n'atteint jamais un désinstalleur ; désérialisation stricte corrigée le 2026-12-09 (#32) : l'identifiant est soumis à la règle du nom de fichier à la lecture |

Les lacunes de tests relevées par l'audit étaient A-02, A-07 et A-06 ; chaque correctif est venu avec ses tests.

## Ce qui a été trouvé sain

- Aucun `unsafe` dans nos crates, aucun runtime asynchrone, et aucun vocabulaire trompeur de récupération.
- PowerShell confiné à l'étape de déploiement durcie.
- L'étape de téléchargement et le traitement des archives sont durcis.
- La désinstallation msiexec par code produit est validée, et les désinstalleurs à fenêtre ne sont jamais lancés.
- Un échec de détection n'est jamais transformé en "absent" par le planificateur.
- Les codes de sortie 1641, 3010 et 1618 sont gérés ; les installations s'exécutent l'une après l'autre dans le processus.
- La fenêtre vérifie les empreintes ; la ligne de commande traduit correctement les codes de sortie.
- Parité des traductions : ligne de commande 512/512 clés, fenêtre 395/395 clés.
- `cargo deny` passe.

## Ce qui attend le propriétaire

- [x] A-01, reste : les deux identifiants winget morts (Codeium.Windsurf et Perplexity.Perplexity) : retirer les entrées ou les garder, à lui de trancher. Tranché le 2026-12-09 : les deux entrées sont retirées (docs/decisions.md, "Perplexity and Windsurf leave the catalog").
- [ ] A-03, reste : chemins absolus connus pour winget et choco.
- [ ] A-04, reste : partie c, la course jusqu'à la création du processus (garder le fichier ouvert doit être mesuré sur la VM).
- [ ] A-09 : (les épingles de `balena-etcher` et `tabby` sont dans le catalogue depuis #39), décider pour `insomnia` et `ultimaker-cura` (limite), et décider de l'exception Authenticode pour l'amorçage.
- [x] A-20 : rafraîchir la liste des dépendances en attente dans les notes privées du projet, et ratifier la dépendance `clap`. Fait le 2026-12-09 : Julien a ratifié `clap` (docs/decisions.md, "Julien ratifies clap").
- [ ] Relire les décisions du 2026-12-09 marquées "Revue, à valider par Julien".
- [ ] Reste de #25 : le chemin de reçu d'un rapport d'exécution devrait devenir optionnel (l'état de reprise falsifié est corrigé, voir A-23).
- [ ] Mesurer sur une machine propre (la VM) que le nouveau résolveur de programmes trouve winget par l'alias WindowsApps (#22).
- [ ] Ratifier la dépendance `windows` 0.58.0 (#26) et mesurer sur la VM la détection élevée de Bitwarden, Notion et Slack.
