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
cette version en écrive un, et "configuration" n'a pas de ligne dans le tableau ci-dessous. Un
fichier écrit par cette version est donc lu par une version ultérieure quand les numéros
ci-dessous l'autorisent, et rien ne promet qu'il le sera.

## Chaque forme numérotée, et ce que son lecteur accepte

Ce tableau couvre les formes qui **portent un numéro de format**. Ce n'est pas tout ce que ce
programme écrit : les deux temporaires à côté d'un reçu, le marqueur de reprise consommée qui
remplace un état de reprise, `run.lock` dans le dossier des reçus et les journaux par application
ne portent aucun numéro et n'ont aucun lecteur, et les chemins des journaux sont gelés comme des
chemins et non comme une forme. Rien d'autre sous `crates/*/src` ne déclare de constante de
format.

Le numéro de format est la première chose lue, avant le corps, pour qu'un fichier venant d'une
version que celle-ci ne comprend pas soit refusé pour son numéro plutôt que pour son contenu :
les lecteurs JSON répondent un refus de format nommant les numéros, et le lecteur TOML répond une
erreur d'analyse qui porte ce refus, pas une plainte sur du TOML invalide.

| Forme | Fichier | Numéro écrit | Ce que le lecteur accepte | Où est le contrôle |
|---|---|---|---|---|
| Reçu | `receipts/<id de plan>.json` | 2 | 2 seulement | `winforge-engine/src/receipts.rs`, `read_receipt` |
| État de reprise | `receipts/<id de plan>.resume.json` | 1 | 1 seulement | `winforge-engine/src/receipts.rs`, `read_resume` |
| Application du catalogue | `<racine du catalogue>/apps/<id>.toml` | 1, et le champ est facultatif | 1 seulement, ou pas de champ du tout ; 0 et tout ce qui dépasse 1 sont refusés | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Profil du catalogue | `<racine du catalogue>/profiles/<nom>.toml`, indexé par le nom que le fichier déclare | 1, et le champ est facultatif | même règle qu'un fichier d'application | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Profil enregistré ou portable | `profile.toml`, dans une archive et dans chaque dossier du magasin de profils enregistrés | 1, et le champ est facultatif | même règle, et ce fichier ne porte pas d'en-tête | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Manifeste d'archive | `artifacts/manifest.json` | 1 | 1 seulement | `winforge-engine/src/archive.rs`, `read_manifest` |
| Sortie lisible par un programme | sortie standard, sous `--json` | 1 pour chaque forme sauf une, 2 pour `removals` | rien dans ce programme ne la relit | `winforge-cli/src/session.rs`, `JsonShape::format` |

Trois choses de ce tableau méritent une seconde lecture.

**Un numéro absent vaut format 1, pour les fichiers TOML seulement.** Une personne qui écrit un
fichier de catalogue ou un profil à la main n'a pas à le marquer, et le programme le marque quand
c'est lui qui écrit. Les fichiers JSON n'ont pas cette indulgence : un reçu, un état de reprise ou
un manifeste sans champ `format` est refusé.

**Le plancher du reçu est 2, pas 1.** Son numéro avait déjà été relevé une fois avant que quoi que
ce soit ne soit publié, donc aucun reçu en format 1 ne peut exister. Toutes les autres formes ont
encore 1 pour plancher.

**La sortie lisible par un programme est la seule forme numérotée que ce programme ne relit
jamais.** Son numéro est pour qui l'analyse, et l'une de ses douze formes a déjà été relevée :
`removals` est passée à 2 quand sa charge utile est devenue un objet au lieu d'une liste tout en
gardant sa clé, pour qu'un lecteur qui contrôle le numéro ne puisse pas lire l'ancienne forme
comme la nouvelle. Ce sont les deux seuls numéros de tout le tableau à avoir jamais bougé, celui
du reçu et celui-là.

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
   version exactement est un point encore ouvert de la liste de gel ; le trancher ainsi ferait
   passer cette moitié aux octets elle aussi. Un profil portable ne porte pas d'en-tête du tout,
   et un test épingle cette absence.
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
