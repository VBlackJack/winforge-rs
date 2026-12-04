# Copyright 2026 Julien Bombled
# Licensed under the Apache License, Version 2.0. See LICENSE.
#
# Les identifiants suivent <zone>-<objet>-<detail>. Fluent n'accepte pas de point dans un
# identifiant de message : le tiret remplace le point de la spécification.

window-title = WinForge

# La liste des quatre endroits, à gauche.
nav-title = WinForge
nav-applications = Applications
nav-plan = Plan
nav-progress = Progression
nav-afterwards = Résultat
nav-current = > { $label }
chooser-current = > { $label }

# Applications.
apps-search-placeholder = Rechercher une application
apps-profile-label = Profil :
apps-profile-nothing = Aucun
apps-category-all = Toutes ({ $count })
apps-category-entry = { $name } ({ $count })
apps-detecting = Vérification de ce qui est installé sur cet ordinateur...
apps-none-found = Aucune application ne correspond.
apps-selected-count =
    { $count ->
        [0] Aucune application cochée
        [one] 1 application cochée
       *[other] { $count } applications cochées
    }
apps-review-plan = Voir le plan
profile-origin-user = { $name } (enregistré par vous)
profile-origin-portable = { $name } (de ce dossier)
profile-saved-description = Une sélection enregistrée par WinForge.

status-installed = Déjà installée.
status-installed-version = Déjà installée, version { $version }.
unavailable-cannot-detect = Indisponible : ce programme ne sait pas encore vérifier si elle est déjà installée ici.
unavailable-excluded = Indisponible : elle n'est pas prévue pour ce type d'ordinateur.
unavailable-no-source = Indisponible : aucun moyen de l'installer automatiquement n'existe encore.
unavailable-cannot-run-silently = Indisponible : son installateur ne peut pas s'exécuter sans fenêtre, elle ne peut donc pas être installée automatiquement.
access-ticked = Cochée.
access-not-ticked = Non cochée.

# Les catégories viennent du catalogue. Une catégorie sans ligne ici s'affiche d'après son identifiant.
category-name-utility = Utilitaires
category-name-media = Multimédia
category-name-development = Développement
category-name-ai = Intelligence artificielle
category-name-diagnostic = Diagnostic
category-name-productivity = Productivité
category-name-network = Réseau
category-name-support = Assistance
category-name-system = Système
category-name-security = Sécurité
category-name-communication = Communication
category-name-gaming = Jeux
category-name-cloud-storage = Stockage en ligne
category-name-configuration = Configuration
category-name-browser = Navigateurs
category-name-virtualization = Virtualisation
category-name-compression = Compression
category-name-recording = Enregistrement
category-name-3d-print = Impression 3D
category-name-recovery = Récupération

# D'où vient une application.
source-winget = winget
source-chocolatey = Chocolatey
source-store = Microsoft Store
source-direct = téléchargement chez l'éditeur
source-feature = fonctionnalité Windows

# Plan.
plan-heading = Plan
plan-building = Vérification de ce qui est installé et construction du plan...
plan-failed = Le plan n'a pas pu être construit : { $detail }
plan-summary = { $install } à installer, { $skip } ignorées
plan-nothing = Il n'y a rien à installer : tout ce qui est choisi est déjà installé ou ne peut pas être installé d'ici.
plan-admin-needed = Cette exécution demandera une fois l'autorisation administrateur, avant de commencer.
plan-admin-not-needed = Cette exécution n'a pas besoin de l'autorisation administrateur.
plan-admin-already = Cette exécution a besoin de l'autorisation administrateur, et WinForge l'a déjà.
plan-back = Retour aux applications
plan-install =
    Installer { $count ->
        [one] 1 application
       *[other] { $count } applications
    }
plan-word-install = Installer
plan-word-skip = Ignorée
plan-op-title = { $index }. { $name } - { $source }
plan-op-required-by = Ajoutée parce que { $by } en a besoin : { $reason }
plan-op-per-user = Installée pour votre compte seulement, sans autorisation administrateur.
plan-op-needs-admin = Demande l'autorisation administrateur.

