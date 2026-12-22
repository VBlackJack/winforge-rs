# Copyright 2026 Julien Bombled
# Licensed under the Apache License, Version 2.0. See LICENSE.
#
# Les identifiants suivent <zone>-<objet>-<detail>. Fluent n'accepte pas de point dans un
# identifiant de message : le tiret remplace le point de la spécification.

window-title = WinForge
window-failed =
    WinForge ne peut pas afficher sa fenêtre et doit se fermer.

    { $detail }

    Un fichier de diagnostic en dit peut-être plus : { $folder }
window-panicked =
    WinForge a rencontré une erreur dont il ne peut pas se remettre et doit se fermer.

    { $detail }

    Si une exécution était en cours, elle continue tant que ce message est ouvert. OK ferme WinForge : un installeur déjà lancé peut encore se terminer, sans être enregistré.

    Un fichier de diagnostic en dit peut-être plus : { $folder }
window-panic-unknown = L'erreur ne portait aucune description.
window-catalog-failed =
    WinForge ne peut pas lire sa liste d'applications et doit se fermer.

    { $detail }

    Un fichier de diagnostic en dit peut-être plus : { $folder }

# La liste des endroits, à gauche.
nav-title = WinForge
nav-applications = Applications
nav-plan = Plan
nav-progress = Progression
nav-afterwards = Résultat
nav-disabled-note = Une entrée grisée n'a encore rien à montrer, ou ne peut pas s'ouvrir pendant une exécution.

# Applications.
apps-search-placeholder = Rechercher une application
apps-profile-label = Profil :
apps-profile-nothing = Aucun (tout décocher)
apps-category-all = Toutes ({ $count })
apps-category-entry = { $name } ({ $count })
apps-category-folded = Catégorie : { $choice }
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
profile-origin-handoff = { $name } (la sélection que vous avez approuvée)
profile-saved-description = Une sélection enregistrée par WinForge.

status-installed = Déjà installée.
status-installed-version = Déjà installée, version { $version }.
unavailable-cannot-detect = Indisponible : WinForge ne sait pas encore vérifier si elle est déjà installée ici.
unavailable-cannot-detect-unknown = Indisponible : WinForge a lu une règle de détection qu'il ne connaît pas, donc il ne peut pas vérifier si elle est déjà installée ici.
unavailable-excluded = Indisponible : elle n'est pas prévue pour ce type d'ordinateur.
unavailable-no-source = Indisponible : aucun moyen de l'installer automatiquement n'existe encore.
unavailable-cannot-run-silently = Indisponible : son installeur ne peut pas s'exécuter sans fenêtre, elle ne peut donc pas être installée automatiquement.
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
plan-building-elevated = WinForge, lancé en administrateur, reconstruit le plan que vous avez approuvé. L'installation démarrera d'elle-même.
plan-checking-tools = Vérification des outils dont ce plan a besoin sur cet ordinateur...
plan-failed = Le plan n'a pas pu être construit : { $detail }
plan-summary =
    { $install } à installer, { $skip ->
        [one] { $skip } ignorée
       *[other] { $skip } ignorées
    }
plan-nothing = Il n'y a rien à installer : tout ce qui est choisi est déjà installé ou ne peut pas être installé d'ici.
plan-admin-needed = Cette exécution demandera une fois l'autorisation administrateur, avant de commencer. Si ce compte n'est pas administrateur, Windows demandera le mot de passe d'un compte administrateur. Dès que vous appuyez sur le bouton, WinForge se ferme puis se rouvre en administrateur : cette fenêtre disparaît un instant. Le plan est reconstruit dans la nouvelle fenêtre, et l'exécution démarre toute seule si rien n'a changé.
plan-admin-not-needed = Cette exécution n'a pas besoin de l'autorisation administrateur.
plan-admin-already = Cette exécution a besoin de l'autorisation administrateur, et WinForge l'a déjà.
plan-back = Retour aux applications
plan-install =
    Installer { $count ->
        [0] 0 application
        [one] 1 application
       *[other] { $count } applications
    }
plan-word-install = Installer
plan-word-skip = Ignorée
plan-group-skipped = Ignorées ({ $count })
plan-op-title = { $index }. { $name } - { $source }
plan-op-required-by = Ajoutée parce que { $by } en a besoin : { $reason }
plan-left-for-unelevated =
    { $count ->
        [one] Laissée pour une exécution sans l'autorisation administrateur : cette fenêtre de WinForge a été lancée en administrateur, et cette application ne s'installe que pour un seul compte, depuis ce compte et sans cette autorisation. Quand cette exécution est finie, relancez WinForge normalement (pas avec "Exécuter en tant qu'administrateur"), cochez-la de nouveau et appuyez sur le bouton d'installation.
       *[other] Laissées pour une exécution sans l'autorisation administrateur : cette fenêtre de WinForge a été lancée en administrateur, et ces { $count } applications ne s'installent que pour un seul compte, depuis ce compte et sans cette autorisation. Quand cette exécution est finie, relancez WinForge normalement (pas avec "Exécuter en tant qu'administrateur"), cochez-les de nouveau et appuyez sur le bouton d'installation.
    }
plan-will-leave-for-unelevated =
    { $count ->
        [one] Sera laissée pour une exécution sans l'autorisation administrateur : WinForge se relance en administrateur pour cette exécution et n'installera pas cette application, qui ne s'installe que pour un seul compte. Quand cette exécution est finie, relancez WinForge normalement (pas avec "Exécuter en tant qu'administrateur"), cochez-la de nouveau et appuyez sur le bouton d'installation.
       *[other] Seront laissées pour une exécution sans l'autorisation administrateur : WinForge se relance en administrateur pour cette exécution et n'installera pas ces { $count } applications, qui ne s'installent que pour un seul compte. Quand cette exécution est finie, relancez WinForge normalement (pas avec "Exécuter en tant qu'administrateur"), cochez-les de nouveau et appuyez sur le bouton d'installation.
    }
plan-op-left-out = Laissée pour une exécution sans l'autorisation administrateur.
plan-op-will-be-left-out = Sera laissée pour une exécution sans l'autorisation administrateur.
plan-op-per-user = Installée uniquement pour le compte qui lance WinForge : les autres comptes de cet ordinateur ne l'auront pas.
plan-op-needs-admin = Demande l'autorisation administrateur.

