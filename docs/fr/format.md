# Le format sur disque

[English](../format.md)

Cette page dit quelle forme a chaque fichier que ce programme écrit, quels numéros chaque
lecteur accepte, et ce qui n'est délibérément pas promis à leur sujet. C'est une référence, pas
un guide de migration : rien ici ne convertit un fichier de l'un de ces formats vers un autre,
et rien n'est prévu avant la v1.0.

## Où en est le gel

Le format **n'est pas encore gelé**. La version à laquelle il gèle est la v1.0, et les
conditions à remplir avant sont la liste intitulée "Before the first release freezes the on-disk
format" dans `docs/roadmap.md`. Cette liste dit combien de ses points restent ouverts ; cette
page ne recopie pas ce compte, parce qu'un compte écrit à deux endroits dérive à l'un des deux.

Une version est publiée : la pré-version `v0.1.0-pre.1`, du 2026-12-09. Ses propres notes disent
que les formats sur disque peuvent changer dans une version ultérieure sans aucune migration, et
qu'aucun chemin de mise à jour n'est promis vers la version suivante. Cet avertissement est dans
le corps de la release publiée, pas seulement dans ce dépôt. Il nomme le profil, les reçus,
l'état de reprise et la configuration ; le manifeste d'archive n'est pas dans sa liste, bien que
cette version en écrive un, et cette version n'écrivait aucun fichier de configuration : les
préférences de la fenêtre, dans le tableau ci-dessous, sont le premier, et sont venues après elle.
Un fichier écrit par cette version est donc lu par une version ultérieure quand les numéros
ci-dessous l'autorisent, et rien ne promet qu'il le sera.

## Chaque forme numérotée, et ce que son lecteur accepte

Ce tableau couvre les formes qui **portent un numéro de format**. Ce n'est pas tout ce que ce
programme écrit : le temporaire à côté de chaque fichier écrit par l'aide durable, soit
un reçu, un état de reprise et un enregistrement de réglages, le marqueur de reprise consommée qui
remplace un état de reprise, `run.lock` dans le dossier des reçus, le temporaire qu'un magasin de
profils écrit quand il remplace un profil, et les journaux par application ne portent aucun numéro
et n'ont aucun lecteur, et les chemins des journaux sont gelés comme des chemins et non comme une
forme. Le temporaire des préférences de la fenêtre est aussi de cette liste. Trois d'entre eux
portent un motif plutôt qu'un nom : celui du magasin de profils est
`profile.toml.<pid>-<millis>.tmp`, construit depuis le processus et l'horloge, celui des
préférences est `preferences.toml.<pid>-<millis>.tmp`, construit de la même façon, et les journaux
portent le plan et l'application. Un motif se gèle, mais pas comme un nom se gèle, et cette page
le dit plutôt que de lister un nom que personne ne peut prévoir.

Toute constante de format déclarée sous `crates/*/src` est nommée dans le tableau ci-dessous, et
c'est une garde qui l'affirme plutôt qu'un lecteur qui le croit :
`crates/winforge-cli/tests/documented_formats.rs` échoue quand une constante est ajoutée au code
sans être nommée sur cette page, et échoue pour son propre compte quand elle n'est pas nommée dans
le miroir anglais. Ce qu'elle contrôle, c'est que le nom apparaisse, pas que la ligne soit juste :
une ligne qui dit une fausseté sur une constante qu'elle nomme est un défaut qu'aucune garde d'ici
n'attrape.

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
des profils répond une erreur d'analyse qui porte ce refus, pas une plainte sur du TOML invalide, et
le lecteur des préférences de la fenêtre répond un refus à part, parce que la fenêtre ne dit pas ce
cas avec les mots d'un fichier abîmé.