# Pourquoi une application est laissée de côté dans un plan.
skip-already-present = Déjà installée.
skip-already-present-version = Déjà installée, version { $version }.
skip-no-source = Aucun moyen de l'installer automatiquement n'existe encore.
skip-cannot-run-silently = Son installateur ne peut pas s'exécuter sans fenêtre.
skip-cannot-detect = Ce programme ne sait pas encore vérifier si elle est déjà installée ici, elle est donc laissée de côté.
skip-excluded = Elle n'est pas prévue pour ce type d'ordinateur.
skip-not-in-catalog = Elle n'est pas dans le catalogue.
skip-not-installed = Elle n'est pas installée, il n'y a donc rien à mettre à jour.
skip-no-update-offered = Aucune mise à jour n'est proposée pour elle.
skip-presence-disputed = Ce programme ne la trouve pas, mais winget la signale installée avec une version plus récente proposée. Le désaccord est signalé, pas tranché.

# Progression.
progress-heading = Installation
progress-no-run = Rien n'est en cours.
progress-summary = { $done } sur { $total } terminées
progress-summary-failed = { $done } sur { $total } terminées, { $failed } en échec
progress-summary-unverified = { $summary }, { $count } non vérifiées
progress-stages-note = Plusieurs téléchargements peuvent avoir lieu en même temps. Les installations se font une par une : au plus une application affiche Installation.
progress-cancel = Arrêter après l'installation en cours
progress-stopping = Arrêt après l'installation en cours
progress-stopping-left =
    { $count ->
        [0] Plus rien n'attend.
        [one] 1 application ne sera pas installée.
       *[other] { $count } applications ne seront pas installées.
    }
progress-see-afterwards = Voir le résultat
progress-row-title = { $name } - { $source }
progress-log-show = Afficher le journal
progress-log-hide = Masquer le journal

state-waiting = En attente
state-downloading = Téléchargement
state-downloaded = Téléchargée, en attente d'installation
state-installing = Installation
state-installing-note = L'installateur s'exécute. Il n'indique aucune progression, il n'y a donc pas de barre.
state-retrying = Attente avant un nouvel essai ({ $attempt } sur { $of })
state-checking = Vérification de l'installation
state-checking-note = Nouvelle recherche, vérification { $attempt }.
state-download-failed = Téléchargement échoué
state-not-attempted = Non installée

download-of = { $done } sur { $total }
download-unknown-size = { $done } téléchargés, taille totale non annoncée

size-bytes = { $value } o
size-kilobytes = { $whole },{ $fraction } Kio
size-megabytes = { $whole },{ $fraction } Mio
size-gigabytes = { $whole },{ $fraction } Gio

