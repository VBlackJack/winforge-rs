# Copyright 2026 Julien Bombled
# Licensed under the Apache License, Version 2.0. See LICENSE.
#
# Chaque phrase affichée par la ligne de commande winforge. Les clés suivent la forme
# <zone>-<objet>-<détail> : un identifiant Fluent ne peut pas contenir de point, le tiret
# remplace donc celui de la convention du workspace.
#
# Les causes que rapporte le coeur (pourquoi la détection ne peut pas s'exécuter, pourquoi un
# installeur ne peut pas être silencieux) sont typées, et chacune a un message plus bas. Ce
# qui arrive encore en texte libre (ce qu'un installeur a affiché, le détail d'un échec, un
# message du système) est inséré tel quel, dans une variable à part.

## Ligne de commande : ce que dit --help

cli-about = Installer, vérifier et retirer des applications Windows à partir d'un catalogue. Sans commande, un fichier profile.toml placé à côté de ce programme est proposé à l'installation.
# clap écrit lui-même les deux-points après ces trois titres. Le français veut une espace avant
# les deux-points : Fluent retire l'espace finale d'une valeur, donc elle est écrite comme un
# élément { " " } qui, lui, est conservé.
cli-heading-usage = Utilisation :
cli-heading-commands = Commandes{ " " }
cli-heading-options = Options{ " " }
cli-heading-arguments = Arguments{ " " }

cli-arg-help = Affiche cette aide.
cli-arg-version = Affiche la version.
cli-arg-language = La langue des messages : en ou fr. Par défaut : la langue de Windows.
cli-arg-json = Affiche les résultats en JSON, pour les scripts.
cli-arg-quiet = Affiche moins de texte pendant le travail.
cli-arg-catalog = Un dossier d'entrées de catalogue qui complète et remplace celles qui sont livrées.

cli-command-list = Liste les applications du catalogue.
cli-command-search = Cherche des applications par nom, description ou étiquette.
cli-command-status = Indique si des applications sont installées.
cli-command-profiles = Liste les profils : ceux qui sont fournis, ceux du dossier de catalogue et ceux que vous avez enregistrés, avec leur origine et le nombre d'applications qu'ils sélectionnent. Les sous-commandes save, rename et delete gèrent les profils enregistrés.
cli-command-save-profile = Écrit une sélection dans un fichier de profil : le fichier qui se place à côté de ce programme pour qu'un double clic l'installe. La sélection se construit comme pour "plan" et "install".
cli-command-plan =Montre ce qu'une installation ferait, et ce qu'elle ne ferait pas, sans rien faire.
cli-command-install = Installe des applications, après avoir montré le plan et demandé confirmation.
cli-command-update = Met à jour des applications avec winget, après avoir montré le plan et demandé confirmation. Ce programme ne peut pas remettre la version précédente.
cli-command-resume = Reprend ce qu'un redémarrage a interrompu : montre le plan de ce qui reste, demande, puis l'installe.
cli-command-receipts = Montre ce que les installations passées ont fait.
cli-command-receipts-list = Liste les reçus.
cli-command-receipts-show = Montre un reçu.
cli-command-uninstall = Retire des applications installées par WinForge.
cli-command-settings = Liste, vérifie et applique des réglages de Windows. Sans sous-commande, les liste.
cli-command-settings-list = Liste les réglages du catalogue. Le registre n'est pas lu.
cli-command-settings-status = Liste les réglages et montre ce qui est en place pour chacun.
cli-command-settings-apply = Applique des réglages au compte qui exécute ce programme, après avoir montré ce qui va changer et demandé confirmation. Les valeurs remplacées sont conservées dans un enregistrement.
cli-command-settings-show = Affiche l'enregistrement d'une exécution de réglages.
cli-command-catalog = Vérifie ou convertit le catalogue.
cli-command-catalog-validate = Charge le catalogue et indique ce que ce programme ne sait pas en faire.
cli-command-catalog-import-legacy = Convertit le catalogue du produit remplacé.

cli-arg-list-category = Seulement cette catégorie.
cli-arg-list-installed = Seulement ce qui est installé.
cli-arg-list-available = Seulement ce qui n'est pas installé et pourrait l'être.
cli-arg-search-text = Les mots à chercher.
cli-arg-status-apps = Les applications à vérifier. Par défaut : toutes.
cli-arg-status-updates = Demande aussi à winget pour quelles applications il propose une version plus récente. Cela prend environ vingt secondes.
cli-arg-profile = Un nom de profil fourni (voir "winforge profiles") ou un fichier de profil dont prendre la sélection. Une valeur avec une barre oblique ou inverse, finissant par .toml, ou nommant un fichier existant est un fichier.
cli-arg-selection-apps = Des applications à ajouter à celles du profil.
cli-arg-save-destination = Le fichier à écrire, ou un dossier où écrire profile.toml. Une valeur finissant par une barre oblique ou inverse est un dossier, comme celle qui existe en tant que dossier.
cli-arg-save-name = Le nom déclaré dans le fichier. Par défaut : le profil fourni que --profile désigne. Lettres minuscules, chiffres, traits d'union et points seulement.
cli-arg-save-description = La ligne qui dit à qui s'adresse le profil. Par défaut : aucune.
cli-arg-save-force = Remplace le fichier s'il existe déjà.
cli-arg-install-yes =Ne demande pas de confirmation.
cli-arg-install-dry-run = Montre le plan puis s'arrête.
cli-arg-update-yes = Ne demande pas de confirmation.
cli-arg-update-dry-run = Montre le plan puis s'arrête.
cli-arg-resume-yes = Ne demande pas de confirmation.
cli-arg-resume-dry-run = Montre le plan puis s'arrête.
cli-arg-resume-list = Liste les exécutions interrompues puis s'arrête.
cli-arg-resume-forget = Met de côté l'exécution interrompue la plus récente, pour qu'elle ne soit plus proposée.
cli-arg-receipts-plan-id = L'identifiant du plan, tel que "receipts list" l'affiche.
cli-arg-uninstall-apps = Les applications à retirer.
cli-arg-uninstall-yes = Ne demande pas de confirmation. Une application est alors laissée à votre confirmation quand rien ne montre que son entrée Windows est apparue pendant l'installation, sauf si un gestionnaire de paquets la retire.
cli-arg-import-root = Le dossier de l'ancien produit.
cli-arg-settings-status-ids = Les réglages à vérifier. Par défaut : tous.
cli-arg-settings-apply-ids = Les réglages à appliquer.
cli-arg-settings-apply-yes = Ne pas demander de confirmation.
cli-arg-settings-profile = Un nom de profil livré, un nom de profil enregistré ou un fichier de profil : les réglages qu'il coche sont utilisés à la place de ceux nommés.
cli-arg-settings-show-plan-id = L'identifiant de plan de l'exécution, tel qu'elle l'a affiché.

cli-value-app = APPLICATION
cli-value-setting = RÉGLAGE
cli-value-category = CATÉGORIE
cli-value-profile = PROFIL
cli-value-folder = DOSSIER
cli-value-destination = DESTINATION
cli-value-name = NOM
cli-value-description = TEXTE
cli-value-language = LANGUE
cli-value-plan-id = ID_PLAN
cli-value-text = TEXTE

## Questions

prompt-hint = [o/N]
prompt-answers-yes = o, oui, y, yes

## Tailles

size-bytes = { $value } o
size-kib = { $whole },{ $fraction } Kio
size-mib = { $whole },{ $fraction } Mio
size-gib = { $whole },{ $fraction } Gio

## Tableaux et listes

table-header-id = ID
table-header-name = Nom
table-header-category = Catégorie
table-header-status = État
table-header-plan = Plan
table-header-started = Début
table-header-result = Résultat
table-header-stopped = Arrêtée
table-header-reason = Raison
table-header-left = Reste
table-header-profile = Profil
table-header-description = Description
table-header-applications = Applications
table-header-settings = Réglages
table-header-winget-installed = winget installée
table-header-winget-available = winget disponible
table-header-update = Vérification

list-none = Aucune application à afficher.
list-count =
    { $count ->
        [one] { $count } application.
       *[other] { $count } applications.
    }
profiles-none = Aucun profil à afficher.
profiles-count =
    { $count ->
        [one] { $count } profil.
       *[other] { $count } profils.
    }
save-profile-written =
    { $path } écrit : le profil { $name } contient { $apps ->
        [one] { $apps } application
       *[other] { $apps } applications
    } et { $settings ->
        [one] { $settings } réglage
       *[other] { $settings } réglages
    }. Placez ce fichier à côté de WinForge et transmettez le dossier.
search-none =Aucune application ne correspond à "{ $text }".

status-installed = installée
status-installed-version = installée (version { $version })
status-absent = non installée
status-unsupported = impossible de le savoir ({ $reason })
status-failed = vérification impossible ({ $reason })
status-not-in-catalog = absente du catalogue

## Ce que winget dit des versions plus récentes (status --updates)
# Ces phrases attribuent : elles disent ce que winget rapporte, jamais qu'une application
# est ou n'est pas à jour.

updates-asking = Interrogation de winget sur les applications qui ont une version plus récente. Cela prend environ vingt secondes.
updates-offers-none = winget ne propose de version plus récente pour aucune application.
updates-offers-count =
    { $count ->
        [one] winget propose une version plus récente pour { $count } application.
       *[other] winget propose une version plus récente pour { $count } applications.
    }
