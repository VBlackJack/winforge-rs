# Le format sur disque

[English](../format.md)

Cette page dit quelle forme a chaque fichier que ce programme écrit, quels numéros chaque
lecteur accepte, et ce qui n'est délibérément pas promis à leur sujet. C'est une référence, pas
un guide de migration : rien ici ne convertit un fichier de l'un de ces formats vers un autre,
et rien n'est prévu avant la v1.0.

## Où en est le gel

Le format **n'est pas encore gelé** : il gèle le jour où la v1.0 est publiée. Les conditions à
remplir avant sont la liste intitulée "Before the first release freezes the on-disk format" dans
`docs/roadmap.md`. Cette liste dit combien de ses points restent ouverts ; cette page ne recopie
pas ce compte, parce qu'un compte écrit à deux endroits dérive à l'un des deux.

Deux versions sont publiées, toutes deux des pré-versions : `v0.1.0-pre.1`, du 2026-12-09, et
`v0.1.0-pre.2`, du 2026-12-23. Aucune des deux ne promet quoi que ce soit sur ces formats : ils
peuvent changer dans une version ultérieure sans aucune migration, et aucun chemin de mise à jour
n'est promis vers la version suivante. Les notes de `v0.1.0-pre.1` le disent dans le corps de la
release publiée, pas seulement dans ce dépôt. Elles nomment le profil, les reçus, l'état de reprise
et la configuration ; le manifeste d'archive n'est pas dans leur liste, bien que cette version en
écrive un, et cette version n'écrivait aucun fichier de configuration : les préférences de la
fenêtre, dans le tableau ci-dessous, sont le premier, et `v0.1.0-pre.2` est la première version
publiée qui les écrit. Un fichier écrit par une version publiée est donc lu par une version
ultérieure quand les numéros ci-dessous l'autorisent, et rien ne promet qu'il le sera. Dans l'autre
sens, `v0.1.0-pre.1` ne lit que les profils au format 1, donc elle refuse un profil marqué 2.

## Chaque forme numérotée, et ce que son lecteur accepte

Ce tableau couvre les formes qui **portent un numéro de format**. Ce n'est pas tout ce que ce
programme écrit : le temporaire à côté de chaque fichier écrit par l'aide durable, soit
un reçu, un état de reprise et un enregistrement de réglages, le marqueur de reprise consommée qui
remplace un état de reprise ou le met de côté, `run.lock` dans le dossier des reçus, le temporaire qu'un magasin de
profils écrit quand il remplace un profil, et les journaux par application ne portent aucun numéro
et n'ont aucun lecteur, et les chemins des journaux sont gelés comme des chemins et non comme une
forme. Le temporaire des préférences de la fenêtre est aussi de cette liste, comme le temporaire
d'un manifeste d'archive (`artifacts/manifest.json.tmp`), le fichier `.part` dans lequel un
téléchargement est écrit, et les fichiers de diagnostic de la fenêtre et de la ligne de commande,
sous `logs` dans le dossier de données de l'utilisateur, au plus un par processus. Plusieurs d'entre
eux portent un motif plutôt qu'un nom : un fichier de diagnostic est
`<interface>-<horodatage UTC>-<pid>.log`, un fichier `.part` prend le nom du fichier téléchargé,
celui du magasin de profils est `profile.toml.<pid>-<millis>.tmp`, construit depuis le processus et
l'horloge, celui des préférences est `preferences.toml.<pid>-<millis>.tmp`, construit de la même
façon, et les journaux par application portent le plan et l'application. Un motif se gèle, mais pas
comme un nom se gèle, et cette page le dit plutôt que de lister un nom que personne ne peut prévoir.

Toute constante de format déclarée sous `crates/*/src` est nommée sur cette page, et c'est une garde
qui l'affirme plutôt qu'un lecteur qui le croit : `crates/winforge-cli/tests/documented_formats.rs`
échoue quand une constante est ajoutée au code sans être nommée sur cette page, et échoue pour son
propre compte quand elle n'est pas nommée dans le miroir anglais. Ce qu'elle contrôle, c'est que le
nom apparaisse, pas que la ligne soit juste : une ligne qui dit une fausseté sur une constante
qu'elle nomme est un défaut qu'aucune garde d'ici n'attrape.