# Résultats, d'abord en un mot.
outcome-installed = Installée
outcome-already-present = Déjà présente
outcome-restart-needed = Installée, redémarrage nécessaire
outcome-failed = Échec
outcome-skipped = Ignorée
outcome-updated = Mise à jour effectuée
outcome-updated-restart-needed = Mise à jour effectuée, redémarrage nécessaire
outcome-update-did-not-move = Version inchangée
outcome-update-moved-backwards = Version plus ancienne
outcome-update-not-detected = Introuvable ensuite
outcome-update-unverified = Non vérifiée
outcome-version = Version { $version }.
failure-not-detected = L'installateur a dit avoir terminé (code { $code }), mais l'application est introuvable ensuite.
failure-update-did-not-move = La mise à jour a tourné, mais la version n'a pas bougé : { $before } avant, { $after } après, ce qui n'est pas une version plus récente.
failure-update-not-detected = La mise à jour a tourné, mais l'application est introuvable ensuite.
failure-update-not-detected-before = La mise à jour a tourné et la version { $before } a été lue avant, mais l'application est introuvable ensuite.
failure-update-moved-backwards = La version lue est passée de { $from } à la plus ancienne { $to } après la mise à jour.
detail-updated = Mise à jour de la version { $from } vers la version { $to }.
detail-updated-pending-restart-none = winget a signalé la mise à jour. Aucune version n'a pu être lue avant ni après, et la nouvelle version ne peut pas être lue avant le redémarrage de l'ordinateur. Redémarrez pour terminer.
detail-updated-pending-restart-before = winget a signalé la mise à jour. La version { $before } a été lue avant et aucune après, et la nouvelle version ne peut pas être lue avant le redémarrage de l'ordinateur. Redémarrez pour terminer.
detail-updated-pending-restart-after = winget a signalé la mise à jour. Aucune version n'a été lue avant et { $after } après, et la nouvelle version ne peut pas être lue avant le redémarrage de l'ordinateur. Redémarrez pour terminer.
detail-updated-pending-restart-moved = winget a signalé la mise à jour et la version { $before } est devenue { $after }. Redémarrez pour terminer.
detail-updated-pending-restart-both = winget a signalé la mise à jour. La version { $before } a été lue avant et { $after } après, et la nouvelle version ne peut pas être lue avant le redémarrage de l'ordinateur. Redémarrez pour terminer.
detail-update-unverified-none = La mise à jour a tourné, mais aucune version n'a pu être lue avant ni après, donc on ne sait pas si elle a fonctionné.
detail-update-unverified-before = La mise à jour a tourné. La version { $before } a été lue avant et aucune après, donc on ne sait pas si elle a fonctionné.
detail-update-unverified-after = La mise à jour a tourné. Aucune version n'a été lue avant et { $after } après, donc on ne sait pas si elle a fonctionné.
detail-update-unverified-blocker = La mise à jour a tourné, mais la détection n'a pas pu regarder ensuite ({ $blocker }), donc on ne sait pas si elle a fonctionné.
detail-update-unverified-blocker-before = La mise à jour a tourné et la version { $before } a été lue avant, mais la détection n'a pas pu regarder ensuite ({ $blocker }), donc on ne sait pas si elle a fonctionné.
detail-update-unverified-both = La mise à jour a tourné, mais les versions lues, { $before } avant et { $after } après, ne se comparent pas, donc on ne sait pas si elle a fonctionné.
failure-with-code = { $cause } (code { $code }). { $detail }
failure-no-code = { $cause } { $detail }
failure-class-restart-started = L'installateur a redémarré l'ordinateur.
failure-class-already-running = Une autre installation était déjà en cours.
failure-class-closed = L'installateur a été fermé avant la fin.
failure-class-another-version = Une version différente est déjà installée.
failure-class-no-applicable-upgrade = winget n'a trouvé aucune mise à jour applicable.
failure-class-no-installed-package = winget ne voit pas cette application comme installée, ce n'est donc pas le paquet que ce programme croit installé.
failure-class-error = L'installateur a signalé une erreur.

# Le journal.
log-started = Exécution démarrée, { $total } à faire.
log-download-started = { $name } : téléchargement démarré.
log-download-finished = { $name } : téléchargée, { $size }.
log-download-failed = { $name } : téléchargement échoué. { $detail }
log-installing = { $name } : installation en cours.
log-retrying = { $name } : une autre installation était en cours, nouvel essai ({ $attempt } sur { $of }).
log-checking = { $name } : nouvelle recherche, vérification { $attempt }.
log-notice = { $name } : { $detail }
log-finished = { $name } : { $word }. { $detail }
log-ended-completed = L'exécution est terminée.
log-ended-cancelled = L'exécution s'est arrêtée à votre demande.
log-ended-restart = L'exécution s'est arrêtée parce qu'un installateur a lancé un redémarrage.
log-ended-aborted = L'exécution n'a pas pu continuer : { $detail }

# Résultat.
after-heading = Résultat
after-no-run = Rien n'a encore été exécuté.
after-summary = { $installed } installées, { $present } déjà présentes, { $failed } en échec
after-summary-update = { $updated } mises à jour, { $unverified } non vérifiées, { $failed } en échec
after-restart-pending = Redémarrez votre ordinateur pour terminer : certaines installations l'exigent.
after-restart-pending-update = Redémarrez votre ordinateur pour terminer : certaines mises à jour l'exigent.
after-cancelled =
    Vous avez arrêté l'exécution. { $count ->
        [one] 1 application n'a
       *[other] { $count } applications n'ont
    } pas été installée(s).
after-restart-started =
    Un installateur a lancé un redémarrage, l'exécution s'est donc arrêtée. { $count ->
        [0] Il ne restait rien à faire.
        [one] Il reste 1 application à installer.
       *[other] Il reste { $count } applications à installer.
    } Relancez WinForge après le redémarrage : il propose ce qui reste, et ce qui est déjà installé est ignoré.