updates-unchecked-none = Toutes les applications ont été comparées avec winget.
updates-unchecked-count =
    { $count ->
        [one] { $count } application n'a pas pu être vérifiée auprès de winget.
       *[other] { $count } applications n'ont pas pu être vérifiées auprès de winget.
    }
update-offers-newer = winget propose { $available }
update-not-listed = absente de la liste de winget
update-installed-unreadable = winget propose { $available } mais ne lit pas la version installée
update-several-installs = winget liste plusieurs installations, non comparées
update-row-unreadable = la ligne de winget n'a pas pu être lue
update-store-source = listée par la source Store, non comparée
update-no-winget-source = aucune source winget dans le catalogue
update-prefers-source = mise à jour par { $source }, non vérifiée
update-not-checked = non vérifiée
update-failed-winget-missing = winget n'est pas installé ou ne peut pas démarrer, aucune mise à jour n'a donc été vérifiée.
update-failed-source = winget s'est terminé avec le code de sortie { $exit_code }, aucune mise à jour n'a donc été vérifiée.
update-failed-run = winget n'a donné aucune réponse lisible ({ $detail }), aucune mise à jour n'a donc été vérifiée.

update-gap-check-failed = la vérification des mises à jour n'a donné aucune réponse, on ne sait donc rien à son sujet
update-gap-winget-did-not-list = winget ne la liste pas, ce qui ne prouve pas qu'elle soit à jour
update-gap-installed-version-unreadable = winget la liste (version { $available } proposée) mais n'a pas pu lire la version installée
update-gap-several-installs = winget la liste deux fois, il y a donc deux installations et non une
update-gap-row-unreadable = la ligne de winget qui la concerne n'est pas fiable
update-gap-store-source = winget la liste depuis la source Store, dont les versions ne sont pas comparées
update-gap-no-winget-source = elle ne déclare aucune source winget
update-gap-prefers-another-source = elle demande à être mise à jour depuis { $source }, ce que ce programme ne fait pas

## Pourquoi la détection ne peut pas décider, et pourquoi un installeur ne peut pas s'exécuter sans fenêtre

detection-obstacle-command = la détection par exécution d'une commande n'est pas encore implémentée
detection-obstacle-store-app = un paquet du Store n'a pas pu être vérifié : une liste de paquets enregistrés n'a pas pu être lue (la liste des paquets provisionnés demande l'autorisation administrateur)
detection-obstacle-windows-feature = la détection d'une fonctionnalité facultative de Windows n'est pas encore implémentée
detection-failure-no-candidate = la règle de fichier n'indique aucun emplacement à examiner
detection-failure-too-many-wildcards = le chemin { $path } contient plus d'un caractère générique, et un seul * est accepté
detection-failure-leaves-known-folder = le chemin { $path } sort de son dossier connu
detection-failure-missing-environment = la variable d'environnement { $variable } n'est pas définie
detection-failure-path-unreadable = impossible d'examiner { $path } : { $detail }
detection-failure-registry-unreadable = impossible de lire la clé de registre { $key } : { $detail }
detection-failure-unsupported-platform = cet inventaire lit le registre Windows et ne fonctionne que sous Windows
detection-failure-other = { $detail }
detection-failure-unknown = ce programme a lu une raison qu'il ne connaît pas
detection-obstacle-unknown = ce programme a lu une raison qu'il ne connaît pas
detection-blocker-unknown = ce programme a lu une raison qu'il ne connaît pas
unattended-obstacle-response-file-required = InstallShield exige un fichier de réponses enregistré avec /r et rejoué avec /s /f1
unattended-obstacle-deployed-by-package-manager = un paquet MSIX est déployé par le gestionnaire de paquets, il ne s'exécute pas
unattended-obstacle-family-not-recorded = il n'y a aucune famille d'installeur que cette version puisse traiter
unattended-obstacle-needs-window = aucune raison plus précise n'est enregistrée

## Le plan

environment-physical-machine = un ordinateur physique
environment-windows-sandbox = Windows Sandbox
environment-hyper-v = une machine virtuelle Hyper-V
environment-vmware = une machine virtuelle VMware
environment-virtualbox = une machine virtuelle VirtualBox

plan-title = Plan { $id }
plan-operations-none = Rien à installer.
plan-operations-heading =
    { $count ->
        [one] À installer, dans cet ordre ({ $count } application) :
       *[other] À installer, dans cet ordre ({ $count } applications) :
    }
plan-operation = { $index }. { $name } ({ $id }) - { $source } { $identifier }
plan-operation-required-by = nécessaire à { $app } : { $reason }
plan-operation-elevation = demande l'autorisation administrateur
plan-operation-per-user = s'installe uniquement pour le compte qui exécute WinForge (les autres utilisateurs de cet ordinateur ne l'auront pas) et n'est jamais lancée avec élévation

plan-skipped-none = Rien n'est laissé de côté.
plan-skipped-heading =
    { $count ->
        [one] Laissée de côté ({ $count } application), avec la raison :
       *[other] Laissées de côté ({ $count } applications), avec la raison :
    }
plan-skipped = - { $name } ({ $id }) : { $reason }
plan-skipped-already-present = déjà installée
plan-skipped-already-present-version = déjà installée (version { $version })
plan-skipped-no-source = aucune source depuis laquelle ce programme sache l'installer
plan-skipped-cannot-run-unattended = son installeur ne peut pas s'exécuter sans fenêtre : { $obstacle }
plan-skipped-detection-unsupported = impossible de savoir si elle est installée, donc elle est laissée telle quelle : { $reason }
plan-skipped-excluded = ne s'installe pas sur ce type d'ordinateur : { $environment }
plan-skipped-not-in-catalog = absente du catalogue
plan-skipped-not-installed = non installée, il n'y a donc rien à mettre à jour
plan-skipped-unknown = ce programme a lu une raison qu'il ne connaît pas
plan-skipped-no-update-offered = aucune mise à jour prévue, car { $reason }
plan-skipped-presence-disputed = ce programme ne la trouve pas, mais winget voit { $installed } installée et propose { $available }. Les deux ne sont pas d'accord : le désaccord est signalé ici et non tranché, et rien n'est prévu pour elle

plan-summary =
    { $install } à installer, { $skipped ->
        [0] aucune laissée de côté
        [1] une laissée de côté
       *[other] { $skipped } laissées de côté
    }.
plan-needs-elevation = L'autorisation administrateur est nécessaire pour : { $apps }.

update-plan-heading =
    { $count ->
        [one] winget propose une version plus récente pour { $count } application, dans cet ordre :
       *[other] winget propose une version plus récente pour { $count } applications, dans cet ordre :
    }
update-plan-operation = { $index }. { $name } ({ $id }) - winget voit { $installed } installée et propose { $available }
update-plan-operation-no-versions = { $index }. { $name } ({ $id }) - le plan contient une mise à jour pour elle mais ne porte pas les versions de winget
update-plan-nothing-newer = winget ne propose de version plus récente pour aucune des applications sélectionnées.
update-plan-not-asked = winget n'a pas été interrogé : aucune application sélectionnée ne déclare de source winget, il n'y avait donc rien à lui demander.
update-plan-summary =
    { $offered ->
        [0] Aucune mise à jour prévue
        [1] Une mise à jour prévue
       *[other] { $offered } mises à jour prévues
    }, { $skipped ->
        [0] aucune laissée de côté
        [1] une laissée de côté
       *[other] { $skipped } laissées de côté
    }.
update-plan-check-failed = La vérification des mises à jour n'a donné aucune réponse, ce qui suit n'est donc pas une réponse à la question de savoir si quelque chose est à jour.

## Résultats, sous forme de proposition après le nom de l'application

outcome-installed = installée
outcome-installed-version = installée (version { $version })
outcome-already-present = déjà installée
outcome-already-present-version = déjà installée (version { $version })
outcome-pending-restart = installée, redémarrez l'ordinateur pour terminer
outcome-not-detected = l'installeur a annoncé un succès (code { $code }) mais l'application est introuvable ensuite, donc elle compte comme un échec
outcome-failed = échec : { $detail }
outcome-failed-code = échec avec le code { $code } : { $detail }
outcome-skipped = ignorée : { $reason }
outcome-updated = mise à jour de la version { $from } vers la version { $to }
outcome-updated-pending-restart-none = winget a signalé la mise à jour, redémarrez l'ordinateur pour terminer (aucune version n'a pu être lue avant ni après, et la nouvelle version ne peut pas être lue avant le redémarrage)
outcome-updated-pending-restart-before = winget a signalé la mise à jour, redémarrez l'ordinateur pour terminer (la version { $before } a été lue avant et aucune après, et la nouvelle version ne peut pas être lue avant le redémarrage)
outcome-updated-pending-restart-after = winget a signalé la mise à jour, redémarrez l'ordinateur pour terminer (aucune version n'a été lue avant et { $after } après, et la nouvelle version ne peut pas être lue avant le redémarrage)
outcome-updated-pending-restart-moved = winget a signalé la mise à jour et la version { $before } est devenue { $after }, redémarrez l'ordinateur pour terminer
outcome-updated-pending-restart-both = winget a signalé la mise à jour, redémarrez l'ordinateur pour terminer (la version { $before } a été lue avant et { $after } après, et la nouvelle version ne peut pas être lue avant le redémarrage)
outcome-update-did-not-move = la mise à jour a tourné mais la version n'a pas bougé : { $before } avant, { $after } après, ce qui n'est pas une version plus récente, donc elle compte comme un échec
outcome-update-not-detected = la mise à jour a tourné mais l'application est introuvable ensuite, donc elle compte comme un échec
outcome-update-not-detected-before = la mise à jour a tourné, la version { $before } a été lue avant, mais l'application est introuvable ensuite, donc elle compte comme un échec
outcome-update-moved-backwards = la version lue est passée de { $from } à la plus ancienne { $to } après la mise à jour, donc elle compte comme un échec
outcome-update-unverified-none = la mise à jour a tourné mais aucune version n'a pu être lue avant ni après, donc on ne sait pas si elle a fonctionné
outcome-update-unverified-before = la mise à jour a tourné, la version { $before } a été lue avant et aucune après, donc on ne sait pas si elle a fonctionné
outcome-update-unverified-after = la mise à jour a tourné, aucune version n'a été lue avant et { $after } après, donc on ne sait pas si elle a fonctionné
outcome-update-unverified-blocker = la mise à jour a tourné mais la détection n'a pas pu regarder ensuite ({ $blocker }), donc on ne sait pas si elle a fonctionné
outcome-update-unverified-blocker-before = la mise à jour a tourné, la version { $before } a été lue avant, mais la détection n'a pas pu regarder ensuite ({ $blocker }), donc on ne sait pas si elle a fonctionné
outcome-update-unverified-both = la mise à jour a tourné, mais les versions lues, { $before } avant et { $after } après, ne se comparent pas, donc on ne sait pas si elle a fonctionné