# Pourquoi une application est laissée de côté dans un plan.
skip-already-present = Déjà installée.
skip-already-present-version = Déjà installée, version { $version }.
skip-no-source = Aucun moyen de l'installer automatiquement n'existe encore.
skip-cannot-run-silently = Son installeur ne peut pas s'exécuter sans fenêtre.
skip-cannot-detect = WinForge ne sait pas encore vérifier si elle est déjà installée ici, elle est donc laissée de côté.
skip-excluded = Elle n'est pas prévue pour ce type d'ordinateur.
skip-not-in-catalog = Elle n'est pas dans le catalogue.
skip-not-installed = Elle n'est pas installée, il n'y a donc rien à mettre à jour.
skip-no-update-offered = Aucune mise à jour n'est proposée pour elle.
skip-presence-disputed = WinForge ne la trouve pas, mais winget la signale installée avec une version plus récente proposée. Le désaccord est signalé, pas tranché.
skip-unknown = WinForge a lu une raison qu'il ne connaît pas.

# Progression.
progress-heading = Installation
progress-no-run = Rien n'est en cours.
progress-summary =
    { $done ->
        [one] { $done } application terminée
       *[other] { $done } applications terminées
    } sur { $total }
progress-summary-failed =
    { $done ->
        [one] { $done } application terminée
       *[other] { $done } applications terminées
    } sur { $total }, { $failed } en échec
progress-summary-unverified =
    { $summary }, { $count ->
        [one] { $count } non vérifiée
       *[other] { $count } non vérifiées
    }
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
state-installing-note = L'installeur s'exécute. Il n'indique aucune progression, il n'y a donc pas de barre.
state-retrying = Attente avant un nouvel essai ({ $attempt } sur { $of })
state-checking = Vérification de l'installation
state-checking-note = Nouvelle recherche, vérification { $attempt }.
state-download-failed = Téléchargement échoué
state-not-attempted = Non tentée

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
failure-not-detected = L'installeur a dit avoir terminé (code { $code }), mais l'application est introuvable ensuite.
failure-update-did-not-move = La mise à jour s'est exécutée, mais la version n'a pas bougé : { $before } avant, { $after } après, ce qui n'est pas une version plus récente.
failure-update-not-detected = La mise à jour s'est exécutée, mais l'application est introuvable ensuite.
failure-update-not-detected-before = La mise à jour s'est exécutée et la version { $before } a été lue avant, mais l'application est introuvable ensuite.
failure-update-moved-backwards = La version lue est passée de { $from } à la plus ancienne { $to } après la mise à jour.
detail-updated = Mise à jour de la version { $from } vers la version { $to }.
detail-updated-pending-restart-none = winget a signalé la mise à jour. Aucune version n'a pu être lue avant ni après, et la nouvelle version ne peut pas être lue avant le redémarrage de l'ordinateur. Redémarrez pour terminer.
detail-updated-pending-restart-before = winget a signalé la mise à jour. La version { $before } a été lue avant et aucune après, et la nouvelle version ne peut pas être lue avant le redémarrage de l'ordinateur. Redémarrez pour terminer.
detail-updated-pending-restart-after = winget a signalé la mise à jour. Aucune version n'a été lue avant et { $after } après, et la nouvelle version ne peut pas être lue avant le redémarrage de l'ordinateur. Redémarrez pour terminer.
detail-updated-pending-restart-moved = winget a signalé la mise à jour et la version { $before } est devenue { $after }. Redémarrez pour terminer.
detail-updated-pending-restart-both = winget a signalé la mise à jour. La version { $before } a été lue avant et { $after } après, et la nouvelle version ne peut pas être lue avant le redémarrage de l'ordinateur. Redémarrez pour terminer.
detail-update-unverified-none = La mise à jour s'est exécutée, mais aucune version n'a pu être lue avant ni après, donc on ne sait pas si elle a fonctionné.
detail-update-unverified-before = La mise à jour s'est exécutée. La version { $before } a été lue avant et aucune après, donc on ne sait pas si elle a fonctionné.
detail-update-unverified-after = La mise à jour s'est exécutée. Aucune version n'a été lue avant et { $after } après, donc on ne sait pas si elle a fonctionné.
detail-update-unverified-blocker = La mise à jour s'est exécutée, mais la détection n'a pas pu regarder ensuite, donc on ne sait pas si elle a fonctionné. { $blocker }
detail-update-unverified-blocker-before = La mise à jour s'est exécutée et la version { $before } a été lue avant, mais la détection n'a pas pu regarder ensuite, donc on ne sait pas si elle a fonctionné. { $blocker }
detail-update-unverified-both = La mise à jour s'est exécutée, mais les versions lues, { $before } avant et { $after } après, ne se comparent pas, donc on ne sait pas si elle a fonctionné.
failure-with-code = { $cause } (code { $code }). { $detail }
failure-class-restart-started = L'installeur a redémarré l'ordinateur.
failure-class-already-running = Une autre installation était déjà en cours.
failure-class-closed = L'installeur a été fermé avant la fin.
failure-class-another-version = Une version différente est déjà installée.
failure-class-no-applicable-upgrade = winget n'a trouvé aucune mise à jour applicable.
failure-class-no-installed-package = winget ne voit pas cette application comme installée, ce n'est donc pas le paquet que WinForge croit installé.
failure-class-error = L'installeur a signalé une erreur.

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
log-ended-restart = L'exécution s'est arrêtée parce qu'un installeur a lancé un redémarrage.
log-ended-aborted = L'exécution n'a pas pu continuer : { $detail }

# Résultat.
after-heading = Résultat
after-no-run = Rien n'a encore été exécuté.
after-summary =
    { $installed ->
        [one] { $installed } installée
       *[other] { $installed } installées
    }, { $present ->
        [one] { $present } déjà présente
       *[other] { $present } déjà présentes
    }, { $failed } en échec
after-summary-update =
    { $updated ->
        [one] { $updated } mise à jour
       *[other] { $updated } mises à jour
    }, { $unverified ->
        [one] { $unverified } non vérifiée
       *[other] { $unverified } non vérifiées
    }, { $failed } en échec
after-restart-pending = Redémarrez votre ordinateur pour terminer : certaines installations l'exigent.
after-restart-pending-update = Redémarrez votre ordinateur pour terminer : certaines mises à jour l'exigent.
after-cancelled =
    Vous avez arrêté l'exécution. { $count ->
        [one] 1 application n'a pas été installée.
       *[other] { $count } applications n'ont pas été installées.
    }