after-aborted =
    L'exécution n'a pas pu continuer : { $detail } { $count ->
        [one] 1 application n'a
       *[other] { $count } applications n'ont
    } pas été installée(s).
after-warning = Avertissement : { $detail }
after-not-attempted = Non tentée : l'exécution s'est arrêtée avant.
after-group-failed = En échec ({ $count })
after-group-installed = Installées ({ $count })
after-group-present = Déjà présentes ({ $count })
after-group-updated = Mises à jour ({ $count })
after-group-unverified = Non vérifiées ({ $count })
after-group-left-out = Non installées ({ $count })
after-group-left-out-update = Laissées de côté par l'exécution ({ $count })
after-save-profile = Enregistrer cette sélection comme profil
after-open-receipt = Ouvrir le reçu
after-start-over = Choisir d'autres applications

# Messages au-dessus d'une page.
banner-profile-unreadable = Le profil { $path } n'a pas pu être utilisé : { $detail }. Choisissez plutôt des applications ci-dessous.
banner-profile-empty = Le profil { $path } ne coche aucune application. Choisissez plutôt des applications ci-dessous.
banner-profile-saved = Enregistré sous { $path }. Placez ce fichier à côté du programme et transmettez le dossier.
banner-resume-interrupted =
    { $count ->
        [one] Une exécution précédente s'est arrêtée avant la fin de son plan. 1 application reste à installer.
       *[other] Une exécution précédente s'est arrêtée avant la fin de son plan. { $count } applications restent à installer.
    }
banner-resume-open = Ouvrir le plan pour elles
banner-resume-dismiss = Plus tard
banner-resume-update-unsupported =
    { $count ->
        [one] Une exécution de mises à jour s'est arrêtée avant la fin de son plan. 1 application reste à mettre à jour. Cette fenêtre ne peut pas reprendre une exécution de mises à jour, et l'exécution enregistrée est laissée telle quelle. Pour la terminer, lancez "winforge update { $ids }" dans un terminal.
       *[other] Une exécution de mises à jour s'est arrêtée avant la fin de son plan. { $count } applications restent à mettre à jour. Cette fenêtre ne peut pas reprendre une exécution de mises à jour, et l'exécution enregistrée est laissée telle quelle. Pour la terminer, lancez "winforge update { $ids }" dans un terminal.
    }
banner-show-folder = Afficher le dossier
banner-save-failed = La sélection n'a pas pu être enregistrée : { $detail }
banner-open-failed = Impossible de l'ouvrir : { $detail }
banner-elevation-failed = L'autorisation administrateur n'a pas été donnée : { $detail }. Rien n'a été installé.

# Les causes typées que rapporte le coeur, une phrase chacune. Les phrases propres à la fenêtre,
# plus haut, restent courtes ; celles-ci nomment la cause précise pour une surface qui la veut.
cause-detection-command = La détection par exécution d'une commande n'est pas encore implémentée.
cause-detection-store-app = La détection d'un paquet du Store n'est pas encore implémentée.
cause-detection-windows-feature = La détection d'une fonctionnalité facultative de Windows n'est pas encore implémentée.
cause-detection-no-candidate = La règle de fichier n'indique aucun emplacement à examiner.
cause-detection-too-many-wildcards = Le chemin { $path } contient plus d'un caractère générique, et un seul * est accepté.
cause-detection-leaves-known-folder = Le chemin { $path } sort de son dossier connu.
cause-detection-missing-environment = La variable d'environnement { $variable } n'est pas définie.
cause-detection-path-unreadable = Impossible d'examiner { $path } : { $detail }
cause-detection-registry-unreadable = Impossible de lire la clé de registre { $key } : { $detail }
cause-detection-other = { $detail }
cause-unattended-response-file-required = InstallShield exige un fichier de réponses enregistré avec /r et rejoué avec /s /f1.
cause-unattended-deployed-by-package-manager = Un paquet MSIX est déployé par le gestionnaire de paquets, il ne s'exécute pas.
cause-unattended-family-not-recorded = Le catalogue n'indique pas de quelle famille d'installateur il s'agit.
cause-unattended-needs-window = L'installateur ne peut pas s'exécuter sans fenêtre.
