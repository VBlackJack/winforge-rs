# Copyright 2026 Julien Bombled
# Licensed under the Apache License, Version 2.0. See LICENSE.
#
# Keys are <area>-<thing>-<detail>. Fluent does not allow a dot in a message identifier, so the
# hyphen stands where the specification writes a dot.

window-title = WinForge

# The list of the four places, on the left.
nav-title = WinForge
nav-applications = Applications
nav-plan = Plan
nav-progress = Progress
nav-afterwards = Afterwards
nav-current = > { $label }
chooser-current = > { $label }

# Applications.
apps-search-placeholder = Search applications
apps-profile-label = Profile:
apps-profile-nothing = Nothing
apps-category-all = All ({ $count })
apps-category-entry = { $name } ({ $count })
apps-detecting = Checking what is installed on this computer...
apps-none-found = No application matches.
apps-selected-count =
    { $count ->
        [one] 1 application selected
       *[other] { $count } applications selected
    }
apps-review-plan = Review the plan
profile-origin-user = { $name } (saved by you)
profile-origin-portable = { $name } (from this folder)
profile-saved-description = A selection saved by WinForge.

status-installed = Already installed.
status-installed-version = Already installed, version { $version }.
unavailable-cannot-detect = Not available: this program cannot yet check whether it is already installed here.
unavailable-excluded = Not available: it is not meant to be installed on this kind of computer.
unavailable-no-source = Not available: no way to install it automatically exists yet.
unavailable-cannot-run-silently = Not available: its installer cannot run without a window, so it cannot be installed automatically.
access-ticked = Ticked.
access-not-ticked = Not ticked.

# Categories come from the catalog. A category without a line here is shown from its identifier.
category-name-utility = Utilities
category-name-media = Media
category-name-development = Development
category-name-ai = Artificial intelligence
category-name-diagnostic = Diagnostics
category-name-productivity = Productivity
category-name-network = Network
category-name-support = Support
category-name-system = System
category-name-security = Security
category-name-communication = Communication
category-name-gaming = Gaming
category-name-cloud-storage = Cloud storage
category-name-configuration = Configuration
category-name-browser = Browsers
category-name-virtualization = Virtualization
category-name-compression = Compression
category-name-recording = Recording
category-name-3d-print = 3D printing
category-name-recovery = Recovery

# Where an application comes from.
source-winget = winget
source-chocolatey = Chocolatey
source-store = Microsoft Store
source-direct = download from the vendor
source-feature = Windows feature

# Plan.
plan-heading = Plan
plan-building = Checking what is installed and building the plan...
plan-failed = The plan could not be built: { $detail }
plan-summary = { $install } to install, { $skip } skipped
plan-nothing = There is nothing to install: everything chosen is already installed or cannot be installed from here.
plan-admin-needed = This run will ask for administrator permission once, before it starts.
plan-admin-not-needed = This run does not need administrator permission.
plan-admin-already = This run needs administrator permission, and WinForge already has it.
plan-back = Back to applications
plan-install =
    Install { $count ->
        [one] 1 application
       *[other] { $count } applications
    }
plan-word-install = Install
plan-word-skip = Skipped
plan-op-title = { $index }. { $name } - { $source }
plan-op-required-by = Added because { $by } needs it: { $reason }
plan-op-per-user = Installed for your account only, without administrator permission.
plan-op-needs-admin = Needs administrator permission.

# Why an application is left out of a plan.
skip-already-present = Already installed.
skip-already-present-version = Already installed, version { $version }.
skip-no-source = No way to install it automatically exists yet.
skip-cannot-run-silently = Its installer cannot run without a window.
skip-cannot-detect = This program cannot yet check whether it is already installed here, so it is left alone.
skip-excluded = It is not meant to be installed on this kind of computer.
skip-not-in-catalog = It is not in the catalog.
skip-not-installed = It is not installed, so there is nothing to update.
skip-no-update-offered = No update is offered for it.
skip-presence-disputed = This program does not find it, but winget reports it installed with a newer version on offer. The disagreement is reported, not settled.

# Progress.
progress-heading = Installing
progress-no-run = Nothing is running.
progress-summary = { $done } of { $total } done
progress-summary-failed = { $done } of { $total } done, { $failed } failed
progress-summary-unverified = { $summary }, { $count } not verified
progress-stages-note = Downloads can run several at a time. Installations run one at a time, so at most one application shows Installing.
progress-cancel = Stop after the current installation
progress-stopping = Stopping after the current installation
progress-stopping-left =
    { $count ->
        [0] Nothing else is waiting.
        [one] 1 application will not be installed.
       *[other] { $count } applications will not be installed.
    }