## Installation

install-confirm =
    { $count ->
        [one] Installer { $count } application maintenant ? { $hint }
       *[other] Installer { $count } applications maintenant ? { $hint }
    }
install-declined = Annulé. Rien n'a été installé.
install-nothing-to-do = Il n'y a rien à installer.
profile-settings-not-applied-note =
    { $count ->
        [one] Le profil { $profile } nomme aussi { $count } réglage. L'installation ne l'applique pas ; "winforge settings apply --profile { $profile }" le fait.
       *[other] Le profil { $profile } nomme aussi { $count } réglages. L'installation ne les applique pas ; "winforge settings apply --profile { $profile }" le fait.
    }
install-needs-elevation =
    { $count ->
        [one] Rien n'a été installé : { $apps } demande l'autorisation administrateur, alors fermez WinForge et rouvrez-le avec "Exécuter en tant qu'administrateur".
       *[other] Rien n'a été installé : { $apps } demandent l'autorisation administrateur, alors fermez WinForge et rouvrez-le avec "Exécuter en tant qu'administrateur".
    }

install-tool-missing = Rien n'a été téléchargé : { $tool } n'est pas installé sur cet ordinateur, et le plan en a besoin pour { $apps }. Installez { $tool } puis relancez cette commande.

install-tool-missing-flag = Rien n'a été téléchargé : { $tool } n'est pas installé sur cet ordinateur, et le plan en a besoin pour { $apps }. Installez { $tool }, ou relancez cette commande avec { $flag } et WinForge l'installera d'abord.

## Installer winget d'abord

cli-arg-install-install-winget = Installe d'abord winget si cet ordinateur n'en a pas. Avec --yes, cette option vaut accord pour le télécharger et l'installer.
bootstrap-offer = { $tool } n'est pas installé sur cet ordinateur. WinForge peut télécharger environ { $size } Mo depuis { $hosts } et installer { $tool } pour { $account }. Télécharger et installer { $tool } maintenant ? { $hint }
bootstrap-declined = Annulé. { $tool } n'a pas été installé, et aucune application non plus.
bootstrap-account-known = le compte { $account }
bootstrap-account-unknown = un compte que WinForge n'a pas pu lire
bootstrap-needs-elevation = Rien n'a été téléchargé : installer { $tool } demande l'autorisation administrateur, alors fermez WinForge et rouvrez-le avec "Exécuter en tant qu'administrateur".
bootstrap-step-download = Téléchargement d'environ { $size } Mo pour installer { $tool }, cela prend quelques minutes...
bootstrap-step-deploy = Installation de { $tool }...
bootstrap-step-check = Vérification que { $tool } répond...
bootstrap-done = { $tool } est installé et répond.
bootstrap-failed-download = { $tool } n'a pas été installé : le téléchargement de { $file } a échoué ({ $cause }).
bootstrap-failed-deploy = { $tool } n'a pas été installé : l'installation de { $file } a échoué ({ $cause }).
bootstrap-failed-check = { $tool } a été installé mais ne répond pas ({ $cause }).
bootstrap-kept = Les fichiers téléchargés et les journaux ont été conservés dans { $path }.
bootstrap-cause-http = le serveur a répondu HTTP { $status }
bootstrap-cause-network = le réseau a échoué
bootstrap-cause-too-small = le fichier est trop petit, { $bytes } octets
bootstrap-cause-refused-host = l'hôte { $host } n'est pas autorisé
bootstrap-cause-not-https = un lien qui n'est pas en HTTPS a été refusé
bootstrap-cause-redirects = trop de redirections
bootstrap-cause-wrong-content = le fichier n'est pas celui qui était attendu
bootstrap-cause-too-large = le fichier est trop volumineux
bootstrap-cause-io = un fichier n'a pas pu être écrit
bootstrap-cause-other = le téléchargement a échoué
bootstrap-cause-exit = code de sortie { $code }
bootstrap-cause-hresult = erreur { $code }
bootstrap-cause-timeout = pas de fin après { $seconds } secondes
bootstrap-cause-cannot-start = le programme n'a pas pu être lancé
bootstrap-cause-system-root = le dossier système est introuvable

install-progress-started = [{ $index }/{ $total }] Installation de { $name }...
install-progress-retrying = Une autre installation est en cours, nouvel essai pour { $name } ({ $attempt } sur { $of })...
install-progress-waiting = Attente de la fin de l'installation de { $name } (vérification { $attempt })...
install-progress-notice = { $name } : { $message }
install-progress-finished = { $name } : { $outcome }
install-stopped-restart = Arrêt : l'installeur de { $name } a redémarré l'ordinateur. Le reste du plan n'a pas été installé.
install-stopped-interrupted = Arrêt avant la fin du plan.
install-stopped-unknown = Arrêt avant la fin du plan, pour une raison que ce programme ne connaît pas.
install-resume-saved = Ce qui reste a été enregistré dans { $path }.
install-stop-requested = Arrêt demandé. L'installation en cours va se terminer, puis l'exécution s'arrêtera. Appuyez de nouveau sur Ctrl+C pour arrêter tout de suite.
install-stopped-left =
    { $count ->
        [one] { $count } application n'a pas été installée : { $apps }. Pour l'installer, lancez "winforge resume".
       *[other] { $count } applications n'ont pas été installées : { $apps }. Pour les installer, lancez "winforge resume".
    }
install-warning = Avertissement : { $detail }
install-summary =
    { $succeeded ->
        [1] 1 réussie
       *[other] { $succeeded } réussies
    }, { $failed } en échec.
install-receipt-saved = Le reçu a été enregistré dans { $path }.
install-restart-pending = Redémarrez l'ordinateur pour terminer l'installation.
install-resume-waiting =
    { $count ->
        [one] Une exécution interrompue par un redémarrage attend : { $count } application reste (plan { $id }). Elle reste enregistrée si vous commencez un nouveau plan. Pour la reprendre à la place, lancez "winforge resume".
       *[other] Une exécution interrompue par un redémarrage attend : { $count } applications restent (plan { $id }). Elle reste enregistrée si vous commencez un nouveau plan. Pour la reprendre à la place, lancez "winforge resume".
    }

download-started = Téléchargement de { $name }...
download-progress-percent = { $name } : { $percent } % ({ $done } sur { $total })
download-progress-bytes = { $name } : { $done } reçus
download-finished = { $name } : téléchargée ({ $size }), non vérifiée par rapport à une empreinte publiée
download-finished-verified = { $name } : téléchargée ({ $size }) et vérifiée par rapport à son empreinte publiée
download-failed = { $name } : le téléchargement a échoué. { $message }

## Reçus

receipts-none = Aucun reçu pour l'instant.
receipts-row-counts =
    { $succeeded ->
        [1] 1 réussie
       *[other] { $succeeded } réussies
    }, { $failed } en échec
receipts-row-counts-update =
    { $updated ->
        [1] 1 mise à jour effectuée
       *[other] { $updated } mises à jour effectuées
    }, { $unverified ->
        [1] 1 non vérifiée
       *[other] { $unverified } non vérifiées
    }, { $failed } en échec
receipts-row-counts-unverified =
    { $succeeded ->
        [1] 1 réussie
       *[other] { $succeeded } réussies
    }, { $unverified ->
        [1] 1 non vérifiée
       *[other] { $unverified } non vérifiées
    }, { $failed } en échec
receipts-unreadable = Ce reçu n'a pas pu être lu : { $detail }
receipts-all-unreadable =
    { $damaged ->
        [one] Le seul reçu n'a pas pu être lu, donc il n'y en a aucun à lister.
       *[other] Aucun des { $damaged } reçus n'a pu être lu, donc il n'y en a aucun à lister.
    }
receipts-some-unreadable =
    { $damaged ->
        [one] Un autre reçu n'a pas pu être lu et n'est pas listé ici.
       *[other] { $damaged } autres reçus n'ont pas pu être lus et ne sont pas listés ici.
    }