after-restart-started =
    Un installeur a lancé un redémarrage, l'exécution s'est donc arrêtée. { $count ->
        [0] Il ne restait rien à faire.
        [one] Il reste 1 application à installer.
       *[other] Il reste { $count } applications à installer.
    } Relancez WinForge après le redémarrage : il propose ce qui reste, et ce qui est déjà installé est ignoré.
after-aborted =
    L'exécution n'a pas pu continuer : { $detail } { $count ->
        [one] 1 application n'a pas été installée.
       *[other] { $count } applications n'ont pas été installées.
    }
after-warning = Avertissement : { $detail }
after-entry-restart-needed = Redémarrage nécessaire pour terminer.
after-left-for-unelevated =
    { $count ->
        [one] Laissée pour une exécution sans l'autorisation administrateur :
       *[other] Laissées pour une exécution sans l'autorisation administrateur ({ $count }) :
    }
after-left-for-unelevated-reason = Non installée ici : cette application ne s'installe que pour un seul compte, et cette fenêtre de WinForge a été lancée en administrateur. Relancez WinForge normalement (pas avec "Exécuter en tant qu'administrateur"), cochez-la de nouveau et appuyez sur le bouton d'installation.
after-not-attempted = Non tentée : l'exécution s'est arrêtée avant.
after-group-failed = En échec ({ $count })
after-group-installed = Installées ({ $count })
after-group-present = Déjà présentes ({ $count })
after-group-updated = Mises à jour ({ $count })
after-group-unverified = Non vérifiées ({ $count })
after-group-left-out = Non installées ({ $count })
after-group-left-out-update = Laissées de côté par l'exécution ({ $count })
after-save-profile = Enregistrer cette sélection comme profil
after-start-over = Choisir d'autres applications
after-start-over-update = Chercher de nouveau les mises à jour

# Messages au-dessus d'une page.
banner-profile-unreadable = Le profil { $path } n'a pas pu être utilisé : { $detail } Choisissez plutôt des applications ci-dessous.
banner-profile-empty = Le profil { $path } ne coche ni application ni réglage. Choisissez plutôt des applications ci-dessous.
banner-handoff-unreadable = WinForge s'est relancé avec le plan que vous avez approuvé, mais cette fenêtre n'a pas pu utiliser la sélection qui lui a été transmise ({ $path }) : { $detail } Rien n'a été installé ni mis à jour. Fermez cette fenêtre et relancez WinForge.
banner-handoff-empty = WinForge s'est relancé avec le plan que vous avez approuvé, mais cette fenêtre n'a pas pu utiliser la sélection qui lui a été transmise ({ $path }) : elle ne coche ni application ni réglage. Rien n'a été installé ni mis à jour. Fermez cette fenêtre et relancez WinForge.
banner-profile-saved = Enregistré sous { $path }. Placez ce fichier à côté de winforge-gui.exe et transmettez le dossier.
banner-resume-interrupted =
    { $count ->
        [one] Une exécution précédente s'est arrêtée avant la fin de son plan. 1 application reste à installer.
       *[other] Une exécution précédente s'est arrêtée avant la fin de son plan. { $count } applications restent à installer.
    }
banner-resume-also-damaged =
    { $damaged ->
        [one] Un autre état enregistré n'a pas pu être lu et n'est pas compté ici.
       *[other] { $damaged } autres états enregistrés n'ont pas pu être lus et ne sont pas comptés ici.
    }
banner-resume-damaged =
    { $count ->
        [one] Une exécution précédente a laissé un état enregistré qui n'a pas pu être lu : il n'y a donc rien à reprendre. { $detail }
       *[other] Des exécutions précédentes ont laissé { $count } états enregistrés qui n'ont pas pu être lus : il n'y a donc rien à reprendre. Le premier : { $detail }
    }
banner-resume-open = Ouvrir le plan pour elles
banner-resume-dismiss = Plus tard
banner-resume-forget = Ne plus proposer
banner-forget-another-run = Une autre exécution est en cours, rien n'a donc été modifié. Réessayez quand elle sera terminée.
banner-forget-failed = L'exécution enregistrée n'a pas pu être mise de côté : { $detail }
banner-resume-update-unsupported =
    { $count ->
        [one] Une exécution de mises à jour s'est arrêtée avant la fin de son plan. 1 application reste à mettre à jour. Cette fenêtre ne peut pas reprendre une exécution de mises à jour. Pour mettre à jour ce qui reste, ouvrez Mises à jour et appuyez sur "Chercher les mises à jour", ou lancez "winforge update { $ids }" dans un terminal. WinForge ne remarque pas que c'est fait : ce message revient tant que vous n'avez pas appuyé sur "Ne plus proposer".
       *[other] Une exécution de mises à jour s'est arrêtée avant la fin de son plan. { $count } applications restent à mettre à jour. Cette fenêtre ne peut pas reprendre une exécution de mises à jour. Pour mettre à jour ce qui reste, ouvrez Mises à jour et appuyez sur "Chercher les mises à jour", ou lancez "winforge update { $ids }" dans un terminal. WinForge ne remarque pas que c'est fait : ce message revient tant que vous n'avez pas appuyé sur "Ne plus proposer".
    }
banner-show-folder = Afficher le dossier
banner-save-failed = La sélection n'a pas pu être enregistrée : { $detail }
banner-open-failed = Impossible de l'ouvrir : { $detail }
banner-elevation-failed = L'autorisation administrateur n'a pas été donnée : { $detail } Rien n'a été installé. Pour réessayer, appuyez de nouveau sur le bouton d'installation et répondez "Oui" dans la fenêtre de Windows (elle peut demander un mot de passe administrateur).
banner-tool-missing = { $tool } n'est pas installé sur cet ordinateur, ou Windows ne le trouve pas pour votre compte. Il est nécessaire pour : { $applications }. Rien n'a été installé.
banner-tool-missing-winget = Pour l'ajouter, appuyez sur "Ouvrir la page d'installation de winget" ci-dessous, installez winget depuis cette page, puis revenez ici et appuyez de nouveau sur le bouton d'installation. Ou, dans un terminal ouvert en tant qu'administrateur, allez d'abord dans le dossier qui contient winforge.exe, puis tapez "{ $command }".
banner-tool-missing-winget-page = Ouvrir la page d'installation de winget
banner-tool-missing-other = Installez { $tool }, puis revenez appuyer à nouveau sur le bouton.
banner-plan-changed-since-approval = Le plan a changé entre le moment où il a été approuvé et celui où cette copie administrateur l'a reconstruit. Rien n'a été installé. Relisez-le et appuyez sur le bouton s'il correspond toujours à ce que vous voulez.
banner-elevation-not-prepared = L'invite administrateur n'a pas pu être demandée : { $detail } Rien n'a été installé.