Cette garde a été écrite le 2026-12-15 parce que cette page était fausse depuis un jour sans que
rien ne s'en aperçoive. Le travail sur les réglages avait livré trois constantes et deux formes
sans aucune ligne, pendant que la phrase qui se trouvait ici affirmait qu'aucune autre constante
n'existait. La page était en réalité plus loin encore du vrai : elle n'avait jamais nommé aucune
des onze constantes, donc la garde a échoué sur les onze à sa première exécution, et les nommer
fait partie de ce qui l'a réparée. Une phrase de la forme de celle qui se trouvait ici n'est vraie
que le jour où quelqu'un l'écrit.

Le numéro de format est la première chose lue, avant le corps, pour qu'un fichier venant d'une
version que celle-ci ne comprend pas soit refusé pour son numéro plutôt que pour son contenu :
les lecteurs JSON répondent un refus de format nommant les numéros, le lecteur TOML du catalogue et
des profils aussi, et le lecteur des préférences de la fenêtre répond un refus à part, parce que la
fenêtre ne dit pas ce cas avec les mots d'un fichier abîmé.

| Forme | Fichier | Numéro écrit | Ce que le lecteur accepte | Où est le contrôle |
|---|---|---|---|---|
| Reçu | `receipts/<id de plan>.json` | 2 (`RECEIPT_FORMAT`) | 2 seulement, lu comme `MIN_RECEIPT_FORMAT..=RECEIPT_FORMAT`, tous deux à 2 | `winforge-engine/src/receipts.rs`, `read_receipt` |
| État de reprise | `receipts/<id de plan>.resume.json` | 1 (`RESUME_FORMAT`) | 1 seulement, lu comme `MIN_RESUME_FORMAT..=RESUME_FORMAT`, tous deux à 1 | `winforge-engine/src/receipts.rs`, `read_resume` |
| Application du catalogue | `<racine du catalogue>/apps/<id>.toml` | 1 (`APPLICATION_FORMAT`), et le champ est facultatif | 1 seulement, ou pas de champ du tout ; 0 et tout ce qui dépasse 1 sont refusés | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Profil du catalogue | `<racine du catalogue>/profiles/<nom>.toml`, indexé par le nom que le fichier déclare | 2 (`PROFILE_FORMAT`), et le champ est facultatif | 1 et 2, ou pas de champ du tout ; 0 et tout ce qui dépasse 2 sont refusés | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Profil enregistré ou portable | `profile.toml`, à côté de l'exécutable, dans une archive et dans chaque dossier du magasin de profils enregistrés ; `save-profile` l'écrit dans le fichier qu'on lui donne, ou sous le nom `profile.toml` dans le dossier qu'on lui donne | 2 (`PROFILE_FORMAT` encore, la même constante) | les deux mêmes numéros, et ce fichier ne porte pas d'en-tête | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Réglage du catalogue | `<racine du catalogue>/settings/<id>.toml` | 1 (`SETTING_FORMAT`), et le champ est facultatif | même règle qu'un fichier d'application | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Enregistrement des réglages | `settings-records/<id de plan>.json` | 1 (`SETTINGS_RECORD_FORMAT`) | 1 seulement, lu comme `MIN_SETTINGS_RECORD_FORMAT..=SETTINGS_RECORD_FORMAT`, tous deux à 1 | `winforge-engine/src/settings.rs`, `read_settings_record` |
| Préférences de la fenêtre | `%APPDATA%\WinForge\config\preferences.toml` | 1 (`PREFERENCES_FORMAT`), et le champ est facultatif | 1 seulement, ou pas de champ du tout ; 0 et tout ce qui dépasse 1 sont refusés | `winforge-core/src/preferences.rs`, `read_preferences` |
| Manifeste d'archive | `artifacts/manifest.json` | 1 (`MANIFEST_FORMAT`) | 1 seulement, lu comme `MIN_MANIFEST_FORMAT..=MANIFEST_FORMAT`, tous deux à 1 | `winforge-engine/src/archive.rs`, `read_manifest` |
| Sortie lisible par un programme | sortie standard, sous `--json` | 1 pour chaque forme sauf une, 2 pour `removals` | rien dans ce programme ne la relit | `winforge-cli/src/session.rs`, `JsonShape::format` |