receipt-moment = { $moment } UTC
receipt-title = Plan { $id }, commencé le { $started }
receipt-finished = Terminé le { $finished }
receipt-unfinished = Pas terminé
receipt-entry = { $name } ({ $id }) : { $outcome }
receipt-entry-source = source { $source } { $identifier }, { $whole },{ $fraction } s
receipt-entry-source-millis = source { $source } { $identifier }, { $millis } ms
receipt-entry-log = journal : { $path }
receipt-entry-unverified = l'installeur n'a pas été vérifié par rapport à une empreinte publiée
receipt-summary =
    { $succeeded ->
        [1] 1 réussie
       *[other] { $succeeded } réussies
    }, { $failed } en échec.
receipt-summary-unverified =
    { $succeeded ->
        [1] 1 réussie
       *[other] { $succeeded } réussies
    }, { $unverified ->
        [1] 1 non vérifiée
       *[other] { $unverified } non vérifiées
    }, { $failed } en échec.
receipt-restart-pending = Redémarrez l'ordinateur pour terminer l'installation.
receipt-by-hand-heading = Ces applications ne se retirent pas sans fenêtre, donc WinForge ne lancera pas la commande à votre place :
receipt-by-hand-command = Pour retirer { $name }, lancez vous-même cette commande :
receipt-by-hand-none = { $name } ne publie aucun moyen de la retirer : utilisez Paramètres Windows, Applications installées.

## Désinstallation

settings-none = Le catalogue ne contient aucun réglage.
settings-entry = { $id } : { $name }
settings-entry-description = { $description }
settings-location = { $hive }\{ $key }, valeur { $value }
settings-entry-location = { $location }, attendu : { $wanted }
settings-state-holds = En place : { $current }. Déjà conforme, rien ne serait écrit.
settings-state-differs = En place : { $current }. Il serait modifié.
settings-state-unreadable = Illisible : { $detail }. Il serait laissé tel quel.
settings-value-dword = le nombre { $value }
settings-value-sz = le texte "{ $value }"
settings-value-absent = aucune valeur
settings-value-other = une valeur de type { $kind } que ce programme n'écrit pas
settings-value-unknown = inconnue
settings-apply-heading = Il a été demandé d'appliquer :
settings-apply-entry = { $name } ({ $id }) : { $location }, attendu : { $wanted }
settings-apply-account = Cette exécution modifie HKEY_CURRENT_USER du compte { $account }. Aucun autre compte de cet ordinateur n'est modifié.
settings-apply-account-unknown = Cette exécution modifie HKEY_CURRENT_USER du compte qui exécute ce programme, dont le système n'a pas donné le nom. Aucun autre compte de cet ordinateur n'est modifié.
settings-apply-elevated = Cette exécution est élevée.
settings-apply-confirm =
    { $count ->
        [one] Appliquer { $count } réglage ? { $hint }
       *[other] Appliquer { $count } réglages ? { $hint }
    }
settings-apply-declined = Annulé. Rien n'a été modifié.
settings-record-title = Exécution de réglages { $id }, démarrée { $started }
settings-record-finished = Terminée { $finished }.
settings-record-unfinished = Cette exécution n'est pas allée à son terme.
settings-line-written = { $name } ({ $id }) : réglé sur { $wanted }. C'était { $previous }.
settings-line-already = { $name } ({ $id }) : déjà { $wanted }, rien d'écrit.
settings-line-unrecorded = { $name } ({ $id }) : l'écriture n'a pas été consignée. C'était { $previous }.
settings-line-failed = { $name } ({ $id }) : non modifié. { $detail }
settings-record-summary = Écrits : { $written }. Déjà conformes : { $already }. En échec : { $failed }.
settings-record-kept = L'enregistrement de cette exécution se relit avec "winforge settings show { $id }".
settings-explorer-note = Certaines de ces modifications n'apparaissent qu'après le redémarrage de l'Explorateur, ou après une fermeture puis une réouverture de session.

uninstall-list = Il a été demandé de retirer :
uninstall-entry-registered = { $name }, en retirant l'entrée Windows nommée { $registered }
uninstall-entry-registered-unsure = { $name }, en retirant l'entrée Windows nommée { $registered }, même si rien ne montre qu'elle est apparue quand WinForge a installé l'application : vérifiez que c'est la bonne
uninstall-entry-family = { $name }, en retirant l'entrée Windows nommée { $registered } : l'entrée enregistrée pour elle est introuvable, celle-ci est de la même famille de produits, et rien ne montre qu'elle a remplacé l'autre : vérifiez que c'est la bonne
uninstall-registered-version = { $registered }, version { $version }
uninstall-entry-unattended = { $name }, en lançant la méthode enregistrée par cette exécution
uninstall-entry-by-hand = { $name }, que ce programme ne retirera pas de lui-même : il vous montrera la commande
uninstall-entry-by-hand-none = { $name }, que ce programme ne retirera pas de lui-même, et aucune commande à lancer n'a été enregistrée pour lui
uninstall-entry-already-removed = { $name }, déjà retirée, donc rien ne sera fait
uninstall-entry-refused = { $name }, qui ne sera pas retirée : { $reason }

uninstall-confirm =
    { $count ->
        [one] Retirer { $count } application ? { $hint }
       *[other] Retirer { $count } applications ? { $hint }
    }
uninstall-receipt-unreadable = Ce reçu n'a pas pu être lu, donc il ne dit pas ce qui a été installé ni comment le retirer : { $detail }
uninstall-declined = Annulé. Rien n'a été retiré.
uninstall-removed = { $name } a été retirée.
uninstall-restart-pending = Redémarrez l'ordinateur pour terminer le retrait.
uninstall-failed = Impossible de retirer { $name } : { $detail }
uninstall-by-hand = { $name } n'a pas été retirée : { $reason }
uninstall-by-hand-command = Lancez vous-même cette commande pour la retirer :
uninstall-by-hand-none = { $name } ne publie aucune commande à lancer : utilisez Paramètres Windows, Applications installées.
uninstall-by-hand-confirm = Pour la retirer, lancez "winforge uninstall { $id }" sans --yes : la commande nomme l'entrée Windows et demande d'abord.
uninstall-by-hand-elevated = Pour la retirer, lancez "winforge uninstall { $id }" depuis un terminal ouvert avec "Exécuter en tant qu'administrateur", ou utilisez Paramètres Windows, Applications installées.
uninstall-by-hand-unelevated = Pour la retirer, lancez "winforge uninstall { $id }" depuis un terminal ouvert sans l'autorisation administrateur, ou utilisez Paramètres Windows, Applications installées.
uninstall-by-hand-again = Pour la retirer, relancez "winforge uninstall { $id }" et vérifiez ce qui sera retiré.
uninstall-by-hand-settings = Pour la retirer, utilisez Paramètres Windows, Applications installées.
uninstall-already-removed = { $name } a déjà été retirée ({ $moment } UTC) : rien à faire.
uninstall-stop-requested = Arrêt demandé. Le retrait en cours va se terminer, puis l'exécution s'arrêtera. Appuyez de nouveau sur Ctrl+C pour arrêter tout de suite.
uninstall-progress-started = [{ $index }/{ $total }] Retrait de { $name }...
uninstall-stopped-left =
    { $count ->
        [one] Arrêt avant la fin de la liste. { $count } application n'a pas été tentée : { $apps }. Pour la retirer, lancez "winforge uninstall { $ids }".
       *[other] Arrêt avant la fin de la liste. { $count } applications n'ont pas été tentées : { $apps }. Pour les retirer, lancez "winforge uninstall { $ids }".
    }
removal-blocker-not-installed-by-this-run = elle n'a pas été installée par cette exécution
removal-blocker-method-not-recorded = aucun moyen de la retirer n'a été enregistré
removal-blocker-publishes-no-quiet-command = elle ne publie aucune commande qui la retire sans fenêtre
removal-blocker-publishes-no-method = l'application ne publie aucun moyen de la retirer
removal-blocker-manager-not-supported = le gestionnaire de paquets { $manager } n'est pas un de ceux que cette version sait piloter
removal-blocker-needs-elevation = elle demande l'autorisation administrateur et cette exécution ne l'a pas
removal-blocker-registry-not-read = la liste des applications installées n'a pas pu être lue
removal-blocker-registration-not-found = son entrée Windows est introuvable : elle a pu être mise à jour ou retirée depuis
removal-blocker-registration-changed = son entrée Windows publie maintenant un autre moyen de la retirer que celui qui a été enregistré
removal-blocker-weak-evidence = rien ne montre que son entrée Windows est apparue pendant l'installation, elle appartient donc peut-être à une autre application
removal-blocker-registered-for-one-account = elle est enregistrée pour un seul compte, et cette exécution a l'autorisation administrateur
removal-blocker-program-not-a-full-path = sa commande de désinstallation ne commence pas par le chemin complet d'un .exe sur un disque de cet ordinateur
removal-blocker-program-outside-protected-folders = son programme de désinstallation n'est pas désigné par un chemin sous Program Files, il n'est donc pas lancé avec l'autorisation administrateur
removal-blocker-identifier-not-plain = l'identifiant enregistré pour le gestionnaire de paquets n'est pas valide
removal-blocker-record-changed = ce qui est enregistré à son sujet a changé pendant que la question était affichée
removal-blocker-only-the-family-matches = son entrée Windows est introuvable, et rien ne montre que l'autre entrée de la même famille de produits l'a remplacée
removal-blocker-listing-changed = ce que Windows liste pour elle a changé depuis que la question a été posée
removal-blocker-not-removed-for-the-computer = cette exécution a l'autorisation administrateur, winget n'a donc été chargé de la retirer que pour tout l'ordinateur, et il n'a pas pu
removal-blocker-not-found-by-winget = winget ne la trouve pas : elle a pu être retirée depuis

