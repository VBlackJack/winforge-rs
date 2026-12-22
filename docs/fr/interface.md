# L'interface graphique

[English](../interface.md)

Les gens à qui ce produit s'adresse ne tapent pas de commandes. Ils ont un ordinateur neuf,
ou qu'ils viennent de réinstaller, et ils veulent retrouver leurs applications. Tout ce qui
suit en découle.

L'interface est construite avec `iced`, comme l'autre projet Rust de cet auteur, donc les
conventions sont partagées. C'est une fenêtre, pas un assistant.

## Le seul geste qui doit fonctionner

On remet à quelqu'un un dossier contenant `winforge-gui.exe`, `winforge.exe` et `profile.toml`.
Il double-clique sur `winforge-gui.exe`. Il voit ce qui va être installé, appuie sur un bouton,
et regarde faire.

Donc : quand un `profile.toml` se trouve à côté de l'exécutable, la fenêtre s'ouvre **sur le
plan**, avec cette sélection déjà chargée et un seul bouton principal. Choisir les
applications est un autre point d'entrée, pas une étape du chemin.

Un `profile.toml` inutilisable n'est pas chargé à moitié. Il est refusé par un bandeau qui dit
pourquoi : il ne peut pas être lu, il nomme deux fois la même chose, il hérite d'un profil qui n'existe pas, il ne coche ni
application ni réglage,
ou il coche une application que le catalogue n'a pas (que la personne ne pourrait pas
décocher, faute de ligne, et qui ferait échouer tous les plans). La même règle vaut pour les
profils enregistrés, qui restent alors dans le sélecteur, grisés, avec la raison.

## Six endroits, dans une liste à gauche

La liste montre Applications, Mises à jour, Plan, Progression, Résultat et Préférences, dans cet
ordre. Une entrée qui n'a encore rien à montrer, ou qui ne peut pas s'ouvrir pendant une exécution,
est grisée, et une phrase sous la liste le dit. La liste marque l'endroit affiché d'une coche devant
son nom, sans jamais changer le nom. Chaque bouton dit une seule chose par son aspect : le violet
plein est l'action de la page, une teinte pâle bordée de violet est le choix en vigueur parmi
plusieurs, et le rouge détruit quelque chose.
Il y a au plus un bouton violet à la fois dans la fenêtre. C'est celui de la page, quand elle en a
un. L'offre de reprendre une exécution interrompue, au-dessus de la page, ne le prend que là où ce
bouton ne peut encore rien faire : sur Applications tant que rien n'est coché, et sur un plan où il
n'y a rien à exécuter. Un formulaire qui enregistre ou renomme un profil le prend tant qu'il est
ouvert.

### 1. Applications

- Un champ de recherche, qui a le focus à l'ouverture de la fenêtre.
- Les catégories sur le côté, prises dans le catalogue, jamais une liste figée dans le code.
  Chacune est une pastille aussi large que la colonne et haute de deux lignes, quel que soit son
  nom, si bien que choisir ne déplace rien. La catégorie courante porte la coche devant son nom.
- Quand la page manque de place, sous 700 pixels de large ou 480 de haut une fois le zoom compté
  (dès 110 % dans la plus petite fenêtre, dès 140 % dans celle qui s'ouvre), elle prend une autre
  forme. Les profils, les catégories et le message éventuel au-dessus de la page passent dans la
  liste et défilent avec elle ; la recherche reste au-dessus, et le compte avec "Voir le plan"
  en dessous, toujours visibles. Les catégories sont derrière un seul bouton qui nomme celle en
  vigueur, "Catégorie : Toutes (209)" : il les ouvre sous lui, et en choisir une les referme. La
  liste des endroits est plus étroite, sur toutes les pages. Rien ne change dans une page qui a la
  place.
- Taper dans la recherche montre la liste depuis son premier résultat.
- Une ligne par application : le nom, une description d'une ligne, la version installée
  quand elle est là, une case à cocher. Une application déjà présente sur l'ordinateur est
  montrée comme telle plutôt que masquée, parce que la masquer fait changer la liste sous
  les yeux de quelqu'un qui réinstalle.
- Un sélecteur de profil en haut : les profils livrés, ceux de l'utilisateur, et "Aucun (tout
  décocher)". Il remplit les cases ; il ne les verrouille pas. Un profil livré montre un nom et
  une description traduits (en français "Geek / Dev / IA" pour `personnel`, "Geek / Dev / AI" en anglais) ; son identifiant
  ne change pas. Le profil en vigueur porte la coche devant son nom, la même que dessinent les
  cases à cocher. La coche est sur le profil choisi, jamais sur un autre qui cocherait les mêmes
  applications, et elle disparaît dès qu'une case diffère de ce profil. "Aucun" la porte quand
  rien n'est coché et qu'aucun profil n'est choisi.