# Les causes typées que rapporte le coeur, une phrase chacune. Les phrases propres à la fenêtre,
# plus haut, restent courtes ; celles-ci nomment la cause précise pour une surface qui la veut.
cause-detection-command = La détection par exécution d'une commande n'est pas encore implémentée.
cause-detection-store-app = Un paquet du Store n'a pas pu être vérifié : une liste de paquets enregistrés n'a pas pu être lue (la liste des paquets provisionnés demande l'autorisation administrateur).
cause-detection-windows-feature = La détection d'une fonctionnalité facultative de Windows n'est pas encore implémentée.
cause-detection-no-candidate = La règle de fichier n'indique aucun emplacement à examiner.
cause-detection-too-many-wildcards = Le chemin { $path } contient plus d'un caractère générique, et un seul * est accepté.
cause-detection-leaves-known-folder = Le chemin { $path } sort de son dossier connu.
cause-detection-missing-environment = La variable d'environnement { $variable } n'est pas définie.
cause-detection-path-unreadable = Impossible d'examiner { $path } : { $detail }
cause-detection-registry-unreadable = Impossible de lire la clé de registre { $key } : { $detail }
cause-detection-unsupported-platform = Cet inventaire lit le registre Windows et ne fonctionne que sous Windows.
cause-detection-other = { $detail }
cause-detection-failure-unknown = WinForge a lu une raison qu'il ne connaît pas.
cause-detection-obstacle-unknown = WinForge a lu une raison qu'il ne connaît pas.
cause-detection-blocker-unknown = WinForge a lu une raison qu'il ne connaît pas.
cause-unattended-response-file-required = InstallShield exige un fichier de réponses enregistré avec /r et rejoué avec /s /f1
cause-unattended-deployed-by-package-manager = un paquet MSIX est déployé par le gestionnaire de paquets, il ne s'exécute pas
cause-unattended-family-not-recorded = il n'y a aucune famille d'installeur que cette version puisse traiter
cause-unattended-needs-window = aucune raison plus précise n'est enregistrée

# Pourquoi une exécution s'est arrêtée, et ce qui a mal tourné à côté. Le moteur rapporte des
# causes typées ; chacune a sa phrase ici. Ce que dit un programme étranger (le système,
# l'analyseur, le réseau) s'affiche tel quel, entre parenthèses ou après deux points.
cause-run-ended-without-report = Elle s'est terminée sans dire ce qu'elle a fait.
cause-warning-receipt-not-saved = Le reçu n'a pas pu être enregistré. { $cause }
cause-warning-resume-state-not-saved = L'état nécessaire pour reprendre l'exécution n'a pas pu être enregistré. { $cause }
cause-file-not-found = { $head } : il n'existe pas.
cause-file-permission-denied = { $head } : l'accès est refusé.
cause-file-other = { $head } : { $detail }
cause-io-create = Impossible de créer { $path }
cause-io-save = Impossible d'enregistrer { $path }
cause-io-write = Impossible d'écrire dans { $path }
cause-io-list = Impossible de lister le contenu de { $path }
cause-io-mark-done = Impossible de marquer { $path } comme terminé
cause-io-read = Impossible de lire { $path }
cause-io-share = Impossible de partager { $path }
cause-io-open = Impossible d'ouvrir { $path }
cause-spawn-head = Impossible de démarrer { $program }
cause-json = Impossible de traiter { $path } : { $detail }
cause-json-at = Impossible de traiter { $path } : le texte est incorrect à la ligne { $line }, colonne { $column }. { $detail }
cause-tool-missing-winget = winget n'est pas installé ou n'est pas dans le PATH.
cause-tool-missing-choco = Chocolatey (choco) n'est pas installé ou n'est pas dans le PATH.
cause-tool-missing-uninstaller = Le programme de désinstallation enregistré dans ce reçu est introuvable.
cause-url-no-scheme = il n'y a ni http:// ni https:// devant
cause-url-unsupported-scheme = seuls http et https sont acceptés
cause-url-user-info = un nom d'utilisateur dans l'adresse n'est pas accepté
cause-url-ipv6-host = une adresse IPv6 n'est pas acceptée
cause-url-invalid-port = le port n'est pas un nombre de 0 à 65535
cause-url-no-host = elle ne désigne aucun hôte
content-kind-executable = exécutable Windows
content-kind-installer-package = paquet Windows Installer
content-kind-web-page = page web
content-kind-archive = archive ZIP
content-kind-unrecognised = contenu non reconnu
list-more = { $head }, { $next }
list-last = { $head } ou { $last }
list-last-and = { $head } et { $last }
cause-refusal-web-page = le serveur a répondu par une page web (Content-Type: { $media })
cause-refusal-text = le serveur a répondu par du texte (Content-Type: { $media })
cause-refusal-wrong-kind = le fichier n'est pas du type attendu (trouvé : { $found } ; attendu : { $expected })
cause-refusal-wrong-kind-media = le fichier n'est pas du type attendu (trouvé : { $found } ; attendu : { $expected } ; Content-Type: { $media })
cause-refusal-wrong-kind-open = le fichier n'est pas du type attendu (trouvé : { $found })
cause-refusal-wrong-kind-open-media = le fichier n'est pas du type attendu (trouvé : { $found } ; Content-Type: { $media })
duration-seconds =
    { $count ->
        [0] 0 seconde
        [one] 1 seconde
       *[other] { $count } secondes
    }
cause-engine-invalid-url = L'adresse de téléchargement { $url } a été refusée : { $reason }.
cause-engine-host-not-allowed = Téléchargement refusé : l'hôte { $host } (issu de { $url }) ne figure pas dans la liste des hôtes autorisés.
cause-engine-host-not-allowed-redirect = Téléchargement refusé : { $original } redirige vers { $url }, et l'hôte { $host } ne figure pas dans la liste des hôtes autorisés.
cause-engine-host-not-allowed-redirect-chain = Téléchargement refusé : { $original } subit une redirection, { $via } redirige vers { $url }, et l'hôte { $host } ne figure pas dans la liste des hôtes autorisés.
cause-engine-insecure-url = Téléchargement refusé : { $url } n'utilise pas HTTPS.
cause-engine-insecure-url-redirect = Téléchargement refusé : { $original } redirige vers { $url }, qui n'utilise pas HTTPS.
cause-engine-insecure-url-redirect-chain = Téléchargement refusé : { $original } subit une redirection, { $via } redirige vers { $url }, qui n'utilise pas HTTPS.
cause-engine-too-many-redirects =
    { $limit ->
        [0] Téléchargement refusé : { $url } redirige, et aucune redirection n'est suivie.
        [one] Téléchargement refusé : { $url } redirige plus d'une fois.
       *[other] Téléchargement refusé : { $url } redirige plus de { $limit } fois.
    }
cause-engine-http-status = Le serveur a répondu par le statut HTTP { $status } pour { $url }.
cause-engine-network = Impossible de télécharger { $url } : { $detail }
cause-engine-not-an-installer = Le fichier provenant de { $url } a été refusé : { $reason }.
cause-engine-too-large = Téléchargement refusé : { $url } dépasse { $limit }.
cause-engine-digest-mismatch = Le téléchargement depuis { $url } n'a pas l'empreinte SHA-256 fixée par le catalogue. Attendue : { $expected }, reçue : { $actual }.
cause-engine-timeout = { $program } ne s'est pas terminé en { $duration } et a été arrêté.
cause-engine-cannot-run-unattended = { $app_id } ne peut pas être installée sans fenêtre : { $obstacle }
cause-engine-receipt-format = { $path } a été écrit au format de reçu { $found }, et cette version lit les formats { $min } à { $expected }.
cause-engine-resume-format = { $path } a été écrit au format d'état enregistré { $found }, et cette version lit les formats { $min } à { $expected }.
cause-engine-artifact-changed = L'installeur { $path } a changé après son enregistrement : son empreinte était { $recorded } et est maintenant { $actual }, il n'est donc pas lancé.
cause-engine-no-driver = Aucun pilote d'installation ne gère cette source : { $source }.
cause-engine-missing-artifact = Aucun installeur téléchargé n'est disponible pour { $app_id }.
cause-engine-upgrade-not-supported = Une mise à jour n'est pas possible depuis cette source : { $source }.
cause-engine-mixed-operation-kinds = Le plan mélange des types d'opération : l'opération de { $app_id } n'est pas du même type que la première.
cause-engine-update-source-not-winget = La mise à jour de { $app_id } ne passe pas par winget, et seul winget peut mettre à jour.
cause-engine-inventory = Impossible de lire ce qui est installé : { $detail }
identifier-kind-application = une application
identifier-kind-category = une catégorie
identifier-kind-profile = un profil
cause-identifier-empty = il est vide
cause-identifier-too-long = il est trop long
cause-identifier-forbidden-character = il ne peut contenir que des lettres ASCII minuscules, des chiffres, des tirets et des points
cause-identifier-edge-separator = il ne peut ni commencer ni finir par un tiret ou un point
cause-core-chain-step = { $head } -> { $next }
cause-core-invalid-identifier = { $value } n'est pas un identifiant valide pour { $kind } : { $reason }.
cause-core-priority-out-of-range = La priorité { $value } est hors de la plage autorisée.
cause-core-parse = Impossible d'analyser { $path } : { $detail }
cause-core-named-twice-application = Le profil { $path } nomme deux fois l'application { $name }. Ne gardez qu'une des deux lignes.
cause-core-named-twice-setting = Le profil { $path } nomme deux fois le réglage { $name }. Ne gardez qu'une des deux lignes.
cause-core-named-twice-parent = Le profil { $path } nomme deux fois le profil parent { $name }. N'en gardez qu'un.
cause-core-min-version = Le fichier { $path } demande une version minimale de { $app_id }, que cette version ne sait pas vérifier. Retirez sa ligne min_version.
cause-core-format-one = Le fichier { $path } est au format { $found }, et cette version ne lit que le format { $expected }.
cause-core-format-range = Le fichier { $path } est au format { $found }, et cette version lit les formats { $min } à { $expected }.
cause-core-duplicate-application = L'application { $app_id } est déclarée plus d'une fois.
cause-core-unknown-application = L'application { $app_id } n'est pas dans le catalogue.
cause-core-unknown-profile = Le profil { $name } est nommé comme parent, mais le catalogue ne le contient pas.
cause-core-profile-cycle = L'héritage des profils boucle : { $chain }, puis retour au premier.
cause-core-dependency-order-impossible = Aucun ordre d'installation n'a pu être trouvé. N'ont pas pu être placées : { $names }. La liste peut contenir des applications qui dépendent seulement d'une application bloquée.
cause-core-missing-embedded-file = Le catalogue intégré ne contient pas le fichier { $name }.
cause-core-embedded-catalog-empty = Cette version du programme ne contient aucun catalogue : le catalogue intégré ne renferme aucun fichier dans le dossier { $directory }.

# Ce que le shell, l'écriture de profil et le planificateur peuvent rapporter. Les deux premiers
# complètent un bandeau, ils n'ont donc pas de point final ; ce que dit le système s'affiche tel quel.
cause-shell-refused = { $detail }
cause-shell-executable-unknown = WinForge ne retrouve pas son propre fichier pour se relancer : { $detail }
cause-shell-not-windows = ce n'est pas Windows, il n'y a donc pas de shell à solliciter
cause-save-serialize = elle n'a pas pu être transformée en fichier TOML : { $detail }
cause-elevation-not-written = la sélection à transmettre à la nouvelle copie n'a pas pu être écrite : { $cause }

## Pourquoi une opération a échoué, une phrase chacune

cause-failure-not-in-catalog = Le catalogue ne contient pas cette application.
cause-failure-not-detected = Cette application n'est pas détectée comme installée, elle n'est donc pas mise à jour : mettre à jour quelque chose d'absent reviendrait à une réinstallation.
cause-failure-detection-inconclusive = La détection n'a pas pu déterminer si cette application est installée, elle n'est donc pas mise à jour. { $blocker }
cause-failure-elevation-required = Cela demande l'autorisation administrateur, et cette fenêtre de WinForge ne l'a pas. Lancez WinForge en tant qu'administrateur et relancez le plan.
cause-failure-source-not-supported = Aucun pilote ne gère cette source : { $source }.
cause-failure-not-obtained = L'installeur n'a pas pu être obtenu. { $refusal }
cause-failure-could-not-start = Le programme n'a pas pu être démarré ou mené à son terme. { $refusal }
cause-failure-program-failed = Le programme lancé ({ $program }) a échoué. { $after }
cause-failure-unknown = WinForge a lu une raison qu'il ne connaît pas.
cause-acquisition-address-refused = L'adresse de téléchargement a été refusée.
cause-acquisition-unreachable = Le serveur est injoignable, ou le transfert s'est interrompu.
cause-acquisition-server-refused = Le serveur a répondu par un statut qui n'est pas un succès.
cause-acquisition-not-runnable = Ce qui est arrivé n'est pas un installeur exécutable.
cause-acquisition-too-large = Ce que l'adresse fournit dépasse la limite.
cause-acquisition-digest-mismatch = L'installeur n'a pas l'empreinte SHA-256 attendue.
cause-acquisition-not-saved = Le fichier téléchargé n'a pas pu être enregistré : { $failure }
cause-acquisition-not-downloaded = Aucun téléchargement n'a été fait pour cette opération, il n'y a donc rien à exécuter.
cause-acquisition-unknown = WinForge a lu une raison qu'il ne connaît pas.
cause-start-could-not-start = Le programme n'a pas pu être démarré : { $failure }
cause-start-timed-out = Le programme a tourné plus longtemps que la limite de { $duration } et a été arrêté.
cause-start-needs-window = L'installeur ne peut pas s'exécuter sans fenêtre : { $obstacle }
cause-start-log-unavailable = Le journal où le programme écrit n'a pas pu être préparé : { $failure }
cause-start-no-file = Le pilote n'a reçu aucun fichier d'installation à exécuter.
cause-start-update-not-supported = Le pilote de cette source ne sait pas effectuer de mise à jour.
cause-start-unknown = WinForge a lu une raison qu'il ne connaît pas.
cause-io-failure-not-found = il est introuvable
cause-io-failure-denied = l'accès a été refusé
cause-io-failure-other = { $detail }
cause-io-failure-unknown = WinForge a lu une raison qu'il ne connaît pas
cause-post-run-inconclusive = La détection n'a rien pu confirmer ensuite. { $blocker }
cause-post-run-not-found = L'application est introuvable ensuite.
cause-post-run-versions = La détection a lu { $before } avant et { $after } après.
cause-post-run-no-version = aucune version
cause-post-run-unknown = WinForge a lu une raison qu'il ne connaît pas.
cause-what-ran-winget = winget
cause-what-ran-chocolatey = Chocolatey
cause-what-ran-msiexec = msiexec
cause-what-ran-downloaded-file = l'installeur
cause-what-ran-unknown = un programme que cette version ne connaît pas

# Le chemin des mises à jour de la fenêtre. Chaque clé ci-dessous est la formulation "mise à
# jour" d'une clé plus haut : les mots d'une exécution de mises à jour sont choisis par le genre
# du plan, et une mise à jour ne dit jamais qu'elle installe. Une mise à jour qu'on ne peut pas
# relire ensuite est "Non vérifiée", et aucun texte ne dit "Mise à jour effectuée" avant le verdict.
nav-updates = Mises à jour
updates-heading = Mises à jour
updates-intro = WinForge demande une fois à winget lesquelles des applications de son catalogue ont une version plus récente, et construit un plan avec la réponse. Rien ne change tant que vous n'appuyez pas sur le bouton de ce plan.
updates-outcomes-note = Chaque mise à jour est vérifiée ensuite en relisant la version de l'application. Le résultat peut être Mise à jour effectuée, Version inchangée, Version plus ancienne, Introuvable ensuite, Non vérifiée ou Échec, et un résultat qui demande un redémarrage le dit. Quand la version ne peut pas être lue, WinForge le dit et ne prétend pas que la mise à jour a fonctionné.
updates-scope-note = Le plan ne contient que des applications que WinForge a trouvées sur cet ordinateur. WinForge ne sait pas remettre la version précédente.
updates-check = Chercher les mises à jour
updates-checking = Une recherche de mises à jour est déjà en cours. Elle peut durer une minute ou plus, et ce bouton redevient utilisable quand elle se termine.
update-check-failed-winget-missing = winget n'est pas installé ou ne peut pas être lancé.
update-check-failed-exit = winget s'est terminé avec le code { $code }.
update-check-failed-run = winget n'a donné aucune réponse lisible.
plan-building-update = Demande à winget ce qui a une version plus récente et construction du plan...
plan-building-update-wait = Cela peut durer une minute ou plus : winget est interrogé sur chaque application du catalogue, et chacune est recherchée de nouveau sur cet ordinateur.
plan-building-elevated-update = WinForge, lancé en administrateur, reconstruit le plan que vous avez approuvé. Les mises à jour démarreront d'elles-mêmes.
plan-summary-update =
    { $skip ->
        [one] { $update } à mettre à jour, { $skip } laissée de côté
       *[other] { $update } à mettre à jour, { $skip } laissées de côté
    }
plan-nothing-update = Rien à mettre à jour : winget ne liste aucune version plus récente pour ce que WinForge a trouvé sur cet ordinateur. C'est ce que dit winget, pas la preuve que chaque application a sa dernière version.
plan-update-not-asked = Non vérifié : aucune application du catalogue n'a de source winget, winget n'a donc pas été interrogé. On ne sait rien de ce qui a une version plus récente.
plan-update-not-checked = Non vérifié : { $detail } On ne sait rien de ce qui a une version plus récente, et ce plan est vide pour cette seule raison.
plan-update-winget-missing-next = Ajoutez winget avec le bouton ci-dessous, puis appuyez de nouveau sur "Chercher les mises à jour".
plan-update-winget-page = Ouvrir la page de winget
plan-update-ticks-note = Ce plan regarde tout le catalogue : les applications cochées dans la page des applications n'en font pas partie. Pour voir le plan de ce que vous avez coché, appuyez là-bas sur "Voir le plan".
plan-update-note = Chaque mise à jour amène une application à la version que winget propose au moment où elle s'exécute, qui peut être plus récente que celle listée ici. WinForge ne sait pas remettre la version précédente. Quand la version ne peut pas être relue ensuite, le résultat dit Non vérifiée et jamais Mise à jour effectuée.
plan-heading-update = Plan de mise à jour
plan-back-update = Retour aux mises à jour
plan-start-update =
    Mettre à jour { $count ->
        [0] 0 application
        [one] 1 application
       *[other] { $count } applications
    }
plan-word-update = Mettre à jour
plan-word-skip-update = Laissée de côté
plan-group-skipped-update = Laissées de côté ({ $count })
plan-op-offered-update = De la version { $from } à la version { $to }, telle que winget la liste maintenant.
plan-op-per-user-update = Met à jour la copie propre au compte qui exécute WinForge.
plan-skipped-folded-update =
    { $count ->
        [one] 1 application n'a pas été trouvée sur cet ordinateur, ou n'est pas prévue pour ce type d'ordinateur : il n'y a rien à mettre à jour.
       *[other] { $count } applications n'ont pas été trouvées sur cet ordinateur, ou ne sont pas prévues pour ce type d'ordinateur : il n'y a rien à mettre à jour.
    }
progress-heading-update = Mise à jour
progress-stages-note-update = Les mises à jour se font une par une : au plus une application affiche Mise à jour en cours.
progress-cancel-update = Arrêter après la mise à jour en cours
progress-stopping-update = Arrêt après la mise à jour en cours
progress-stopping-left-update =
    { $count ->
        [0] Plus rien n'attend.
        [one] 1 application ne sera pas mise à jour.
       *[other] { $count } applications ne seront pas mises à jour.
    }
state-downloaded-update = Téléchargée, en attente de mise à jour
state-updating = Mise à jour en cours
state-updating-note = winget exécute la mise à jour. Il n'indique aucune progression, il n'y a donc pas de barre.
state-retrying-update = Nouvel essai à venir ({ $attempt } sur { $of })
state-retrying-note-update = Windows était occupé : la mise à jour sera tentée de nouveau.
state-checking-update = Lecture de la nouvelle version
state-checking-note-update = Nouvelle lecture de la version, vérification { $attempt }.
state-not-attempted-update = Non tentée
log-updating = { $name } : mise à jour en cours.
log-retrying-update = { $name } : Windows était occupé, nouvel essai ({ $attempt } sur { $of }).
log-checking-update = { $name } : nouvelle lecture de sa version, vérification { $attempt }.
log-ended-restart-update = L'exécution s'est arrêtée parce qu'une mise à jour a lancé un redémarrage.
after-cancelled-update =
    Vous avez arrêté l'exécution. { $count ->
        [one] 1 application n'a pas été mise à jour.
       *[other] { $count } applications n'ont pas été mises à jour.
    }
