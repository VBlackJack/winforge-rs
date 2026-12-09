# Audit du code du 2026-12-08

[English](../../audits/2026-12-08-full-audit.md)

Instantané a0a0504. Méthode : le code a été lu sur cet instantané, chaque constat a été contesté par une seconde lecture indépendante avant toute modification, chaque correctif a été relu avant la fusion, et la barrière locale `cargo xtask check` (fmt, clippy pedantic avec les avertissements traités comme des erreurs, tests, cargo deny, typographie) était verte avant chaque fusion, parce que GitHub Actions est bloqué par un problème de facturation. La suite comptait 1097 tests au départ, dont 1 ignoré (l'import de l'ancien format, justifié).

## Résumé

- 23 constats : 3 P1, 8 P2, 12 P3.
- Corrigés en tout ou en partie : 11 (A-02, A-03, A-04, A-06, A-07, A-11, A-12, A-16, A-17, A-18, A-23), par les PR #21, #22, #23, #25, #27, #32, #33 et celle qui les consigne. Le lot 1 (A-02 et le re-hachage du téléchargement de A-04) est la PR #27, fusionnée.
- 2026-12-09 : corrigés dans #32/#33/cette PR : A-04 parties b et d, A-11, A-12 partie a, A-23 (identifiant de plan strict à la lecture, qui ferme aussi l'état de reprise falsifié du reste de #25).
- Réfuté : 1 (A-21, décision consignée). A-01 est reporté : son correctif est une donnée du catalogue, mesurée application par application sur la VM.
- En attente du propriétaire : 11 en entier (A-01, A-05, A-08, A-09, A-10, A-13, A-14, A-15, A-19, A-20, A-22), plus le reste de trois points corrigés en partie (A-03, A-04, A-12).
- Fusionné la même nuit, hors liste d'audit : la PR #26, détection des applications du Store (MSIX) par l'API de paquets de Windows. Elle fait passer Bitwarden, Notion et Slack à la détection par paquet, après le faux "absent" mesuré sur la VM ; la détection elle-même n'est pas encore mesurée sur la VM. Sans élévation, un paquet provisionné seulement pour la machine répond "ne sait pas" plutôt qu'"absent". La dépendance `windows` 0.58.0 a été ratifiée par Julien le 2026-12-09.

## Constats