Voici ce qui mérite une seconde lecture.

**Un numéro absent vaut format 1 (`OLDEST_FILE_FORMAT`), pour les fichiers TOML seulement.** Une personne qui écrit un
fichier de catalogue ou un profil à la main n'a pas à le marquer, et le programme le marque quand
c'est lui qui crée ou met à jour le fichier. Les fichiers JSON n'ont pas cette indulgence : un reçu,
un état de reprise ou un manifeste sans champ `format` est refusé.

**Le plancher du reçu est 2, pas 1.** Son numéro avait déjà été relevé une fois avant que quoi que
ce soit ne soit publié, donc aucun reçu en format 1 ne peut exister. Toutes les autres formes ont
encore 1 pour plancher.

**La sortie lisible par un programme est la seule forme numérotée que ce programme ne relit
jamais.** Son numéro est pour qui l'analyse, et l'une de ses quinze formes a déjà été relevée :
`removals` est passée à 2 quand sa charge utile est devenue un objet au lieu d'une liste tout en
gardant sa clé, pour qu'un lecteur qui contrôle le numéro ne puisse pas lire l'ancienne forme
comme la nouvelle. Trois numéros de tout le tableau ont bougé : celui du reçu, celui-là, et celui
du profil.

**Le numéro du profil est passé à 2 parce qu'un profil peut nommer des réglages.** Un profil
écrit par cette version peut porter une liste de réglages, et une version qui ne lit que le
format 1 lirait un tel fichier comme un profil qui n'en nomme aucun : elle installerait les
applications, n'appliquerait rien, et n'en dirait rien. Le numéro transforme ce silence en
refus. Il a été relevé d'un coup plutôt que fichier par fichier, donc tout profil créé ou mis à jour
par cette version est marqué 2 qu'il nomme un réglage ou non. Un renommage est l'exception : il
garde le numéro que le fichier avait, ou son absence. Un numéro qui dépendrait du contenu a été pesé
puis écarté pour ce changement : le jour où il aurait été écrit, rien dans le programme ne savait
produire un profil nommant un réglage, donc la branche qui écrit 2 n'avait aucun test capable de
l'atteindre. C'est la règle pour une valeur nouvelle, plus bas.

**Ce que promet un numéro, tranché le 2026-12-16.** Il promet qu'un lecteur qui connaît le
numéro n'obtiendra pas une mauvaise réponse : ni une valeur fausse, ni le silence sur une chose
qu'on lui a demandé de traiter. Il ne promet pas l'inventaire des clés. Une forme qui gagne un
champ qu'un lecteur du numéro précédent ignore sans dommage garde donc son numéro, tandis
qu'une clé renommée, retypée, retirée ou dont le sens change le relève, tout comme un champ
qu'un lecteur plus ancien aurait dû traiter, ce qui est la raison du passage du numéro du
profil. Pour la sortie lisible par un programme, cela met une obligation sur le lecteur, et
elle est écrite ici parce que rien d'autre ne l'énonce : **un lecteur de `--json` doit ignorer
les clés qu'il ne connaît pas.** Le numéro lui dit ce que veulent dire les clés qu'il
reconnaît, et rien du tout sur la présence des autres.

**Une valeur que le lecteur ne connaît pas, tranché le 2026-12-22.** Dix-sept des listes fermées
qu'un fichier peut contenir (ce qu'une entrée a fait, comment une application se retire, quelle vue
du registre, quelle sorte de source) n'ont aucun repli : un lecteur refuse le fichier entier quand
il y rencontre une valeur inconnue, parce que la plupart commandent une action, et qu'une action
choisie sur une supposition est pire qu'un refus. Pour que ce refus nomme le format plutôt qu'un
détail d'analyse, une version qui ajoute une valeur à une telle liste écrit le numéro supérieur,
**et seulement dans un fichier qui contient la valeur nouvelle**. Tout autre fichier garde le numéro
que les versions plus anciennes lisent, et une réécriture ne baisse jamais un numéro. Une liste qui
a un repli se lit quoi qu'elle contienne, et une valeur nouvelle n'y relève rien.
`crates/winforge-core/tests/frozen_variants.rs` tient les dix-sept avec les numéros dont elles
dépendent, et échoue quand l'une d'elles change. Ce refus a un coût, qui est connu : une version qui
ne peut pas lire le reçu le plus récent d'une application le dit sur une ligne à part, puis
travaille depuis le plus récent qu'elle sait lire.