progress-see-afterwards = See what it left
progress-row-title = { $name } - { $source }
progress-log-show = Show the log
progress-log-hide = Hide the log

state-waiting = Waiting
state-downloading = Downloading
state-downloaded = Downloaded, waiting to install
state-installing = Installing
state-installing-note = The installer is running. It gives no progress, so there is no bar.
state-retrying = Waiting to try again ({ $attempt } of { $of })
state-checking = Checking that it is installed
state-checking-note = Looking for it again, check { $attempt }.
state-download-failed = Download failed
state-not-attempted = Not installed

download-of = { $done } of { $total }
download-unknown-size = { $done } downloaded, total size not announced

size-bytes = { $value } B
size-kilobytes = { $whole }.{ $fraction } KiB
size-megabytes = { $whole }.{ $fraction } MiB
size-gigabytes = { $whole }.{ $fraction } GiB

# Outcomes, as a word first.
outcome-installed = Installed
outcome-already-present = Already present
outcome-restart-needed = Installed, restart needed
outcome-failed = Failed
outcome-skipped = Skipped
outcome-updated = Updated
outcome-updated-restart-needed = Updated, restart needed
outcome-update-did-not-move = Not updated
outcome-update-moved-backwards = Older version
outcome-update-not-detected = Not found afterwards
outcome-update-unverified = Not verified
outcome-version = Version { $version }.
failure-not-detected = The installer said it finished (code { $code }), but the application was not found afterwards.
failure-update-did-not-move = The update ran, but the version did not move: { $before } before, { $after } afterwards, which is not a newer release.
failure-update-not-detected = The update ran, but the application was not found afterwards.
failure-update-not-detected-before = The update ran and version { $before } was read before, but the application was not found afterwards.
failure-update-moved-backwards = The version read went from { $from } to the older { $to } after the update.
detail-updated = Updated from version { $from } to version { $to }.
detail-updated-pending-restart-none = winget reported the update. No version could be read before or afterwards, and the new version cannot be read until the computer restarts. Restart to finish.
detail-updated-pending-restart-before = winget reported the update. Version { $before } was read before and none afterwards, and the new version cannot be read until the computer restarts. Restart to finish.
detail-updated-pending-restart-after = winget reported the update. No version was read before and { $after } afterwards, and the new version cannot be read until the computer restarts. Restart to finish.
detail-updated-pending-restart-moved = winget reported the update and version { $before } became { $after }. Restart to finish.
detail-updated-pending-restart-both = winget reported the update. Version { $before } was read before and { $after } afterwards, and the new version cannot be read until the computer restarts. Restart to finish.
detail-update-unverified-none = The update ran, but no version could be read before or afterwards, so it is not known whether it worked.
detail-update-unverified-before = The update ran. Version { $before } was read before and none afterwards, so it is not known whether it worked.
detail-update-unverified-after = The update ran. No version was read before and { $after } afterwards, so it is not known whether it worked.
detail-update-unverified-blocker = The update ran, but detection could not look afterwards ({ $blocker }), so it is not known whether it worked.
detail-update-unverified-blocker-before = The update ran and version { $before } was read before, but detection could not look afterwards ({ $blocker }), so it is not known whether it worked.
detail-update-unverified-both = The update ran, but the versions read, { $before } before and { $after } afterwards, cannot be compared, so it is not known whether it worked.
failure-with-code = { $cause } (code { $code }). { $detail }
failure-no-code = { $cause } { $detail }
failure-class-restart-started = The installer restarted the computer.
failure-class-already-running = Another installation was already in progress.
failure-class-closed = The installer was closed before it finished.
failure-class-another-version = A different version is already installed.
failure-class-no-applicable-upgrade = winget found nothing applicable to update.
failure-class-no-installed-package = winget does not see this application as installed, so it is not the package this program believes is installed.
failure-class-error = The installer reported an error.