| Forme | Fichier | Numéro écrit | Ce que le lecteur accepte | Où est le contrôle |
|---|---|---|---|---|
| Reçu | `receipts/<id de plan>.json` | 2 (`RECEIPT_FORMAT`) | 2 seulement, lu comme `MIN_RECEIPT_FORMAT..=RECEIPT_FORMAT`, tous deux à 2 | `winforge-engine/src/receipts.rs`, `read_receipt` |
| État de reprise | `receipts/<id de plan>.resume.json` | 1 (`RESUME_FORMAT`) | 1 seulement, lu comme `MIN_RESUME_FORMAT..=RESUME_FORMAT`, tous deux à 1 | `winforge-engine/src/receipts.rs`, `read_resume` |
| Application du catalogue | `<racine du catalogue>/apps/<id>.toml` | 1 (`APPLICATION_FORMAT`), et le champ est facultatif | 1 seulement, ou pas de champ du tout ; 0 et tout ce qui dépasse 1 sont refusés | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Profil du catalogue | `<racine du catalogue>/profiles/<nom>.toml`, indexé par le nom que le fichier déclare | 2 (`PROFILE_FORMAT`), et le champ est facultatif | 1 et 2, ou pas de champ du tout ; 0 et tout ce qui dépasse 2 sont refusés | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Profil enregistré ou portable | `profile.toml`, dans une archive et dans chaque dossier du magasin de profils enregistrés | 2 (`PROFILE_FORMAT` encore, la même constante) | les deux mêmes numéros, et ce fichier ne porte pas d'en-tête | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Réglage du catalogue | `<racine du catalogue>/settings/<id>.toml` | 1 (`SETTING_FORMAT`), et le champ est facultatif | même règle qu'un fichier d'application | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Enregistrement des réglages | `settings-records/<id de plan>.json` | 1 (`SETTINGS_RECORD_FORMAT`) | 1 seulement, lu comme `MIN_SETTINGS_RECORD_FORMAT..=SETTINGS_RECORD_FORMAT`, tous deux à 1 | `winforge-engine/src/settings.rs`, `read_settings_record` |
| Préférences de la fenêtre | `%APPDATA%\WinForge\config\preferences.toml` | 1 (`PREFERENCES_FORMAT`), et le champ est facultatif | 1 seulement, ou pas de champ du tout ; 0 et tout ce qui dépasse 1 sont refusés | `winforge-core/src/preferences.rs`, `read_preferences` |
| Manifeste d'archive | `artifacts/manifest.json` | 1 (`MANIFEST_FORMAT`) | 1 seulement, lu comme `MIN_MANIFEST_FORMAT..=MANIFEST_FORMAT`, tous deux à 1 | `winforge-engine/src/archive.rs`, `read_manifest` |
| Sortie lisible par un programme | sortie standard, sous `--json` | 1 pour chaque forme sauf une, 2 pour `removals` | rien dans ce programme ne la relit | `winforge-cli/src/session.rs`, `JsonShape::format` |

Sept choses de ce tableau méritent une seconde lecture.

**Un numéro absent vaut format 1, pour les fichiers TOML seulement.** Une personne qui écrit un
fichier de catalogue ou un profil à la main n'a pas à le marquer, et le programme le marque quand
c'est lui qui écrit. Les fichiers JSON n'ont pas cette indulgence : un reçu, un état de reprise ou
un manifeste sans champ `format` est refusé.

**Le plancher du reçu est 2, pas 1.** Son numéro avait déjà été relevé une fois avant que quoi que
ce soit ne soit publié, donc aucun reçu en format 1 ne peut exister. Toutes les autres formes ont
encore 1 pour plancher.

**La sortie lisible par un programme est la seule forme numérotée que ce programme ne relit
jamais.** Son numéro est pour qui l'analyse, et l'une de ses quatorze formes a déjà été relevée :
`removals` est passée à 2 quand sa charge utile est devenue un objet au lieu d'une liste tout en
gardant sa clé, pour qu'un lecteur qui contrôle le numéro ne puisse pas lire l'ancienne forme
comme la nouvelle. Trois numéros de tout le tableau ont bougé : celui du reçu, celui-là, et celui
du profil.