**Ce que promet `--json`.** Une commande qui se termine bien imprime exactement un document, dans
une enveloppe de deux clés : `format`, et une clé qui nomme le contenu. `profiles rename` et
`profiles delete` n'en impriment aucun aujourd'hui. `install` et `update` répondent `run`, ou `plan`
quand rien n'a été exécuté, et `resume` répond `run`, `plan` ou `states` selon ce qu'il a trouvé,
donc un script regarde quelle clé est là. Une troisième clé, `unreadable`, nomme les fichiers du
dossier des reçus qui n'ont pas pu être lus, pour les commandes dont la réponse porte sur ce
dossier. Chaque élément porte un `path` et une `cause`, dont le `kind` est `io`, `json`,
`receipt_format`, `resume_format` ou `other`. Une cause `io` porte aussi `io_kind` : `not_found`,
`permission_denied`, `in_use` quand un autre programme tient le fichier, `invalid_data` quand ce
n'est pas du texte, ou `other`. Un `detail`, quand une cause en porte un, est un message à afficher
et non une valeur sur laquelle un script peut décider. Un reçu, un état de reprise, un
enregistrement de réglages et un manifeste portent leur propre `format` à l'intérieur de
l'enveloppe : celui-là est le numéro du fichier, et les deux bougent séparément. **Une clé connue
peut porter une valeur que le lecteur ne connaît pas**, et aucun numéro ne le dit : un script la
traite comme inconnue, ce qui pour l'issue d'une opération ne veut dire ni réussite ni échec.

**Un reçu consigne ce que le registre a montré d'une installation.** Un enregistrement de
désinstallation porte la clé où l'inscription a été lue (`registry_key`), la vue du registre où elle
se trouve (`registry_view`), et `registration` : `already_there` quand le balayage fait avant
l'installation la listait ; `appeared` quand ce balayage ne la listait pas, que le second la listait,
et que le premier avait listé au moins une inscription dans chaque emplacement du registre où
le second en a listé ; `not_known` sinon, ce qui est aussi le sens d'une clé absente ou d'une valeur
inconnue. C'est ce que deux balayages ont vu, jamais une affirmation sur l'auteur de l'inscription.
Depuis le 2026-12-22, un retrait par code produit ou par commande silencieuse lit les trois : il ne
se lance que si Windows liste encore, à cette clé et dans cette vue, une inscription qui publie le
moyen enregistré, et avec `--yes` seulement si `registration` vaut `appeared`. La seule exception
est au paragraphe suivant, et elle demande toujours à quelqu'un. Pour un reçu écrit avant ces clés,
toute inscription de la portée enregistrée qui publie le moyen enregistré convient (une exécution en
administrateur n'accepte que celles de l'ordinateur), et `--yes` ne retire jamais l'application. Un
retrait par un gestionnaire de paquets ne lit aucune des trois. Cet ajout n'a pas relevé le numéro,
parce qu'une version qui ne connaît pas ces clés les ignore sans dommage.

**Un reçu consigne la famille d'un produit Windows Installer.** Les versions successives d'un même
produit partagent un code de mise à niveau, alors qu'une version majeure prend un nouveau code
produit. Quand le retrait passe par un code produit, et que Windows listait ce produit comme le seul
de sa famille après l'installation, `upgrade_code` porte le code partagé. Il est absent quand les
familles n'ont pas toutes pu être lues. Un retrait ne le lit que si l'inscription enregistrée est
introuvable. Il propose alors le seul autre produit de cette famille, si Windows le liste et s'il y
est seul, à quelqu'un qui voit son nom et sa version. `--yes` ne le retire jamais. Sans cette clé
rien n'est proposé, et c'est le cas de tout reçu écrit avant elle. Le numéro n'a pas été relevé non
plus : une version qui ne la connaît pas ne propose jamais l'autre produit. La `v0.1.0-pre.1` retire
par le code produit enregistré sans regarder d'abord le registre, et signale un échec quand Windows
Installer refuse.