| Id | Priorité | Constat | Statut |
|---|---|---|---|
| A-01 | P1 | Environ 37 entrées ne sont pas par utilisateur mais ne sont détectées que dans le profil utilisateur : une installation élevée peut atterrir dans le profil de l'administrateur | Reporté au propriétaire : le correctif est une mesure par application sur la VM |
| A-02 | P1 | La branche d'installation réinstalle quand la détection est non prise en charge ou échoue à l'exécution | Corrigé par #27 |
| A-03 | P1 | Les programmes lancés par nom nu (msiexec, winget, choco, chaînes de désinstallation) sont cherchés d'abord dans le dossier de l'application | Corrigé par #22 pour msiexec et les commandes publiées à nom nu ; le reste est reporté (chemins absolus connus pour winget et choco, décision de produit) |
| A-04 | P2 | Une exécution élevée consomme des entrées modifiables par l'utilisateur : reçus, catalogue de surcharge, installateurs téléchargés | Re-hachage avant lancement corrigé par #27 ; re-hachage avant chaque nouvelle tentative 1618 (partie b) et avant chaque étape d'amorçage de winget (partie d) corrigés le 2026-12-09 ; reçus et catalogue de surcharge en exécution élevée (partie a, décision du propriétaire) et course jusqu'à la création du processus (partie c, mesure sur la VM) restent ouverts |
| A-05 | P2 | Aucun verrou entre processus : la fenêtre et la ligne de commande, ou deux lignes de commande, peuvent exécuter des plans en même temps | Reporté (refuser ou attendre est un choix de produit) |
| A-06 | P2 | Une commande de désinstallation sans guillemets dont le chemin contient des espaces est coupée au premier espace | Corrigé par #22 |
| A-07 | P2 | L'étape de téléchargement de la fenêtre n'ajoutait jamais les hôtes de téléchargement livrés | Corrigé par #21 |
| A-08 | P2 | Le sondage de détection ne couvre que les sources directes ; une application Squirrel via winget (Discord) peut être signalée mais non détectée | Reporté, soupçonné : à mesurer |
| A-09 | P2 | Seules 4 sources directes sur 21 sont épinglées ; les URL GitHub versionnées et le téléchargement d'amorçage de winget ne le sont pas | Reporté |
| A-10 | P2 | L'identifiant de plan a une résolution d'une seconde et nomme le fichier de reçu : deux plans dans la même seconde s'écrasent | Reporté |
| A-11 | P2 | La fenêtre écrit un reçu à une entrée, puis réécrit le reçu fusionné ; un plantage entre les deux perd des entrées | Corrigé le 2026-12-09 : le moteur écrit lui-même le reçu fusionné |
| A-12 | P3 | Une entrée "déjà présente" compte comme un succès et son reçu le plus récent masque une vraie installation plus ancienne lors de la suppression | Partie a corrigée le 2026-12-09 : la suppression préfère une vraie installation et ignore celle déjà supprimée ; partie b, la formulation des totaux, décision du propriétaire |
| A-13 | P3 | Les installateurs téléchargés et les copies d'archive ne sont jamais supprimés | Reporté (politique de conservation) |
| A-14 | P3 | ALLUSERS=1 est ajouté même pour les entrées par utilisateur (latent) | Reporté |
| A-15 | P3 | La liste d'hôtes autorisés accorde tous les sous-domaines et ignore le port | Reporté |
| A-16 | P3 | Le README plaçait le catalogue de surcharge au mauvais endroit et un commentaire disait que la fenêtre lit la surcharge | Corrigé par #21 (commentaire) et #23 (README) |
| A-17 | P3 | Le README appelait "repli" l'installateur de l'éditeur | Corrigé par #23 |
| A-18 | P3 | Les codes de sortie 0 à 7 n'étaient pas documentés pour les utilisateurs | Corrigé par #23 |
| A-19 | P3 | Un double-clic sur winforge.exe dans le dossier d'archive installe en ligne ; le mode portable pourrait détecter le manifeste de l'archive | Reporté |
| A-20 | P3 | La liste des dépendances en attente dans les notes privées du projet est périmée | Reporté (notes privées, hors dépôt) |
| A-21 | P3 | Du texte anglais du moteur à l'intérieur de phrases traduites | Réfuté (décision consignée) |
| A-22 | P3 | battle-net passe un argument de langue inopérant | Reporté |
| A-23 | P3 | Un identifiant de plan se désérialise depuis n'importe quelle chaîne ; un reçu falsifié pouvait écrire hors de son dossier | Côté écriture corrigé par #25, et un reçu falsifié n'atteint jamais un désinstallateur ; désérialisation stricte corrigée le 2026-12-09 (#32) : l'identifiant est soumis à la règle du nom de fichier à la lecture |

Les lacunes de tests relevées par l'audit étaient A-02, A-07 et A-06 ; chaque correctif est venu avec ses tests.

## Ce qui a été trouvé sain

- Aucun `unsafe` dans nos crates, aucun runtime asynchrone, et aucun vocabulaire trompeur de récupération.
- PowerShell confiné à l'étape de déploiement durcie.
- L'étape de téléchargement et le traitement des archives sont durcis.
- La désinstallation msiexec par code produit est validée, et les désinstallateurs à fenêtre ne sont jamais lancés.
- Un échec de détection n'est jamais transformé en "absent" par le planificateur.
- Les codes de sortie 1641, 3010 et 1618 sont gérés ; les installations s'exécutent l'une après l'autre dans le processus.
- La fenêtre vérifie les empreintes ; la ligne de commande traduit correctement les codes de sortie.
- Parité des traductions : ligne de commande 512/512 clés, fenêtre 395/395 clés.
- `cargo deny` passe.

## Ce qui attend le propriétaire

- [ ] A-01 : mesurer sur la VM les 34 entrées encore détectées seulement dans le profil utilisateur (37 à l'instantané, 3 passées à la détection par paquets avec #26), puis ajouter des candidats ou marquer par utilisateur là où aucun installateur machine n'existe. La portée n'est jamais déduite de la détection dans le code.
- [ ] A-03, reste : chemins absolus connus pour winget et choco.
- [ ] A-04, reste : partie a, reçus et catalogue de surcharge en exécution élevée (décision du propriétaire) ; partie c, la course jusqu'à la création du processus (garder le fichier ouvert doit être mesuré sur la VM).
- [ ] A-05 : un verrou entre processus (refuser ou attendre).
- [ ] A-08 : mesurer Discord via le sondage de détection de winget.
- [ ] A-09 : épingler les URL versionnées.
- [ ] A-10 : résolution de l'identifiant de plan.
- [ ] A-12 partie b : la formulation des totaux (décision du propriétaire).
- [ ] A-13, A-14, A-15 : conservation des téléchargements, ALLUSERS, correspondance des hôtes.
- [ ] A-19 : double-clic sur l'archive portable.
- [ ] A-20 : rafraîchir la liste des dépendances en attente dans les notes privées du projet.
- [ ] A-22 : l'argument de langue de battle-net.
- [ ] Reste de #25 : le chemin de reçu d'un rapport d'exécution devrait devenir optionnel (l'état de reprise falsifié est corrigé, voir A-23).
- [ ] Mesurer sur une machine propre (la VM) que le nouveau résolveur de programmes trouve winget par l'alias WindowsApps (#22).
- [ ] Ratifier la dépendance `windows` 0.58.0 (#26) et mesurer sur la VM la détection élevée de Bitwarden, Notion et Slack.