after-restart-started-update =
    Une mise à jour a lancé un redémarrage, l'exécution s'est donc arrêtée. { $count ->
        [0] Il ne restait rien à faire.
        [one] Il reste 1 application à mettre à jour.
       *[other] Il reste { $count } applications à mettre à jour.
    } Relancez WinForge après le redémarrage, ouvrez Mises à jour et appuyez sur "Chercher les mises à jour" : winget propose de nouveau ce qui a encore une version plus récente.
after-aborted-update =
    L'exécution n'a pas pu continuer : { $detail } { $count ->
        [one] 1 application n'a pas été mise à jour.
       *[other] { $count } applications n'ont pas été mises à jour.
    }
banner-elevation-failed-update = L'autorisation administrateur n'a pas été donnée : { $detail } Rien n'a été mis à jour. Pour réessayer, appuyez de nouveau sur le bouton de mise à jour et répondez "Oui" dans la fenêtre de Windows (elle peut demander un mot de passe administrateur).
banner-elevation-not-prepared-update = L'invite administrateur n'a pas pu être demandée : { $detail } Rien n'a été mis à jour.
banner-tool-missing-update = { $tool } n'est pas installé sur cet ordinateur, ou Windows ne le trouve pas pour votre compte. Il est nécessaire pour : { $applications }. Rien n'a été mis à jour.
banner-tool-missing-winget-update = Pour l'ajouter, appuyez sur le bouton ci-dessous pour ouvrir la page qui explique comment l'installer, puis cherchez à nouveau les mises à jour.
banner-plan-changed-since-approval-update = Le plan a changé entre le moment où il a été approuvé et celui où cette copie administrateur l'a reconstruit. Rien n'a été mis à jour. Relisez-le et appuyez sur le bouton s'il correspond toujours à ce que vous voulez.
plan-left-for-unelevated-update =
    { $count ->
        [one] Laissée pour une exécution sans l'autorisation administrateur : cette fenêtre de WinForge a été lancée en administrateur, et cette mise à jour n'a pas besoin de cette autorisation. L'application est propre à un seul compte : depuis ce compte, lancez WinForge normalement (pas avec "Exécuter en tant qu'administrateur") et appuyez de nouveau sur "Chercher les mises à jour".
       *[other] Laissées pour une exécution sans l'autorisation administrateur : cette fenêtre de WinForge a été lancée en administrateur, et ces { $count } mises à jour n'ont pas besoin de cette autorisation. Les applications sont propres à un seul compte : depuis ce compte, lancez WinForge normalement (pas avec "Exécuter en tant qu'administrateur") et appuyez de nouveau sur "Chercher les mises à jour".
    }