- Une application qui ne peut pas être installée sur cet ordinateur est grisée, avec la
  raison écrite dessous. Elle n'est jamais absente en silence.
- Le compte de ce qui est coché est toujours visible, à côté du bouton qui mène au plan.
- Sous le sélecteur, une fois un profil choisi, les boutons qui le modifient. Un profil enregistré
  propose "Mettre à jour le profil" (actif quand les cases diffèrent du profil), "Enregistrer sous",
  "Renommer" et "Supprimer", qui demande d'abord confirmation, Annuler ayant le focus. Dans cette
  question, Supprimer est dessiné en rouge et aucun bouton n'est le violet : elle existe parce que
  la suppression ne se défait pas. Un profil fourni n'est jamais modifié : il ne propose que
  "Enregistrer sous", avec `<nom>-2` suggéré, et dit pourquoi. Un profil posé à côté de l'exécutable
  ne propose que "Enregistrer sous". Une copie que WinForge démarre pour exécuter un plan approuvé
  ne propose aucune modification, ni l'enregistrement sur Résultat, qu'elle ait obtenu ou non
  l'autorisation administrateur, parce qu'elle peut tourner sous un autre compte dont les Documents
  ne sont pas ceux de la personne. Quand un formulaire ou la question de suppression se ferme,
  confirmé ou annulé, et après "Mettre à jour le profil", le focus va au champ de recherche, où un
  second appui sur Entrée ou sur Échap ne fait rien perdre.
- "Mettre à jour le profil" écrit les cases dans le fichier et rien d'autre. Les profils dont
  il hérite restent, un ordre d'installation qu'il déclare pour une application reste, et une
  case qui diffère de ce que donnent ses parents est écrite sur une ligne à elle. Une case qui
  concorde avec eux n'est pas écrite, de sorte qu'une modification ultérieure du parent atteint
  toujours le profil. "Enregistrer sous" et l'enregistrement sur la page Résultat font
  l'inverse à dessein : ils créent un profil neuf à partir de ce qui est coché, c'est-à-dire un
  instantané plat et sans parent. Il ne contient que des applications : les réglages Windows du
  profil de départ ne sont pas copiés, et la fenêtre ne le dit pas.
  `winforge profiles save <nouveau nom> --from <nom>` les garde.
- Un nom de profil contient des lettres minuscules, des chiffres, des traits d'union et des
  points ; il ne peut être ni le nom d'un profil fourni, ni un nom de périphérique Windows comme
  `con` ou `nul`. Un refus est écrit à côté du champ.
- Un profil enregistré inutilisable (illisible, citant une application que le catalogue n'a
  plus, ne cochant ni application ni réglage) reste dans le sélecteur, grisé, avec sa raison, et
  peut être supprimé.
- Un profil coche des réglages Windows aussi bien que des applications, et un profil qui ne
  coche que des réglages est un profil utilisable : il est proposé dans le sélecteur, listé
  sans problème, et n'affiche aucune application cochée. Les réglages qu'il nomme ne peuvent
  pas encore être vus ni modifiés ici, et s'appliquent par
  `winforge settings apply --profile <nom>`. "Mettre à jour le profil" et "Enregistrer sous"
  exigent toujours au moins une application cochée, et le disent, de sorte qu'un tel profil est
  proposé et conservé mais n'est pas réenregistré d'ici. "Renommer" et "Supprimer" n'en exigent
  aucune. Cochez une application et "Mettre à jour le profil" écrit cette case et laisse les
  réglages tels que le fichier les porte, puisque rien dans la fenêtre ne sait en modifier un.
- Les profils enregistrés vivent dans un dossier `WinForge` des Documents du compte, un dossier
  chacun contenant un `profile.toml`, au même endroit que celui que lit `winforge profiles`. Une
  mise à jour refuse d'écrire sur un fichier modifié depuis que la fenêtre l'a lu.