## Catalogue

validate-title = Catalogue { $revision } : { $apps } applications, { $profiles } profils, { $settings } réglages.
validate-no-source-heading = Aucune source depuis laquelle ce programme sache installer ({ $count }) :
validate-detection-heading = Impossible de vérifier si elles sont installées ({ $count }) :
validate-unattended-heading = Installeur qui ne peut pas s'exécuter sans fenêtre ({ $count }) :
validate-entry = { $id } ({ $name })
validate-entry-reason = { $id } ({ $name }) : { $reason }
validate-summary = { $affected } applications sur { $total } ont au moins l'une de ces lacunes. Elles sont attendues et documentées, elles n'invalident donc pas le catalogue.
validate-overlay =
    Catalogue de l'utilisateur { $path } : { $added ->
        [1] 1 ajoutée
       *[other] { $added } ajoutées
    }, { $replaced ->
        [1] 1 remplacée
       *[other] { $replaced } remplacées
    }, { $profiles ->
        [1] 1 profil
       *[other] { $profiles } profils
    }.
validate-consistent = Aucune incohérence : chaque profil se résout et chaque dépendance peut être ordonnée.
validate-problems-heading = Incohérences dans le catalogue ({ $count }) :
validate-problem-profile = le profil { $profile } ne peut pas être résolu : { $detail }
validate-problem-unknown-application = le profil { $profile } cite { $id }, que le catalogue ne contient pas
validate-problem-ordering = les dépendances ne peuvent pas être mises en ordre : { $detail }

import-written = { $applications } applications et { $profiles } profils écrits dans { $path }.
import-not-written = Rien n'a été écrit. Passez --catalog avec un dossier pour y écrire le catalogue converti.

## Mode portable

portable-found = { $file } trouvé à côté de WinForge : il sert de profil.
portable-nothing-found = Rien à faire : donnez une commande, ou placez un fichier nommé { $file } à côté de WinForge.
portable-press-enter = Appuyez sur Entrée pour fermer cette fenêtre.

## Erreurs

error-profile = Ce profil n'a pas pu être utilisé : { $detail }
error-profile-file-missing = Le fichier de profil { $path } n'existe pas.
error-profile-unknown = "{ $value }" n'est ni un profil connu de ce programme ni un fichier existant. Profils : { $known }. "winforge profiles" les liste.
error-profile-exists = Le fichier { $path } existe déjà. Passez --force pour le remplacer, ou donnez une autre destination.
error-profile-name-missing = Aucun nom de profil à écrire dans le fichier : passez --name, ou désignez un profil fourni avec --profile pour reprendre son nom.
error-profile-name-invalid = "{ $value }" n'est pas un nom de profil : { $detail }. Un nom peut contenir des lettres ASCII minuscules, des chiffres, des traits d'union et des points, jusqu'à 64 caractères, et ne peut ni commencer ni finir par un trait d'union ou un point.
error-profile-serialize = Le profil n'a pas pu être transformé en fichier : { $detail }
error-current-executable = Le chemin de ce programme est introuvable, donc il ne peut pas être copié dans l'archive : { $detail }
error-catalog-directory-missing =Le dossier de catalogue { $path } n'existe pas.
error-invalid-application = "{ $value }" n'est pas un nom d'application : { $detail }
error-invalid-category = "{ $value }" n'est pas un nom de catégorie : { $detail }
error-applications-not-in-catalog =
    { $count ->
        [one] { $apps } n'est pas dans le catalogue, donc rien n'a été écrit : un fichier transmis à quelqu'un d'autre ne doit pas nommer une application que ce programme n'a pas. Vérifiez l'orthographe, ou cherchez-la avec "winforge search".
       *[other] { $apps } ne sont pas dans le catalogue, donc rien n'a été écrit : un fichier transmis à quelqu'un d'autre ne doit pas nommer des applications que ce programme n'a pas. Vérifiez l'orthographe, ou cherchez-les avec "winforge search".
    }
error-nothing-selected = Rien n'est sélectionné : nommez des applications, ou passez --profile avec un profil qui coche une application ou un réglage.
error-no-such-category = Aucune application n'est dans la catégorie "{ $category }". Catégories : { $known }.
error-setting-unknown = Il n'existe pas de réglage nommé { $value }. Les réglages sont : { $known }.
error-profile-setting-unknown = Le profil { $profile } nomme un réglage que le catalogue n'a pas : { $value }. Les réglages sont : { $known }. Rien n'a été modifié.
error-profile-ticks-no-setting = Le profil { $profile } ne coche aucun réglage, il n'y a donc rien à vérifier ni à appliquer. Rien n'a été modifié.
error-no-settings-record = Il n'existe pas d'enregistrement de réglages pour le plan { $id }.
error-settings-record-format = { $path } est un enregistrement de réglages au format { $found }, et cette version lit les formats { $min } à { $expected }.
error-receipt-not-found = Il n'existe pas de reçu pour le plan { $id }. "winforge receipts" les liste.
error-no-receipt-for = Aucun reçu n'indique que WinForge a installé { $id }, donc il ne le retirera pas.
error-no-readable-receipt-for = Aucun reçu que WinForge a pu lire n'indique que WinForge a installé { $id }, donc WinForge ne le retirera pas.
error-io = Impossible d'accéder à { $path } : { $detail }
error-output = Impossible d'écrire la sortie : { $detail }
error-json = Impossible de produire du JSON : { $detail }
error-no-home-directory = Impossible de trouver vos dossiers d'utilisateur.
error-import = Le catalogue de l'ancien produit n'a pas pu être importé : { $detail }

## Erreurs : ce que rapporte le catalogue. Chaque clé est une phrase entière.

core-error-invalid-identifier = "{ $value }" n'est pas { $kind } : { $reason }.
core-error-priority-out-of-range = La priorité { $value } est hors de la plage autorisée.
core-error-read = Impossible de lire { $path } : { $detail }
core-error-read-not-found = Impossible de lire { $path } : le chemin est introuvable.
core-error-read-denied = Impossible de lire { $path } : l'accès est refusé.
core-error-parse = Le fichier { $path } n'a pas pu être chargé : { $detail }
core-error-named-twice-application = Le profil { $path } nomme deux fois l'application { $name }. Ne gardez qu'une des deux lignes.
core-error-named-twice-setting = Le profil { $path } nomme deux fois le réglage { $name }. Ne gardez qu'une des deux lignes.
core-error-named-twice-parent = Le profil { $path } nomme deux fois le profil parent { $name }. N'en gardez qu'un.
core-error-min-version = Le fichier { $path } demande une version minimale de { $app_id }, que cette version ne sait pas vérifier. Retirez sa ligne min_version.
core-error-format-one = Le fichier { $path } est au format { $found }, et cette version ne lit que le format { $expected }.
core-error-format-range = Le fichier { $path } est au format { $found }, et cette version lit les formats { $min } à { $expected }.
core-error-duplicate-application = Deux fichiers déclarent l'application { $app_id }.
core-error-unknown-application = Le catalogue ne contient pas d'application { $app_id }.
core-error-unknown-profile = Le catalogue ne contient pas de profil { $name }.
core-error-profile-cycle = L'héritage entre profils forme un cycle : { $profiles }, puis retour à { $first }.
core-error-dependency-order-impossible = Aucun ordre d'installation n'a été trouvé pour les applications choisies et leurs dépendances. Applications qui n'ont pas pu être placées, par ordre alphabétique : { $unorderable }. Cette liste n'est pas un cycle : elle réunit toutes les applications encore en attente quand plus aucune ne pouvait être placée, et peut inclure des applications qui ne sont sur aucun cycle.
core-error-missing-embedded-file = Le catalogue intégré à ce programme ne contient pas le fichier { $name }.
core-error-embedded-catalog-empty = Cette version du programme ne contient aucun catalogue : le catalogue intégré ne renferme aucun fichier dans le dossier { $directory }.

identifier-kind-application = un nom d'application
identifier-kind-category = un nom de catégorie
identifier-kind-profile = un nom de profil

identifier-refusal-empty = il est vide
identifier-refusal-too-long = il est trop long
identifier-refusal-forbidden-character = il ne peut contenir que des lettres ASCII minuscules, des chiffres, des traits d'union et des points
identifier-refusal-edge-separator = il ne peut ni commencer ni finir par un trait d'union ou un point

## Erreurs : ce que rapporte le moteur. Chaque clé est une phrase entière.

io-action-create = Impossible de créer { $path }
io-action-save = Impossible d'enregistrer { $path }
io-action-write = Impossible d'écrire { $path }
io-action-list = Impossible de lister le contenu de { $path }
io-action-mark-done = Impossible de marquer { $path } comme terminé
io-action-read = Impossible de lire { $path }
io-action-share = Impossible de partager { $path } entre deux flux
io-action-open = Impossible d'ouvrir { $path }