plan-will-leave-for-unelevated-update =
    { $count ->
        [one] Sera laissée pour une exécution sans l'autorisation administrateur : WinForge se relance en administrateur pour cette exécution et n'exécutera pas cette mise à jour, qui n'a pas besoin de cette autorisation. L'application est propre à un seul compte : quand cette exécution est finie, lancez WinForge normalement depuis ce compte (pas avec "Exécuter en tant qu'administrateur") et appuyez de nouveau sur "Chercher les mises à jour".
       *[other] Seront laissées pour une exécution sans l'autorisation administrateur : WinForge se relance en administrateur pour cette exécution et n'exécutera pas ces { $count } mises à jour, qui n'ont pas besoin de cette autorisation. Les applications sont propres à un seul compte : quand cette exécution est finie, lancez WinForge normalement depuis ce compte (pas avec "Exécuter en tant qu'administrateur") et appuyez de nouveau sur "Chercher les mises à jour".
    }
after-left-for-unelevated-reason-update = Non exécutée ici : cette mise à jour n'a pas besoin de l'autorisation administrateur, et cette fenêtre de WinForge a été lancée en administrateur. L'application est propre à un seul compte : depuis ce compte, lancez WinForge normalement et appuyez de nouveau sur "Chercher les mises à jour".

# Fermeture de la fenêtre pendant une exécution, et seconde exécution refusée par le verrou.
state-closing-note = WinForge se fermera quand l'étape en cours sera terminée (téléchargements ou installation). Fermer de nouveau la fenêtre quitte tout de suite, sans noter ce qui reste.
state-closing-note-update = WinForge se fermera quand l'étape en cours sera terminée (téléchargements ou mise à jour). Fermer de nouveau la fenêtre quitte tout de suite, sans noter ce qui reste.
cause-another-run = Une autre exécution de WinForge est en cours pour ce compte. Attendez qu'elle se termine, puis recommencez.