**Un reçu garde ce que cette version ne connaît pas, et un profil non.** Marquer une application
comme retirée réécrit son reçu. Un reçu qui porte une clé ou une valeur inconnue de cette version
est réécrit avec elle, et seule la date du retrait change ; les clés sortent alors par ordre
alphabétique. La seule exception est une valeur imbriquée plus profondément que l'analyseur ne sait
tenir, ou un nombre qu'il ne sait pas tenir : le retrait est quand même consigné, et ce qui est
inconnu est perdu. La première pré-version, `v0.1.0-pre.1`, perd tout cela. Un profil enregistré que
l'on met à jour ou que l'on renomme est écrit à partir de ce que cette version connaît, donc une clé
ajoutée par une version ultérieure est perdue. Cette perte est acceptée : une clé qui compte pour
une version plus ancienne aurait relevé le numéro, et le fichier aurait été refusé plutôt que
réécrit.

**Un profil nomme une seule fois chaque application, chaque réglage et chaque parent.** Celui qui en
nomme un deux fois est refusé, avec une phrase qui dit lequel : le lecteur gardait auparavant la
dernière ligne sans un mot. Une application du catalogue qui demande une version minimale d'une
dépendance (`min_version`) est refusée aussi, parce que rien ne la vérifie, et qu'une version qui
l'ignorerait installerait en silence contre la demande.

**Les préférences de la fenêtre conservent ce que ce programme ne connaît pas.** Le fichier porte
`theme` (`dracula` ou `light`) et `language` (`en` ou `fr`), chacun facultatif : un thème absent
vaut Dracula, et une langue absente vaut la langue de Windows, ce qui est aussi la façon dont ce
choix s'enregistre. Une clé que cette version ne connaît pas, à n'importe quelle profondeur, est
conservée quand le fichier est réécrit. Une valeur inconnue pour une clé connue compte comme
absente, et reste dans le fichier jusqu'à ce que quelqu'un en choisisse une autre. Un fichier qui
ne peut pas être lu ou analysé, ou dont le numéro dépasse 1, n'est jamais réécrit. Ce qu'une
réécriture perd, ce sont les commentaires et l'ordre des clés, parce que le fichier est analysé en
valeur et réécrit depuis elle, et un lien portant ce nom est remplacé par un fichier. Deux fenêtres
qui enregistrent dans les mêmes millisecondes peuvent perdre l'un des deux choix, et un processus
tué avant le renommage laisse son temporaire derrière lui : rien ne le lit et rien ne le supprime.
Un fichier marqué en lecture seule est laissé tel quel, et la page dit que le choix n'a pas été
enregistré.

**Un enregistrement de réglages porte le nom d'un reçu et n'en est pas un.** Les deux s'appellent
`<id de plan>.json`, et ce sont les dossiers qui les distinguent : un enregistrement vit dans
`settings-records` et un reçu dans `receipts`. Les dossiers sont séparés exprès et non par goût.
Le recenseur de reçus garde tout fichier de son dossier dont l'extension est `json` et dont le nom
ne finit pas par `.resume.json`, donc un enregistrement de réglages déposé là serait lu comme un
reçu corrompu. Qui lit ces fichiers à la main doit lire le dossier, pas le nom du fichier.

Le mot est celui que le programme emploie lui-même en français, "enregistrement" : ses deux textes
français nommaient le même fichier de deux façons, et c'est le document qui a cédé.

## Ce que "ce qu'il écrit" veut dire