**Le numéro du profil est passé à 2 parce qu'un profil peut nommer des réglages.** Un profil
écrit par cette version peut porter une liste de réglages, et une version qui ne lit que le
format 1 lirait un tel fichier comme un profil qui n'en nomme aucun : elle installerait les
applications, n'appliquerait rien, et n'en dirait rien. Le numéro transforme ce silence en
refus. Il a été relevé d'un coup plutôt que fichier par fichier, donc tout profil écrit par
cette version est marqué 2 qu'il nomme un réglage ou non. Un numéro qui dépendrait du contenu
a été pesé puis écarté : le jour où il aurait été écrit, rien dans le programme ne savait
produire un profil nommant un réglage, donc la branche qui écrit 2 n'avait aucun test capable
de l'atteindre.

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
ultérieure aurait pu écrire. C'est une condition à remplir, pas une description d'aujourd'hui :
les points encore ouverts de la liste sont les fichiers où elle ne l'est pas. Trois dérogations
tiennent même une fois qu'elle l'est, chacune parce que la lecture littérale de cette phrase
promettrait quelque chose que ce projet ne promet pas.

1. **Les fichiers JSON sont épinglés octet par octet.** Leur formateur est fixe dans sa forme et
   aucun des deux arbres ne porte de flottant.
2. **Les fichiers TOML sont épinglés comme le corps analysé en valeur, et l'en-tête octet par
   octet.** Le crate qui les formate est déclaré en intervalle, et son sérialiseur de document a
   été réécrit plutôt qu'ajusté à l'intérieur de cet intervalle. Promettre la stabilité octet par
   octet de ces fichiers reviendrait à promettre la sortie de quelqu'un d'autre. Épingler cette
   version exactement était un point ouvert de la liste de gel, clos le 2026-12-20 en la laissant
   non épinglée : le crate déclaré n'est pas celui d'où sortent les octets, donc l'épingler ne les
   aurait pas atteints. Faire passer cette moitié aux octets reste possible comme décision de
   format, et demanderait d'épingler le crate qui les écrit. Un profil portable ne porte pas
   d'en-tête du tout, et un test épingle cette absence.
3. **Ce qu'un lecteur fait d'une valeur qu'il ne connaît pas n'est consigné que là où un repli
   existe.** Comptés le 2026-12-06 parmi les enums hors code de test qui dérivent `Deserialize`,
   ceux qui ne portent aucun repli sont plus nombreux que ceux qui en portent un, et le compte
   vit dans la feuille de route. Pour ceux qui n'en ont pas, la réponse d'aujourd'hui est un
   refus, et en écrire une fixture figerait le défaut que les points sur les replis existent pour
   réparer. Le gel n'est pas déclaré tant qu'un de ces types reste sans réponse.

## Ce qui n'est pas promis

- **Aucune migration.** Rien ne convertit un fichier écrit par une version vers la forme qu'une
  autre version attend. Un refus nomme les deux numéros et s'arrête.
- **Aucun chemin de mise à jour par-dessus la pré-version.** La `v0.1.0-pre.1` publiée ne promet
  rien à la version qui la suit, et le dit dans ses propres notes.
- **Aucune mise à jour automatique.** Ce programme ne vérifie pas s'il existe une version plus
  récente de lui-même. La version suivante se télécharge à la main.
- **Pas les octets d'un fichier TOML**, pour la raison de la dérogation 2 ci-dessus.
- **Pas les champs qu'un fichier omet à leur valeur par défaut.** Les champs qu'un fichier de
  catalogue laisse de côté quand ils portent leur valeur par défaut font partie de la forme que
  voit un lecteur, et c'est un point ouvert.
- **Rien sur un fichier que ce programme n'a pas écrit.** L'arborescence laissée par l'ancien
  produit PowerShell est une entrée de `winforge catalog import-legacy`, pas un format que ce
  projet contrôle. Cette commande convertit les fichiers d'un autre produit vers les formes
  ci-dessus ; rien ne convertit l'une de ces formes vers une autre.

## Où est le raisonnement

Chaque décision derrière ce tableau est datée dans `docs/decisions.md`. Ce qui manque encore avant
le gel, point par point, avec ce que chacun coûte, est dans `docs/roadmap.md`.