# The log.
log-started = Run started, { $total } to do.
log-download-started = { $name }: download started.
log-download-finished = { $name }: downloaded, { $size }.
log-download-failed = { $name }: download failed. { $detail }
log-installing = { $name }: installing.
log-retrying = { $name }: another installation was in progress, trying again ({ $attempt } of { $of }).
log-checking = { $name }: looking for it again, check { $attempt }.
log-notice = { $name }: { $detail }
log-finished = { $name }: { $word }. { $detail }
log-ended-completed = The run is over.
log-ended-cancelled = The run stopped on request.
log-ended-restart = The run stopped because an installer started a restart.
log-ended-aborted = The run could not carry on: { $detail }

# Afterwards.
after-heading = Afterwards
after-no-run = Nothing has been run yet.
after-summary = { $installed } installed, { $present } already present, { $failed } failed
after-summary-update = { $updated } updated, { $unverified } not verified, { $failed } failed
after-restart-pending = Restart your computer to finish: some installations need it.
after-restart-pending-update = Restart your computer to finish: some updates need it.
after-cancelled =
    You stopped the run. { $count ->
        [one] 1 application was
       *[other] { $count } applications were
    } not installed.
after-restart-started =
    An installer started a restart, so the run stopped. { $count ->
        [0] Nothing was left to do.
        [one] 1 application is left to do.
       *[other] { $count } applications are left to do.
    } Start WinForge again after the restart: it offers what is left, and what is already installed is skipped.
after-aborted =
    The run could not carry on: { $detail } { $count ->
        [one] 1 application was
       *[other] { $count } applications were
    } not installed.
after-warning = Warning: { $detail }
after-not-attempted = Not attempted: the run stopped first.
after-group-failed = Failed ({ $count })
after-group-installed = Installed ({ $count })
after-group-present = Already present ({ $count })
after-group-updated = Updated ({ $count })
after-group-unverified = Not verified ({ $count })
after-group-left-out = Not installed ({ $count })
after-group-left-out-update = Left out of the run ({ $count })
after-save-profile = Save this selection as a profile
after-open-receipt = Open the receipt
after-start-over = Choose more applications

# Messages above a page.
banner-profile-unreadable = The profile { $path } could not be used: { $detail }. Choose applications below instead.
banner-profile-empty = The profile { $path } does not tick any application. Choose applications below instead.
banner-profile-saved = Saved as { $path }. Put that file next to the program and hand the folder on.
banner-show-folder = Show the folder
banner-resume-interrupted =
    { $count ->
        [one] An earlier run stopped before the end of its plan. 1 application is left to install.
       *[other] An earlier run stopped before the end of its plan. { $count } applications are left to install.
    }
banner-resume-open = Open the plan for them
banner-resume-dismiss = Not now
banner-resume-update-unsupported =
    { $count ->
        [one] An earlier update run stopped before the end of its plan. 1 application is left to update. This window cannot continue an update run, and the saved run is left as it is. To finish it, run "winforge update { $ids }" in a terminal.
       *[other] An earlier update run stopped before the end of its plan. { $count } applications are left to update. This window cannot continue an update run, and the saved run is left as it is. To finish it, run "winforge update { $ids }" in a terminal.
    }
banner-save-failed = The selection could not be saved: { $detail }
banner-open-failed = Could not open it: { $detail }
banner-elevation-failed = Administrator permission was not given: { $detail }. Nothing was installed.

# The typed causes the core reports, one sentence each. The window's own sentences above stay
# short; these name the precise cause for a surface that wants it.
cause-detection-command = Detection by running a command is not implemented yet.
cause-detection-store-app = Detection of a Store package is not implemented yet.
cause-detection-windows-feature = Detection of a Windows optional feature is not implemented yet.
cause-detection-no-candidate = The file rule lists no place to look.
cause-detection-too-many-wildcards = The path { $path } has more than one wildcard, and only one * is supported.
cause-detection-leaves-known-folder = The path { $path } leaves its known folder.
cause-detection-missing-environment = The environment variable { $variable } is not set.
cause-detection-path-unreadable = Could not look at { $path }: { $detail }
cause-detection-registry-unreadable = Could not read the registry key { $key }: { $detail }
cause-detection-other = { $detail }
cause-unattended-response-file-required = InstallShield needs a response file recorded with /r and replayed with /s /f1.
cause-unattended-deployed-by-package-manager = An MSIX package is deployed through the package manager, not run.
cause-unattended-family-not-recorded = The catalog does not record which installer family this is.
cause-unattended-needs-window = The installer cannot be run without a window.