engine-error-io = { $action } : { $detail }
engine-error-io-not-found = { $action } : le chemin est introuvable.
engine-error-io-denied = { $action } : l'accès est refusé.
engine-error-json = Impossible de traiter { $path } : { $detail }
engine-error-json-at = Impossible de traiter { $path }, à la ligne { $line }, colonne { $column } : { $detail }
engine-error-invalid-url = L'adresse de téléchargement "{ $url }" a été refusée : { $reason }.
engine-error-host-not-allowed = Téléchargement refusé : l'hôte { $host } ne figure pas dans la liste des hôtes autorisés (depuis { $url }).
engine-error-host-not-allowed-redirect = Téléchargement refusé : l'hôte { $host } ne figure pas dans la liste des hôtes autorisés. { $original } redirige vers { $url }.
engine-error-host-not-allowed-redirect-chain = Téléchargement refusé : l'hôte { $host } ne figure pas dans la liste des hôtes autorisés. { $original } subit une redirection, et { $via } redirige vers { $url }.
engine-error-insecure-url = Téléchargement refusé : { $url } n'est pas une adresse HTTPS.
engine-error-insecure-url-redirect = Téléchargement refusé : { $original } redirige vers { $url }, qui n'est pas une adresse HTTPS.
engine-error-insecure-url-redirect-chain = Téléchargement refusé : { $original } subit une redirection, et { $via } redirige vers { $url }, qui n'est pas une adresse HTTPS.
engine-error-too-many-redirects =
    { $limit ->
        [0] Téléchargement refusé : { $url } a redirigé, et aucune redirection n'est suivie.
        [one] Téléchargement refusé : { $url } a redirigé plus d'une fois.
       *[other] Téléchargement refusé : { $url } a redirigé plus de { $limit } fois.
    }
engine-error-http-status = Le serveur a répondu HTTP { $status } pour { $url }.
engine-error-network = La requête vers { $url } a échoué : { $detail }
engine-error-not-an-installer = Le téléchargement depuis { $url } a été refusé : { $reason }.
engine-error-too-large = Le téléchargement depuis { $url } a été refusé : il dépasse { $limit }, le maximum autorisé.
engine-error-digest-mismatch = Le fichier venant de { $url } ne correspond pas à l'empreinte SHA256 fixée par le catalogue : attendue { $expected }, reçue { $actual }.
engine-error-tool-missing-winget = winget n'est pas installé ou n'est pas dans le PATH.
engine-error-tool-missing-choco = choco n'est pas installé ou n'est pas dans le PATH.
engine-error-tool-missing-uninstaller = Le programme de désinstallation enregistré dans le reçu est introuvable.
engine-error-spawn = Impossible de lancer { $program } : { $detail }
engine-error-spawn-not-found = Impossible de lancer { $program } : il est introuvable.
engine-error-spawn-denied = Impossible de lancer { $program } : l'accès est refusé.
engine-error-timeout =
    { $seconds ->
        [one] { $program } a été arrêté après plus de { $seconds } seconde d'exécution.
       *[other] { $program } a été arrêté après plus de { $seconds } secondes d'exécution.
    }
engine-error-cannot-run-unattended = L'installeur de { $app_id } ne peut pas s'exécuter sans fenêtre : { $obstacle }.
engine-error-receipt-format = Le reçu { $path } est au format { $found }, et cette version lit les formats { $min } à { $expected }.
engine-error-resume-format = L'état enregistré { $path } est au format { $found }, et cette version lit les formats { $min } à { $expected }.
engine-error-artifact-changed = L'installeur { $path } a changé après son enregistrement : son empreinte était { $recorded } et est maintenant { $actual }, il n'est donc pas lancé.
engine-error-no-driver = Ce programme ne sait pas installer depuis { $source_kind }.
engine-error-missing-artifact = Il n'y a aucun fichier téléchargé pour { $app_id }, qui en a besoin.
engine-error-upgrade-not-supported = Ce programme ne sait pas mettre à jour une application par { $source_kind }.
engine-error-mixed-operation-kinds = Le plan mélange plusieurs genres d'opérations, donc rien n'a été exécuté : l'opération pour { $app_id } n'est pas du même genre que la première.
engine-error-update-source-not-winget = Seul winget peut mettre à jour, et la mise à jour de { $app_id } désigne une autre source.
engine-error-inventory = Impossible de lire ce qui est installé : { $detail }

url-refusal-no-scheme = il n'a pas de schéma tel que https://
url-refusal-unsupported-scheme = seuls http et https sont pris en charge
url-refusal-user-info = un nom d'utilisateur dans l'adresse n'est pas accepté
url-refusal-ipv6-host = une adresse IPv6 n'est pas acceptée
url-refusal-invalid-port = le port n'est pas un nombre de 0 à 65535
url-refusal-no-host = il n'y a pas d'hôte

installer-refusal-declared-web-page = le serveur a répondu par une page web (Content-Type: { $media }), pas par un installeur
installer-refusal-declared-text = le serveur a répondu par du texte (Content-Type: { $media }), pas par un installeur
installer-refusal-wrong-kind =
    { $count ->
        [0] le fichier est { $found }, ce qui n'est pas ce qui était attendu
       *[other] le fichier est { $found }, ce qui n'est pas ce qui était attendu ({ $expected })
    }
installer-refusal-wrong-kind-declared = { $reason } ; le Content-Type du serveur était { $media }

content-kind-portable-executable = un exécutable Windows
content-kind-windows-installer-package = un paquet Windows Installer
content-kind-html = une page web
content-kind-archive = une archive ZIP
content-kind-unrecognised = quelque chose qui n'est pas reconnu

source-kind-winget = winget
source-kind-chocolatey = Chocolatey
source-kind-store = le Microsoft Store
source-kind-direct = un téléchargement direct chez l'éditeur
source-kind-windows-feature = les fonctionnalités facultatives de Windows

## D'où vient une application, dans la ligne compacte d'un reçu

receipt-source-winget = winget
receipt-source-chocolatey = Chocolatey
receipt-source-store = Microsoft Store
receipt-source-direct = téléchargement direct
receipt-source-windows-feature = fonctionnalité Windows

## Mise à jour

update-confirm =
    { $count ->
        [one] Mettre à jour { $count } application maintenant ? Ce programme ne peut pas remettre la version précédente. { $hint }
       *[other] Mettre à jour { $count } applications maintenant ? Ce programme ne peut pas remettre les versions précédentes. { $hint }
    }
update-declined = Annulé. Rien n'a été mis à jour.
update-needs-elevation =
    { $count ->
        [one] Rien n'a été mis à jour : { $apps } demande l'autorisation administrateur, alors fermez WinForge et rouvrez-le avec "Exécuter en tant qu'administrateur".
       *[other] Rien n'a été mis à jour : { $apps } demandent l'autorisation administrateur, alors fermez WinForge et rouvrez-le avec "Exécuter en tant qu'administrateur".
    }
update-progress-started = [{ $index }/{ $total }] Mise à jour de { $name }...
update-progress-retrying = Une autre installation est en cours, nouvel essai de mise à jour pour { $name } ({ $attempt } sur { $of })...
update-progress-waiting = Attente d'un changement de version pour { $name } (vérification { $attempt })...
update-stopped-restart = Arrêt : la mise à jour de { $name } a redémarré l'ordinateur. Le reste du plan n'a pas été mis à jour.
update-stop-requested = Arrêt demandé. La mise à jour en cours va se terminer, puis l'exécution s'arrêtera. Appuyez de nouveau sur Ctrl+C pour arrêter tout de suite.
update-stopped-left =
    { $count ->
        [one] { $count } application n'a pas été mise à jour : { $apps }. Pour la mettre à jour, lancez "winforge update { $ids }".
       *[other] { $count } applications n'ont pas été mises à jour : { $apps }. Pour les mettre à jour, lancez "winforge update { $ids }".
    }
update-summary =
    { $updated ->
        [1] 1 mise à jour effectuée
       *[other] { $updated } mises à jour effectuées
    }, { $unverified ->
        [1] 1 non vérifiée
       *[other] { $unverified } non vérifiées
    }, { $failed } en échec.
update-restart-pending = Redémarrez l'ordinateur pour terminer la mise à jour.
update-resume-waiting =
    { $count ->
        [one] Une exécution de mises à jour arrêtée attend : { $count } application reste (plan { $id }). Elle reste enregistrée si vous commencez un nouveau plan. "winforge resume" ne peut pas reprendre une exécution de mises à jour. Pour mettre à jour ce qui reste, lancez "winforge update { $ids }". WinForge ne remarque pas que cela a été fait : ce message revient donc jusqu'à "winforge resume --forget".
       *[other] Une exécution de mises à jour arrêtée attend : { $count } applications restent (plan { $id }). Elle reste enregistrée si vous commencez un nouveau plan. "winforge resume" ne peut pas reprendre une exécution de mises à jour. Pour mettre à jour ce qui reste, lancez "winforge update { $ids }". WinForge ne remarque pas que cela a été fait : ce message revient donc jusqu'à "winforge resume --forget".
    }

## Reprise

resume-none = Rien à reprendre : aucune exécution ne s'est arrêtée avant la fin de son plan.
resume-taken-up = L'état enregistré que cette exécution avait lu n'attend plus : un autre WinForge l'a repris, ou il a été mis de côté. Il ne reste rien à faire pour celle-ci.
resume-unreadable = Cet état enregistré n'a pas pu être lu : { $detail }
resume-all-unreadable =
    { $damaged ->
        [one] Le seul état enregistré n'a pas pu être lu, donc il n'y a rien à reprendre à partir de lui.
       *[other] Aucun des { $damaged } états enregistrés n'a pu être lu, donc il n'y a rien à reprendre à partir d'eux.
    }