- Une application cochée qui ne s'installe que pour le compte qui lance WinForge le dit sous sa
  ligne, comme le plan.

### 2. Plan

L'écran qui rend ce produit digne de confiance. Il montre, avant que quoi que ce soit ne
s'exécute :

- ce qui va être installé, dans l'ordre où cela se produira, avec la source choisie pour
  chaque élément ;
- ce qui a été ajouté parce qu'autre chose en a besoin, et ce qui en a besoin ;
- **ce qui va être sauté et pourquoi**, dans la même liste, pas en note de bas de page :
  déjà présent, pas de source, installation silencieuse impossible, détection impossible
  sur cet ordinateur ;
- si l'exécution va demander l'autorisation administrateur, une fois, avant de commencer.

Un bouton principal. Un seul retour.

### 3. Progression

- Une ligne par application avec son propre état : en attente, téléchargement avec les
  octets et une barre, installation, vérification, terminé, échec.
- Les téléchargements et les installations sont des étapes différentes et se présentent
  différemment : plusieurs lignes téléchargent en même temps, exactement une installe à la
  fois. L'interface ne doit pas suggérer le contraire, sinon quelqu'un qui regarde une
  installation à la fois croira que tout est bloqué.
- Une barre d'ensemble et une phrase simple : "4 applications terminées sur 17".
- Un volet de journal, replié, qui peut s'ouvrir sans rien arrêter. Il s'ouvre sur sa ligne la
  plus récente et suit l'exécution. Le faire défiler en arrière arrête ce suivi, et revenir à sa
  fin le reprend.
- La ligne en cours de traitement est rendue visible quand l'exécution y arrive.
- "Arrêter après l'installation en cours" ("Arrêter après la mise à jour en cours" pour des mises à
  jour) laisse finir l'installeur en cours, plutôt que de le tuer en pleine écriture.