# Profils livrés : leur nom et leur rôle.
profile-name-base = Base
profile-name-office = Bureautique
profile-name-gaming = Jeux
profile-name-enterprise = Entreprise
profile-name-personnel = Geek / Dev / IA
profile-about-base = Le minimum pour tout PC : les runtimes Visual C++ et .NET, Java, un navigateur, un lecteur multimédia, un outil d'archivage, Notepad++ et PowerToys ; les outils de diagnostic sont proposés mais non cochés.
profile-about-office = Base, plus des outils bureautiques open source : LibreOffice et Thunderbird cochés ; la suite ArtCraft et des outils créatifs et PDF open source sont proposés, ainsi que Microsoft 365 pour les foyers qui ont un abonnement.
profile-about-gaming = Base, plus les lanceurs Steam et Epic Games ; les autres boutiques de jeux et l'enregistrement vidéo sont proposés.
profile-about-enterprise = Base, plus des outils de conformité, une configuration renforcée et des utilitaires de gestion informatique.
profile-about-personnel = Geek, développement et IA : Git, VS Code, Python, Node.js LTS, PowerShell 7, Everything et LM Studio cochés ; les conteneurs, les assistants IA et les outils réseau et de diagnostic sont proposés.

## Profils enregistrés : les modifier depuis la page des applications
apps-profile-update = Mettre à jour le profil
apps-profile-save-as = Enregistrer sous
apps-profile-rename = Renommer
apps-profile-delete = Supprimer
apps-profile-confirm = Valider
apps-profile-cancel = Annuler
apps-profile-name-label = Nom :
apps-profile-name-rule = Lettres minuscules, chiffres, traits d'union et points uniquement.
apps-profile-shipped-note = Un profil fourni avec WinForge n'est jamais modifié. Enregistrez-en une copie sous un autre nom pour l'adapter.
apps-profile-nothing-ticked = Cochez au moins une application pour enregistrer ou mettre à jour un profil.
apps-profile-unchanged = Les cases cochées sont celles du profil : il n'y a rien à mettre à jour.
apps-profile-delete-ask = Supprimer le profil { $name } ? Son fichier sera effacé et cette action est irréversible.
apps-profile-problem = Le profil enregistré { $path } est inutilisable : { $detail }
apps-profile-problem-empty = Le profil enregistré { $path } ne coche ni application ni réglage.
apps-row-per-user = Installée uniquement pour le compte qui lance WinForge : les autres comptes de cet ordinateur ne l'auront pas.
banner-profile-updated = Le profil { $name } a été mis à jour.
banner-profile-renamed = Le profil { $from } s'appelle maintenant { $to }.
banner-profile-deleted = Le profil { $name } a été supprimé.
banner-profile-store-failed = Le profil n'a pas pu être modifié : { $detail }