Le gel exige des fixtures hors du code qui épinglent, pour chaque fichier que ce programme
analyse et chaque fichier qu'il écrit : ce qu'il écrit à partir d'une valeur fixée, les noms de
fichiers et de dossiers dont il dépend, et ce que son lecteur fait d'un fichier qu'une version
ultérieure aurait pu écrire. C'est une condition de la v1.0. Les derniers points encore ouverts de
la liste ont été réglés le 2026-12-22, les uns par une réparation, les autres en écrivant comme une
propriété ce que le programme faisait déjà. Trois dérogations tiennent même une fois cette condition
remplie, chacune parce que la lecture littérale de cette exigence promettrait quelque chose que ce
projet ne promet pas.

1. **Les fichiers JSON sont épinglés octet par octet.** Leur formateur est fixe dans sa forme et
   aucun des deux arbres ne porte de flottant. Un cas est laissé de côté : un reçu d'une version
   ultérieure que celle-ci réécrit, dont les clés sortent par ordre alphabétique.
2. **Les fichiers TOML sont épinglés comme le corps analysé en valeur, et l'en-tête octet par
   octet.** Le crate qui les formate est déclaré en intervalle, et son sérialiseur de document a
   été réécrit plutôt qu'ajusté à l'intérieur de cet intervalle. Promettre la stabilité octet par
   octet de ces fichiers reviendrait à promettre la sortie de quelqu'un d'autre. Épingler cette
   version exactement était un point ouvert de la liste de gel, clos le 2026-12-20 en la laissant
   non épinglée : le crate déclaré n'est pas celui d'où sortent les octets, donc l'épingler ne les
   aurait pas atteints. Faire passer cette moitié aux octets reste possible comme décision de
   format, et demanderait d'épingler le crate qui les écrit. Un profil portable ne porte pas
   d'en-tête du tout, et un test épingle cette absence.
3. **Ce qu'un lecteur fait d'une valeur qu'il ne connaît pas est consigné par des fixtures là où un
   repli existe, et par une seule table là où il n'y en a pas.** Jusqu'au 2026-12-22 le refus était
   une question ouverte, et une fixture l'aurait figé par accident. C'est maintenant la réponse, et
   `crates/winforge-core/tests/frozen_variants.rs` la tient pour tous ces types à la fois.

## Ce qui n'est pas promis

- **Aucune migration.** Rien ne convertit un fichier écrit par une version vers la forme qu'une
  autre version attend. Un refus nomme les deux numéros et s'arrête.
- **Aucun chemin de mise à jour par-dessus les pré-versions.** Une pré-version ne promet rien à la
  version qui la suit. La `v0.1.0-pre.1` le dit dans ses propres notes.
- **Aucune mise à jour automatique.** Ce programme ne vérifie pas s'il existe une version plus
  récente de lui-même. La version suivante se télécharge à la main.
- **Pas les octets d'un fichier TOML**, pour la raison de la dérogation 2 ci-dessus.
- **Pas quels champs un fichier omet à leur valeur par défaut.** Ce qui est promis est le sens d'une
  clé absente : sa valeur par défaut documentée, qui ne change jamais sous le même numéro. Que le
  programme laisse la clé de côté ou écrive cette valeur ne l'est pas.
- **Pas une forme plus large des chaînes.** Un identifiant de plan est fait de lettres ASCII, de
  chiffres, de `-` et de `_`. L'identifiant d'une application, d'une catégorie ou d'un réglage et le
  nom d'un profil font au plus 64 octets de lettres ASCII minuscules, de chiffres, de `-` et de
  `.`, sans séparateur au début ni à la fin. Une priorité va de 1 à 1000, une empreinte est en
  SHA-256 et sa clé le dit, et les dates et horodatages ont la forme que ce programme écrit
  aujourd'hui. Une version qui élargit l'une d'elles relève le numéro des fichiers qui la portent.
- **Rien sur un fichier que ce programme n'a pas écrit.** L'arborescence laissée par l'ancien
  produit PowerShell est une entrée de `winforge catalog import-legacy`, pas un format que ce
  projet contrôle. Cette commande convertit les fichiers d'un autre produit vers les formes
  ci-dessus ; rien ne convertit l'une de ces formes vers une autre.

## Où est le raisonnement

Chaque décision derrière ce tableau est datée dans `docs/decisions.md`. Ce qu'il fallait régler
avant le gel, point par point, avec la façon dont chacun a été clos, est dans `docs/roadmap.md`.