- Fermer la fenêtre pendant une exécution fait la même chose que ce bouton et enregistre aussi ce
  qui reste comme une exécution interrompue, pour pouvoir la reprendre ; la fenêtre se ferme ensuite
  d'elle-même quand l'exécution est terminée. Pendant l'attente, la fenêtre dit qu'elle se ferme
  quand l'étape en cours se termine (téléchargements ou installation en cours). Une seconde
  fermeture quitte tout de suite et n'écrit rien pour ce qui restait. Une installation en cours à
  ce moment peut encore se terminer, et aucun reçu ne dit que WinForge l'a faite : `winforge
  uninstall` refusera donc de la retirer. Une fenêtre sans exécution en cours se ferme tout de
  suite. Les téléchargements ne sont pas interrompus : une fermeture pendant les téléchargements
  les attend. Une exécution reprise puis fermée en route remplace son ancien état par ce qui
  reste, et fermée deux fois elle garde l'état dont elle vient.
- Une seule exécution à la fois par compte. Quand une autre exécution de ce compte tient le
  verrou (l'autre fenêtre, ou la ligne de commande), l'exécution ne démarre pas : la page
  Résultat dit "Une autre exécution de WinForge est en cours pour ce compte", et rien n'a été
  téléchargé, lancé ni écrit.
- Quand un installeur déclenche un redémarrage, l'exécution s'arrête et le dit clairement,
  avec le nombre d'applications qui restent. Rien ne démarre tout seul après le redémarrage : la
  page demande de relancer WinForge pour reprendre ce qui reste. Après une exécution de mises à
  jour, elle demande de relancer WinForge, d'ouvrir Mises à jour et d'appuyer sur "Chercher les
  mises à jour".
- Une fenêtre ouverte sur un profil portable regarde aussi une exécution interrompue
  enregistrée. Le plan reste celui du profil. Quand l'exécution d'installation enregistrée
  ne laisse que des applications que le profil sélectionne, l'exécution de ce plan la
  reprend à son terme, sans bannière ni bouton de plus. Quand elle laisse autre chose, ou
  qu'il s'agit d'une exécution de mise à jour, la bannière habituelle s'affiche au-dessus
  du plan sans le bloquer. La copie lancée par le passage en administrateur ne regarde pas
  les exécutions enregistrées ; la perte possible de la marque "reprise" pendant ce passage
  subsiste.
- La bannière d'une exécution enregistrée a un bouton pour dire que l'on n'en veut plus, "Ne plus
  proposer". Il met le fichier de côté, renommé et non supprimé, et jette les installeurs
  téléchargés pour elle. Une autre exécution enregistrée, s'il y en a une, est proposée au prochain
  lancement et non tout de suite au même endroit, où un second appui la mettrait de côté aussi.
  Pendant qu'une autre exécution de WinForge est en cours, le bouton ne change rien et le dit.

### 4. Résultat

- Installées, déjà présentes, en échec et non installées, chacune avec sa raison quand il y en a
  une, lue dans le reçu et, pour ce que le plan a laissé de côté ou que l'exécution n'a pas atteint,
  dans le plan et dans l'exécution. Après une exécution de mises à jour, les groupes sont "Mises à
  jour", "Non vérifiées", "En échec" et "Laissées de côté par l'exécution".
- Une bannière quand un redémarrage est en attente.
- Après une exécution d'installations, "Enregistrer cette sélection comme profil", qui écrit un
  `profile.toml` que l'utilisateur peut transmettre, dans un dossier nommé d'après l'instant à la
  milliseconde ; un enregistrement n'écrase jamais un dossier existant. Une exécution de mises à
  jour n'a pas de sélection à enregistrer, et n'a pas ce bouton.
- "Afficher le dossier", qui ouvre le dossier où se trouvent le reçu et les journaux des
  installeurs, et non le reçu lui-même. Le bouton n'est pas là quand aucun reçu n'a été écrit.

### 5. Mises à jour

- Un seul bouton, "Chercher les mises à jour". Il demande une fois à winget, pour tout le
  catalogue et non pour ce qui est coché, quelles applications ont une version plus récente, et
  ouvre le plan avec la réponse. C'est la question que pose `winforge status --updates` quand
  aucune application n'est nommée.
- Le plan est celui des installations, avec les mots d'une mise à jour : "Mettre à jour N
  applications", "N à mettre à jour, M laissées de côté", et à côté de chaque ligne le
  changement que winget liste ("De la version 1.0 à la version 2.0"). Les mots du plan, de la
  progression et du journal sont choisis par le genre du plan, et une mise à jour ne dit jamais
  qu'elle installe.
- Le plan dit ce qu'il ne peut pas savoir. Chaque mise à jour amène l'application à la version
  que winget propose au lancement de l'exécution, qui peut être plus récente que celle listée :
  aucune version ne fait donc partie de ce qui a été approuvé. WinForge ne sait pas remettre
  la version précédente. Le résultat est lu dans l'application ensuite et peut être Mise à jour
  effectuée, Version inchangée, version plus ancienne, introuvable ensuite ou Non vérifiée :
  aucun texte ne dit Mise à jour effectuée avant cette lecture.
- Les applications qui ne sont pas trouvées sur cet ordinateur, ou qui ne sont pas prévues pour
  ce type d'ordinateur, tiennent en une seule ligne de compte. Un désaccord (winget liste
  l'application comme installée avec une version plus récente et la détection ne la trouve pas)
  et une détection qui ne peut pas conclure gardent leur propre ligne, parce qu'elles disent
  quelque chose.
- Un contrôle qui n'a pas pu être fait dit "Non vérifié" et ce qui a échoué. Il ne dit jamais
  que rien n'est périmé. Un contrôle jamais demandé, parce qu'aucune application du catalogue
  n'a de source winget, le dit. Dans les deux cas le bouton est désactivé.
- Pendant une recherche, "Chercher les mises à jour" est désactivé, et la page dit qu'elle peut
  durer une minute ou plus.
- Ouvrir le plan depuis la liste de gauche garde un plan de mises à jour. Il a pour titre "Plan de
  mise à jour" et, quand la personne a coché des applications, dit qu'elles n'en font pas partie.
  Le bouton des applications demande ce qui est coché, c'est-à-dire une installation, et le
  remplace. Un plan de mises à jour est consommé par son exécution : rouvrir le plan ensuite ne
  propose pas une seconde fois les mêmes mises à jour, et le contrôle se redemande depuis cet endroit.
- Limites, pour l'instant. La fenêtre refuse toujours de continuer une exécution de mises à jour
  enregistrée : elle dit comment mettre à jour ce qui reste, et aucune exécution de mises à jour ne
  marque jamais comme faite celle qui est enregistrée, donc sa bannière revient tant que l'on
  n'appuie pas sur "Ne plus proposer". Il n'y a ni
  liste de ce qui est installé à côté de ce qui a une version plus récente, ni moyen d'exécuter
  ce qu'une copie élevée a laissé de côté, et un paquet que winget épingle n'est pas proposé.

### 6. Préférences

- La dernière entrée de la liste. Comme Applications, elle s'ouvre toujours, y compris pendant une
  exécution.
- Le thème, Dracula ou clair, appliqué tout de suite à la fenêtre. La page s'ouvre avec le focus
  sur le thème en vigueur : un second appui sur Entrée ne change donc rien à l'écran et
  enregistre ce thème.
- La langue : celle de Windows, l'anglais ou le français. Elle s'applique à la prochaine ouverture
  de WinForge, et la page le dit dans une phrase. Rien ne change de langue dans la fenêtre ouverte.
- Les choix sont gardés dans `%APPDATA%\WinForge\config\preferences.toml`, décrit dans
  `docs/fr/format.md`. Le fichier est écrit quand quelqu'un choisit, jamais à l'ouverture.
- Un fichier illisible, abîmé ou écrit par une version plus récente est laissé exactement tel
  quel : la fenêtre s'ouvre avec les valeurs par défaut, la page dit pourquoi, et aucun choix
  n'est enregistré par-dessus. Un choix qui n'a pas pu être enregistré le dit sous les choix
  auxquels il appartient. Le thème dure alors jusqu'à la fermeture de la fenêtre ; la langue
  n'aurait aucun effet, donc sa coche ne bouge pas.
- La copie que WinForge démarre avec l'autorisation administrateur montre la page avec tous les
  choix désactivés et une phrase qui dit pourquoi. Elle peut tourner sous un autre compte : elle
  ne lit ni n'écrit donc le fichier de ce compte. La fenêtre qui la démarre lui remet la langue et
  le thème qu'elle affiche, sur la ligne de commande, pris dans un ensemble fermé de valeurs.
- Limites, pour l'instant. Le thème ne suit pas le mode clair ou sombre de Windows. La ligne de
  commande ne lit pas ce fichier : elle a `--language`, pour une commande à la fois.

## Autorisation administrateur

Une seule demande, au début de l'exécution, quand le plan en a besoin. Jamais une par
application. L'exécutable lui-même tourne avec le compte qui l'a lancé, donc les écrans en
lecture seule fonctionnent pour quelqu'un qui n'a aucun compte administrateur.

Une opération qui n'a pas besoin d'élévation **n'est pas exécutée par la copie élevée** : un
`winget upgrade` élevé d'une application installée dans le profil de l'utilisateur peut poser
une seconde copie pour toute la machine, et un installeur qui lance l'application ensuite la
laisse tourner avec l'élévation. La copie élevée démarrée par la relance (celle qui a reçu un
profil et une empreinte approuvée) laisse ces opérations de côté, dit lesquelles sur la page du
plan puis à la fin ("Laissée pour une exécution sans l'autorisation administrateur"), et exécute
les autres. La fenêtre qui demande l'élévation prévient d'abord, sur sa propre page du plan
("Sera laissée pour une exécution sans l'autorisation administrateur"), avant de se relancer.
Deux sortes d'opérations sont laissées de côté : la mise à jour d'une application installée pour
un seul compte, et l'installation d'une application qui ne s'installe que pour un seul compte
(`per_user = true`). Les deux sont faites pour s'exécuter depuis ce compte, sans l'autorisation
administrateur. Toute autre installation vaut pour tous les utilisateurs de l'ordinateur
(décision du 2026-12-08), et une ligne du plan pour un installeur proposé seulement au niveau
utilisateur dit qu'il ne touche que le compte qui exécute WinForge. La clé est le
`requires_elevation` de l'opération, que le plan met à faux pour une installation avec
`per_user = true` et pour la mise à jour d'une application détectée seulement dans le profil de
l'utilisateur. L'empreinte est vérifiée sur le plan entier que la personne a approuvé, avant que
quoi que ce soit soit laissé de côté. Une fenêtre que la personne a elle-même lancée avec
l'élévation n'a pas reçu ces arguments et exécute tout, comme avant. Il n'y a pas encore de
geste pour exécuter ce qui a été laissé de côté : relancer WinForge normalement, la cocher de
nouveau et l'installer, ou pour une mise à jour appuyer de nouveau sur "Chercher les mises à
jour".

Une copie reste une copie quand la sélection qu'elle a reçue est inutilisable. Elle s'ouvre alors
sur les applications et dit pourquoi, que rien n'a été installé ni mis à jour, et qu'il faut
relancer WinForge. Si on s'en sert quand même, elle laisse de côté les mêmes opérations et ne
modifie aucun profil.

Quand la fenêtre ne peut pas s'afficher du tout, ou qu'une erreur dont elle ne peut pas se remettre
y met fin, une boîte de message de Windows le dit, avec ce qui a été signalé et le dossier des
fichiers de diagnostic. La copie démarrée avec l'autorisation administrateur le dit aussi : la
fenêtre qui l'a démarrée est alors déjà fermée. Une exécution en cours continue tant que cette boîte
est ouverte, et OK met fin au programme. Un plantage dans un pilote graphique, ou un processus arrêté
par Windows, ne laisse aucune boîte.

Quand la fenêtre n'est pas élevée et que le plan en a besoin, appuyer sur le bouton remet la
sélection à une copie élevée du programme, qui s'ouvre, reconstruit le plan et **lance
l'exécution d'elle-même** quand ce plan est celui qui a été approuvé : la personne n'appuie
qu'une fois. "Celui qui a été approuvé" se vérifie par une empreinte du plan, passée sur la
ligne de commande, qu'un processus sans élévation ne peut plus modifier après la demande. Quand
le plan reconstruit diffère, la copie reste sur le plan, ne lance rien et le dit, pour qu'on le
relise. Une copie qui n'a pas obtenu l'élévation ignore l'empreinte et ne redemande jamais
l'invite d'elle-même.

Un plan de mises à jour suit le même chemin avec deux différences. Le profil remis à la copie
contient les identifiants des opérations du plan et rien d'autre : ni ce qui est coché, ni le
catalogue. Et la ligne de commande porte `--update` à côté de `--start <empreinte>`, pour que la
copie redemande à winget ces applications et construise un plan de mises à jour. L'option n'est
suivie qu'avec un profil, une empreinte et l'élévation. Une copie qui l'aurait perdue
construirait le plan d'installation des mêmes identifiants, dont l'empreinte est une autre, donc
elle ne lance rien et dit que le plan a changé.

**Avant cette invite, la fenêtre vérifie les outils dont le plan a besoin.** Quand on appuie sur
le bouton, la fenêtre demande, hors de son propre fil, si chaque outil que le plan utilise
(winget, pour les sources winget et Store) est présent pour le compte de la personne : la
réponse peut prendre quelques secondes, et le bouton ne peut pas être pressé deux fois
entre-temps. Un outil absent ne lance aucune exécution et n'affiche aucune invite : un bandeau
sur la page du plan nomme l'outil, les applications qui en ont besoin et, pour winget, la
commande à taper dans un terminal ouvert en tant qu'administrateur, depuis le dossier qui
contient `winforge.exe` : `winforge install --install-winget` suivi des identifiants des
applications du plan, car la commande n'installe rien sans eux. La copie élevée fait la même
vérification avant de se lancer d'elle-même, et affiche le même bandeau à la place. Quand winget
est absent, le bandeau propose aussi un bouton qui ouvre la page officielle de winget chez
Microsoft dans le navigateur par défaut ; la ligne de commande reste l'alternative. Pour un plan de
mises à jour, le bandeau a ce bouton et ne nomme aucune commande. Une recherche de mises à jour qui
ne trouve pas winget propose la même page, avec "Ouvrir la page de winget" sous le plan vide. La
fenêtre ne télécharge ni n'installe winget elle-même, et ses lignes ne changent pas.

## Accessibilité

Le produit remplacé avait été testé avec des lecteurs d'écran et le résultat avait été
publié. Ce document disait d'abord que cette barre ne baisse pas parce que la boîte à outils
a changé. Elle a baissé, et la suite de cette section est ce qui a été mesuré plutôt que ce
qui était prévu. Ce qui était demandé, c'étaient ces quatre points ensemble :

- Chaque contrôle atteignable et actionnable au clavier, dans un ordre sensé, avec un anneau
  de focus visible.
- Chaque ligne et chaque état avec un nom accessible qui dit ce qu'un utilisateur voyant
  voit, y compris la raison pour laquelle une application est indisponible.
- Rien transmis par la couleur seule ; un échec est un mot, pas un point rouge.
- Le texte suit le réglage de taille du système.

Le premier et le troisième ont été construits. Le deuxième n'est pas possible du tout dans
cette boîte à outils, et le quatrième n'est pas fait.

**Mesuré le 2026-12-03, et pire que ce que ce document supposait d'abord.** Il n'y a aucune
occurrence de `accesskit` dans les sources d'`iced` 0.14, ni dans le graphe de dépendances
de ce projet. `iced` ne publie aucun arbre d'accessibilité, donc **un lecteur d'écran ne lit
rien à l'intérieur de cette fenêtre**. C'est un rectangle opaque.

Ce qui a été fait à ce sujet, et ce que cela vaut :

- Chaque état est un mot, jamais une couleur seule, et chaque raison pour laquelle une
  application est indisponible est du texte visible plutôt qu'une simple infobulle.
  Quelqu'un qui lit l'écran a toute la vérité.
- Le pilotage au clavier a été construit à la main, parce que dans `iced` 0.14 seul un champ
  de saisie participe au focus : un anneau de focus, Tab et Maj+Tab, les flèches qui font
  défiler une ligne jusqu'à la rendre visible, Espace et Entrée pour activer, Ctrl+F pour
  chercher. Le sélecteur de profil est une rangée de boutons plutôt qu'une liste déroulante, pour
  la même raison. Échap quitte le plan pour Applications, ou pour Mises à jour quand c'est un plan
  de mises à jour. Sur Applications, il ferme le formulaire ou la question ouverte, ou va à la
  recherche. Sur les autres pages, il ne fait rien.
- Les flèches, Page précédente, Page suivante, Origine et Fin font avancer la lecture d'une longue
  page quand le contrôle qui a le focus ne s'en sert pas. Sur Applications, les flèches passent
  seulement d'une ligne à la suivante. Le journal d'une exécution, une fois ouvert, prend le focus
  avec Tab, et se lit alors avec les mêmes touches.
- Le plan met le focus sur le retour et non sur le bouton qui lance l'exécution : un second appui
  sur Entrée ne lance donc rien. Espace ou Entrée maintenu enfoncé n'appuie qu'une fois.
- Un contrôle qui prend le focus avec Tab, avec Maj+Tab, avec les flèches ou à l'ouverture d'une
  page est rendu visible, avec ce qui est écrit dessous, dans la liste qui le contient : les
  applications, les catégories, les préférences et les endroits à gauche, qui défilent comme le
  reste. Un zoom fait de même quand le contrôle n'est pas loin de l'écran. Redimensionner la
  fenêtre, non, et ce qui est hors d'une liste n'est pas déplacé.
- Quand Applications change de forme avec un zoom, le focus reste sur la recherche, sur une
  application, sur un endroit et sur "Voir le plan". Les profils, les catégories et les boutons
  d'un message ne sont pas à la même place dans les deux formes et le perdent : il va alors à la
  recherche, ou au champ ou à l'Annuler du formulaire ouvert. Il en va de même pour un zoom fait
  alors que rien n'avait le focus. Tab parcourt les mêmes contrôles dans le même ordre dans les
  deux formes, à deux choses près : un seul bouton tient lieu des catégories, et les boutons d'un
  message viennent après la recherche, et non avant.
- Cela rend la fenêtre utilisable sans souris. Cela ne la rend pas utilisable sans la vue.

**Décidé le 2026-12-03 : ceci est livré, et c'est dit clairement.** Le chemin accessible est
la ligne de commande, qu'un lecteur d'écran traite nativement. La limite a sa place dans le
README et dans les notes de version, là où une personne concernée la lit avant de
télécharger, et pas dans un journal des modifications ; elle est dans les deux README
aujourd'hui. L'autre voie, une fenêtre sur une boîte à outils dotée d'un vrai arbre
d'accessibilité, a été chiffrée en semaines et rejetée pour cette version. Elle peut être
reconsidérée ; attendre `iced` ne peut pas l'être, parce que le support amont est demandé
depuis des années sans rien de livré et sans date.

Cette décision met sur la ligne de commande une charge qu'elle ne portait pas avant : **tout
ce que la fenêtre sait faire, `winforge` doit savoir le faire**, sinon le chemin accessible
est un produit plus petit au lieu d'un produit différent. C'est désormais une obligation de
test, pas une phrase. La première chose qu'elle a attrapée : la fenêtre liste les profils
livrés et permet d'en choisir un, et la ligne de commande ne savait recevoir qu'un chemin de
fichier.
La modification des profils suit la même règle : `winforge profiles save`,
`profiles save --update`, `profiles rename` et `profiles delete` font ce que font les boutons de
la fenêtre, sur le même dossier.

Une page de la fenêtre n'a pas de commande équivalente : les Préférences choisissent l'aspect et
la langue de la fenêtre, et ne veulent rien dire sans elle. La langue d'une commande est son option
`--language`.

Également mesuré et pas encore traité : la fenêtre propose deux thèmes, Dracula et clair, tous
deux mesurés par les tests de contraste, mais il n'y a pas de mode à contraste élevé, et le texte
ne suit pas la taille de texte du système (Ctrl+plus et Ctrl+moins zooment, Ctrl+0 revient à
100 %).

## Affichage sur un ordinateur sans pilote graphique

Un Windows fraîchement installé tourne sur le Microsoft Basic Display Adapter jusqu'à
l'arrivée d'un pilote du constructeur. C'est exactement l'ordinateur auquel ce produit
s'adresse, et les backends matériels du moteur de rendu peuvent y échouer.

Le moteur de rendu logiciel doit être activé dans le jeu de fonctionnalités et la fenêtre
doit s'être ouverte sur une telle machine avant que ce point soit tenu pour fait. Décidé le
2026-12-09 : la barrière est une machine virtuelle jetable sans outils invité (Microsoft Basic
Display Adapter, rendu logiciel WARP), lancée deux fois, une fois avec le moteur de rendu par
défaut et une fois avec `ICED_BACKEND=tiny-skia`. Le projet a déjà l'outillage pour en créer
une. Un vrai PC sans pilote est un complément au mieux : il apporte ce qu'une machine
virtuelle ne prouve pas (vrais modes d'affichage du micrologiciel, DPI de la dalle, vitesse de
WARP sur un processeur faible, pilote du constructeur à moitié installé). Mesuré le 2026-12-09 sur
une machine virtuelle VMware dont la carte graphique était désactivée et dont les outils invité
étaient restés installés, donc pas exactement la barrière telle qu'elle est écrite : la fenêtre
s'est ouverte, s'est dessinée et a répondu aux clics et à la frappe, une fois avec le moteur de
rendu par défaut et une fois avec `ICED_BACKEND=tiny-skia`. Non prouvé : la carte que le moteur par
défaut a choisie, et ce qu'apporte un vrai PC.

## Ce qui n'est délibérément pas dans l'interface

- Pas de compte, pas de connexion, pas de télémétrie.
- Pas de fenêtre modale qui bloque une exécution en cours.
- Pas de progression qui mente : une barre ne bouge que sur une quantité mesurée. Là où rien
  ne peut être mesuré, l'interface dit en mots ce qu'elle est en train de faire.
- Aucune affirmation qu'une chose a été installée avant que la détection l'ait confirmé.
- Pas de retrait. Il se fait en ligne de commande, par `winforge uninstall`, qui liste ce qu'il va
  retirer et demande. Quand il ne passe pas par un gestionnaire de paquets, il nomme l'entrée Windows
  et vérifie que Windows publie encore le moyen de retrait enregistré. Quand cette entrée a disparu et
  que Windows Installer a un seul autre produit de la même famille, ce que laisse une mise à jour
  majeure, il nomme celui-là avec sa version, et dit que rien ne montre qu'il a remplacé le premier.
  Une application inscrite pour un seul compte se retire depuis un terminal ouvert sans
  l'autorisation administrateur, et une application inscrite pour l'ordinateur depuis un terminal
  ouvert avec elle.