resume-some-unreadable =
    { $damaged ->
        [one] Un autre état enregistré n'a pas pu être lu et n'est pas compté ici.
       *[other] { $damaged } autres états enregistrés n'ont pas pu être lus et ne sont pas comptés ici.
    }
resume-damaged = Cet état enregistré n'a pas pu être lu, donc il n'est pas compté parmi les exécutions en attente : { $detail }
resume-intro =
    { $count ->
        [one] Reprise du plan { $id }, arrêté { $stopped } parce que { $reason }. { $count } application restait. Ce que le redémarrage a terminé est revérifié ci-dessous.
       *[other] Reprise du plan { $id }, arrêté { $stopped } parce que { $reason }. { $count } applications restaient. Ce que le redémarrage a terminé est revérifié ci-dessous.
    }
resume-reason-restart = l'installeur de { $name } a redémarré l'ordinateur
resume-reason-interrupted = l'exécution a été interrompue
resume-reason-unknown = ce programme a lu une raison qu'il ne connaît pas
resume-row-left =
    { $count ->
        [one] { $count } application
       *[other] { $count } applications
    }
resume-others-waiting =
    { $count ->
        [one] { $count } exécution interrompue plus ancienne attend aussi. "winforge resume --list" les montre toutes.
       *[other] { $count } exécutions interrompues plus anciennes attendent aussi. "winforge resume --list" les montre toutes.
    }
resume-nothing-left = Tout ce qui restait est déjà sur l'ordinateur : il n'y a rien à faire.
resume-forgotten =
    { $count ->
        [one] L'exécution enregistrée du plan { $id }, arrêtée { $stopped }, est mise de côté. { $count } application restait : { $apps }. Elle n'est plus proposée. Son fichier est conservé sous le nom { $file }.
       *[other] L'exécution enregistrée du plan { $id }, arrêtée { $stopped }, est mise de côté. { $count } applications restaient : { $apps }. Elle n'est plus proposée. Son fichier est conservé sous le nom { $file }.
    }
resume-update-refused =
    { $count ->
        [one] Le plan { $id } était une exécution de mises à jour, arrêtée { $stopped } parce que { $reason }. { $count } application reste : { $apps }. "winforge resume" ne peut pas reprendre une exécution de mises à jour, l'état enregistré est donc laissé tel quel. Pour mettre à jour ce qui reste, lancez "winforge update { $ids }". WinForge ne remarque pas que cela a été fait : ce message revient donc jusqu'à "winforge resume --forget".
       *[other] Le plan { $id } était une exécution de mises à jour, arrêtée { $stopped } parce que { $reason }. { $count } applications restent : { $apps }. "winforge resume" ne peut pas reprendre une exécution de mises à jour, l'état enregistré est donc laissé tel quel. Pour mettre à jour ce qui reste, lancez "winforge update { $ids }". WinForge ne remarque pas que cela a été fait : ce message revient donc jusqu'à "winforge resume --forget".
    }

## Pourquoi une opération a échoué, en proposition qui suit "échec :"

failure-cause-not-in-catalog = le catalogue ne contient pas cette application
failure-cause-not-detected = cette application n'est pas détectée comme installée, elle n'est donc pas mise à jour : mettre à jour quelque chose d'absent reviendrait à une réinstallation
failure-cause-detection-inconclusive = la détection n'a pas pu déterminer si cette application est installée ({ $blocker }), elle n'est donc pas mise à jour
failure-cause-elevation-required = cela demande l'autorisation administrateur et cette exécution ne l'a pas : lancez WinForge en tant qu'administrateur et relancez le plan
failure-cause-source-not-supported = aucun pilote ne gère cette source : { $source }
failure-cause-not-obtained = l'installeur n'a pas pu être obtenu : { $refusal }
failure-cause-could-not-start = le programme n'a pas pu être démarré ou mené à son terme : { $refusal }
failure-cause-program-failed = le programme lancé ({ $program }) a échoué ; { $after }
failure-cause-unknown = ce programme a lu une raison qu'il ne connaît pas
acquisition-refusal-address-refused = l'adresse de téléchargement a été refusée
acquisition-refusal-unreachable = le serveur est injoignable, ou le transfert s'est interrompu
acquisition-refusal-server-refused = le serveur a répondu par un statut qui n'est pas un succès
acquisition-refusal-not-runnable = ce qui est arrivé n'est pas un installeur exécutable
acquisition-refusal-too-large = ce que l'adresse fournit dépasse la limite
acquisition-refusal-digest-mismatch = l'installeur n'a pas l'empreinte SHA256 attendue
acquisition-refusal-not-saved = le fichier téléchargé n'a pas pu être enregistré : { $failure }
acquisition-refusal-not-downloaded = aucun téléchargement n'a été fait pour cette opération, il n'y a donc rien à exécuter
acquisition-refusal-unknown = ce programme a lu une raison qu'il ne connaît pas
start-refusal-could-not-start = le programme n'a pas pu être démarré : { $failure }
start-refusal-timed-out =
    { $seconds ->
        [one] le programme a tourné plus de { $seconds } seconde et a été arrêté
       *[other] le programme a tourné plus de { $seconds } secondes et a été arrêté
    }
start-refusal-needs-window = l'installeur ne peut pas s'exécuter sans fenêtre : { $obstacle }
start-refusal-log-unavailable = le journal où le programme écrit n'a pas pu être préparé : { $failure }
start-refusal-no-file = le pilote n'a reçu aucun fichier d'installation à exécuter
start-refusal-update-not-supported = le pilote de cette source ne sait pas effectuer de mise à jour
start-refusal-unknown = ce programme a lu une raison qu'il ne connaît pas
io-failure-not-found = il est introuvable
io-failure-denied = l'accès a été refusé
io-failure-other = { $detail }
io-failure-unknown = ce programme a lu une raison qu'il ne connaît pas
post-run-inconclusive = la détection n'a rien pu confirmer : { $blocker }
post-run-not-found = l'application est introuvable ensuite
post-run-versions = la détection a lu { $before } avant et { $after } après
post-run-no-version = aucune version
post-run-unknown = ce programme a lu une raison qu'il ne connaît pas
what-ran-winget = winget
what-ran-chocolatey = Chocolatey
what-ran-msiexec = msiexec
what-ran-downloaded-file = l'installeur
what-ran-unknown = un programme que cette version ne connaît pas

## L'archive hors ligne

cli-command-pack = Récupère une fois les installeurs d'une sélection dans un dossier, pour les installer plus tard sur un ordinateur sans réseau. Chaque application doit être un installeur d'éditeur que ce programme sait récupérer et lancer sans fenêtre, sinon rien n'est écrit.
cli-arg-pack-folder = Le dossier où écrire l'archive. Il ne doit pas exister encore, ou doit être vide.
cli-arg-offline-from = Installe depuis une archive écrite par "winforge pack", sans réseau. Chaque fichier est vérifié avant que quoi que ce soit s'exécute, et un fichier absent ou différent de ce qui a été empaqueté refuse toute l'exécution.

pack-written =
    { $count ->
        [one] { $count } installeur empaqueté dans { $path }.
       *[other] { $count } installeurs empaquetés dans { $path }.
    }
pack-unpinned =
    { $count ->
        [one] Le catalogue ne fixe aucune empreinte pour { $apps } : l'archive note le fichier tel qu'il a été téléchargé, donc sur l'autre ordinateur son empreinte prouve que le fichier n'a pas changé depuis l'empaquetage, et rien de plus.
       *[other] Le catalogue ne fixe aucune empreinte pour { $apps } : l'archive note ces fichiers tels qu'ils ont été téléchargés, donc sur l'autre ordinateur leurs empreintes prouvent que les fichiers n'ont pas changé depuis l'empaquetage, et rien de plus.
    }
pack-next-step = Pour installer depuis cette archive, lancez : winforge install --from { $path }

archive-checked =
    { $count ->
        [one] { $count } installeur de { $path } a été vérifié : c'est bien le fichier qui a été empaqueté.
       *[other] { $count } installeurs de { $path } ont été vérifiés : ce sont bien les fichiers qui ont été empaquetés.
    }
archive-unpinned =
    { $count ->
        [one] Le catalogue ne fixe aucune empreinte pour { $apps } : la vérification montre que le fichier n'a pas changé depuis l'empaquetage, pas que c'est celui que l'éditeur a publié.
       *[other] Le catalogue ne fixe aucune empreinte pour { $apps } : la vérification montre que les fichiers n'ont pas changé depuis l'empaquetage, pas que ce sont ceux que l'éditeur a publiés.
    }
archive-offline-resume = Pour continuer sans réseau, relancez "winforge install --from { $path }" une fois l'ordinateur redémarré. "winforge resume" referait un plan depuis le réseau.

archive-refused =
    { $count ->
        [one] L'archive est refusée : une application ne peut pas y être servie.
       *[other] L'archive est refusée : { $count } applications ne peuvent pas y être servies.
    }