## Pourquoi un profil enregistré n'a pas pu être écrit, une phrase chacun
store-invalid-name = Ce nom est inutilisable : { $reason }.
store-reserved = { $name } est un nom réservé de Windows et ne peut pas servir.
store-taken-shipped = Le nom { $name } appartient à un profil fourni avec WinForge. Choisissez-en un autre.
store-taken-overlay = Le nom { $name } appartient à un profil de la surcouche du catalogue. Choisissez-en un autre.
store-taken-user = Le nom { $name } est déjà pris par le profil enregistré { $path }. Choisissez-en un autre.
store-folder-exists = Le dossier { $path } existe déjà : rien n'y a été écrit.
store-not-found = Aucun profil enregistré ne s'appelle { $name }.
store-ambiguous = { $count } profils enregistrés s'appellent { $name }.
store-changed = Le fichier { $path } a changé depuis que WinForge l'a lu. La liste a été relue : vérifiez le profil, puis réessayez.
store-empty = Cochez d'abord au moins une application : un profil doit cocher une application ou un réglage.
store-serialize = Le profil n'a pas pu être transformé en fichier TOML : { $detail }

# Les préférences : le thème et la langue de la fenêtre.
nav-preferences = Préférences
preferences-heading = Préférences
preferences-relay-note = WinForge a ouvert cette fenêtre lui-même pour exécuter un plan que vous avez approuvé. Le thème et la langue se choisissent dans la fenêtre que vous ouvrez vous-même.
preferences-file-unreadable = Vos préférences enregistrées n'ont pas pu être lues. WinForge a laissé le fichier tel quel. { $detail }
preferences-file-later = Vos préférences ont été enregistrées par une version plus récente de WinForge (format { $found }, cette version lit le format { $expected }). WinForge a laissé le fichier tel quel : { $path }
preferences-theme-title = Thème
preferences-theme-dracula = Dracula (sombre)
preferences-theme-light = Clair
preferences-theme-not-saved = Ce thème reste en place jusqu'à la fermeture de WinForge, mais il n'a pas été enregistré. { $detail }
preferences-language-title = Langue
preferences-language-windows = Langue de Windows
preferences-language-english = English
preferences-language-french = Français
preferences-language-note = La langue change à la prochaine ouverture de WinForge.
preferences-language-not-saved = Votre choix de langue n'a pas été enregistré : il ne s'appliquera pas à la prochaine ouverture de WinForge. { $detail }
preferences-not-saved-file = WinForge n'enregistre jamais par-dessus un fichier de préférences qu'il ne peut pas utiliser.
preferences-not-saved-no-folder = Windows n'a donné à WinForge aucun dossier pour ses préférences.
preferences-not-saved-form = Les préférences n'ont pas pu être écrites sous forme de texte : { $detail }