archive-refusal = - { $app } : { $reason }
archive-refused-nothing-done = Rien n'a été fait : une archive, c'est tout ou rien.
archive-reason-no-vendor-url = aucune adresse d'éditeur que ce programme sait suivre, et une archive ne contient que des installeurs d'éditeur
archive-reason-not-packed = l'archive n'a pas d'installeur pour elle
archive-reason-url-changed = le catalogue déclare maintenant { $current }, et l'archive a été empaquetée depuis { $packed }
archive-reason-unsafe-file-name = le manifeste nomme son fichier { $file }, ce qui n'est pas un simple nom de fichier
archive-reason-file-missing = le fichier { $file } n'est pas dans l'archive
archive-reason-unreadable = le fichier n'a pas pu être lu : { $detail }
archive-reason-reparse-point = { $file } est atteint par un lien symbolique ou une jonction, et une archive ne contient que des fichiers ordinaires
archive-reason-changed = ce n'est pas le fichier qui a été empaqueté : son SHA256 est { $actual } et le manifeste note { $expected }
archive-reason-pin-mismatch = le fichier ne correspond pas à l'empreinte que fixe le catalogue : son SHA256 est { $actual } et le catalogue fixe { $expected }
archive-reason-bad-signature = le fichier n'est pas un installeur : ses premiers octets disent que c'est { $found }
archive-download-failed = Impossible de récupérer l'installeur de { $app }, donc rien n'a été écrit : { $detail }
archive-destination-not-empty = { $path } n'est pas vide. Empaquetez dans un dossier qui n'existe pas encore, ou dans un dossier vide.
archive-manifest-missing = Il n'y a pas de manifeste dans { $path } : ce dossier n'est pas une archive écrite par "winforge pack", ou son écriture a été interrompue.
archive-manifest-format = Le manifeste de l'archive est au format { $found }, et cette version lit les formats { $min } à { $expected }.

## Les codes de sortie dans l'aide, une erreur d'utilisation, et un fichier d'amorçage modifié

cli-help-exit-codes =
    Codes de sortie :
      0  La commande a fait ce qui était demandé.
      1  La commande a échoué, ou une installation ou un retrait s'est terminé sur un problème.
      2  La ligne de commande n'a pas été comprise.
      3  Le plan demande l'autorisation administrateur et cette exécution ne l'a pas.
      4  Il reste quelque chose à faire à la main, par exemple
         une commande de désinstallation à lancer.
      5  On vous a demandé de confirmer et vous ne l'avez pas fait.
      6  Le plan demande un programme que cet ordinateur n'a pas, comme winget.
      7  L'exécution n'a pas tenté tout ce qui lui était demandé : une installation ou
         une mise à jour qui a laissé un état de reprise contenant du travail, ou un
         retrait qui a laissé des entrées non tentées. Un second Ctrl+C arrête le
         processus aussitôt avec ce code.

    Un échec n'est jamais masqué : quand plusieurs cas s'appliquent, 1 l'emporte sur 7, et 7 sur 4.
cli-usage-error = Erreur : { $message }
cli-usage-unknown-argument = { $argument } n'est pas attendu ici
cli-usage-unknown-command = la commande { $command } n'est pas connue
cli-usage-invalid-value = la valeur "{ $value }" n'est pas valide pour { $argument }
cli-usage-accepted-values = valeurs acceptées : { $values }
cli-usage-missing = il manque sur la ligne de commande : { $arguments }
cli-usage-conflict = { $argument } ne peut pas être utilisé avec { $other }
cli-usage-suggestion = Vouliez-vous dire { $suggestion } ?
cli-usage-other = la ligne de commande n'a pas été comprise
cli-usage-more = Lancez "winforge --help" pour la liste des commandes et des options.
bootstrap-cause-changed = le fichier a changé après son téléchargement

## Verrou d'exécution, archive hors ligne lancée par un double-clic, console qui attend

error-run-busy = Une autre exécution de WinForge est en cours pour ce compte. Attendez qu'elle se termine, puis relancez celle-ci.
portable-archive-refused = Ce dossier est une archive hors ligne, et un double-clic ne l'utilise pas. Ouvrez une invite de commandes et tapez :
portable-archive-command = "{ $program }" install --from "{ $folder }"
portable-archive-command-powershell = Dans PowerShell : & "{ $program }" install --from "{ $folder }"
profile-about-base = Le minimum pour tout PC : les runtimes Visual C++ et .NET, Java, un navigateur, un lecteur multimédia, un outil d'archivage, Notepad++ et PowerToys ; les outils de diagnostic sont proposés mais non cochés.
profile-about-office = Base, plus des outils bureautiques open source : LibreOffice et Thunderbird cochés ; la suite ArtCraft et des outils créatifs et PDF open source sont proposés, ainsi que Microsoft 365 pour les foyers qui ont un abonnement.
profile-about-gaming = Base, plus les lanceurs Steam et Epic Games ; les autres boutiques de jeux et l'enregistrement vidéo sont proposés.
profile-about-enterprise = Base, plus des outils de conformité, une configuration renforcée et des utilitaires de gestion informatique.
profile-about-personnel = Geek, développement et IA : Git, VS Code, Python, Node.js LTS, PowerShell 7, Everything et LM Studio cochés ; les conteneurs, les assistants IA et les outils réseau et de diagnostic sont proposés.

cli-command-profiles-save = Enregistre une sélection comme profil à vous, ou remplace un profil enregistré. La sélection est le profil donné avec --from plus les applications listées, moins celles nommées avec --without. Avec --update et sans --from, elle part des applications que le profil enregistré coche déjà.
cli-command-profiles-rename = Donne un autre nom à un profil enregistré.
cli-command-profiles-delete = Supprime un profil enregistré. Une confirmation est demandée sauf avec --yes ; sans terminal pour répondre, c'est un non.
cli-arg-profiles-save-name = Le nom sous lequel enregistrer le profil. Lettres minuscules, chiffres, tirets et points seulement. Un nom fourni avec le programme est refusé.
cli-arg-profiles-save-from = Un profil dont reprendre la sélection : un nom de profil fourni ou enregistré, ou un fichier de profil.
cli-arg-profiles-save-apps = Applications à ajouter à la sélection.
cli-arg-profiles-save-without = Applications à retirer de la sélection. À placer après les autres, car cette option prend tous les mots qui suivent.
cli-arg-profiles-save-description = La ligne qui dit à qui s'adresse le profil. Par défaut : celle du profil donné avec --from, ou, avec --update, celle qui est déjà enregistrée.
cli-arg-profiles-save-update = Remplace le profil enregistré de ce nom, qui doit exister, au lieu d'en créer un nouveau. Sans --from, les applications qu'il coche déjà sont gardées et celles listées s'y ajoutent.
cli-arg-profiles-rename-old = Le nom du profil enregistré.
cli-arg-profiles-rename-new = Le nom qu'il doit avoir.
cli-arg-profiles-delete-name = Le nom du profil enregistré. Un fichier enregistré illisible se supprime par le nom de son dossier.
cli-arg-profiles-delete-yes = Ne pas demander de confirmation.

table-header-origin = Origine
profiles-origin-shipped = fourni
profiles-origin-overlay = dossier de catalogue
profiles-origin-user = enregistré
profiles-problem = { $name } ({ $path }) est inutilisable : { $problem }
profiles-problem-unknown-apps = il coche des applications que ce catalogue n'a pas : { $apps }
profiles-problem-empty = il ne coche ni application ni réglage
profiles-saved =
    { $path } enregistré : le profil { $name } contient { $apps ->
        [one] { $apps } application
       *[other] { $apps } applications
    } et { $settings ->
        [one] { $settings } réglage
       *[other] { $settings } réglages
    }.
profiles-saved-per-user = { $app } est installée uniquement pour le compte qui lance WinForge : les autres comptes de cet ordinateur ne l'auront pas.
profiles-renamed = Le profil { $old } s'appelle maintenant { $new } : { $path }
profiles-delete-confirm = Supprimer le profil { $name } ({ $path }) ? { $hint }
profiles-delete-declined = Annulé. Rien n'a été supprimé.
profiles-deleted = Profil { $name } supprimé : { $path }

error-store-reserved = "{ $name }" est un nom que Windows réserve aux périphériques : il ne peut pas nommer un profil.
error-store-taken-shipped = Le nom "{ $name }" appartient à un profil fourni avec le programme. Choisissez-en un autre.
error-store-taken-overlay = Le nom "{ $name }" appartient à un profil du dossier de catalogue. Choisissez-en un autre.
error-store-taken-user = Un profil enregistré s'appelle déjà "{ $name }" : { $path }. Choisissez un autre nom, ou passez --update pour le remplacer.
error-store-taken-user-rename = Un profil enregistré s'appelle déjà "{ $name }" : { $path }. Choisissez un autre nom.
error-store-folder-exists = Le dossier { $path } existe déjà et on n'écrit pas dedans. Choisissez un autre nom.
error-store-not-found = Aucun profil enregistré ne s'appelle "{ $name }". "winforge profiles" les liste.
error-store-ambiguous = Plusieurs profils enregistrés s'appellent "{ $name }" : { $files }. Supprimez ou renommez les autres à la main.
error-store-changed = Le fichier { $path } a changé depuis sa lecture. Rien n'a été écrit ; relancez la commande.
error-store-empty = Le profil ne cocherait ni application ni réglage. Rien n'a été écrit.
error-store-io = Impossible d'accéder à { $path } : { $detail }
error-store-serialize = Le profil n'a pas pu être transformé en fichier : { $detail }
error-profile-in-both = "{ $name }" est à la fois un profil du catalogue et un profil enregistré ({ $path }) : on ne sait pas lequel est visé. Renommez le profil enregistré, ou passez le chemin du fichier.
