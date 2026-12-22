# Copyright 2026 Julien Bombled
# Licensed under the Apache License, Version 2.0. See LICENSE.
#
# Keys are <area>-<thing>-<detail>. Fluent does not allow a dot in a message identifier, so the
# hyphen stands where the specification writes a dot.

window-title = WinForge
window-failed =
    WinForge cannot show its window and has to close.

    { $detail }

    A diagnostics file may say more: { $folder }
window-panicked =
    WinForge met an error it cannot recover from and has to close.

    { $detail }

    If a run was in progress, it goes on while this message is open. Pressing OK ends WinForge: an installer already started may still finish, and will not be recorded.

    A diagnostics file may say more: { $folder }
window-panic-unknown = The error carried no description.
window-catalog-failed =
    WinForge cannot read its list of applications and has to close.

    { $detail }

    A diagnostics file may say more: { $folder }

# The list of places, on the left.
nav-title = WinForge
nav-applications = Applications
nav-plan = Plan
nav-progress = Progress
nav-afterwards = Result
nav-disabled-note = A dimmed entry has nothing to show yet, or cannot be opened while a run is in progress.

# Applications.
apps-search-placeholder = Search applications
apps-profile-label = Profile:
apps-profile-nothing = None (untick all)
apps-category-all = All ({ $count })
apps-category-entry = { $name } ({ $count })
apps-category-folded = Category: { $choice }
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
profile-origin-handoff = { $name } (the selection you approved)
profile-saved-description = A selection saved by WinForge.

status-installed = Already installed.
status-installed-version = Already installed, version { $version }.
unavailable-cannot-detect = Not available: WinForge cannot yet check whether it is already installed here.
unavailable-cannot-detect-unknown = Not available: WinForge read a detection rule it does not know, so it cannot check whether it is already installed here.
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
plan-building-elevated = WinForge, started as administrator, is rebuilding the plan you approved. The installation will start by itself.
plan-checking-tools = Checking that this computer has the tools this plan needs...
plan-failed = The plan could not be built: { $detail }
plan-summary = { $install } to install, { $skip } skipped
plan-nothing = There is nothing to install: everything chosen is already installed or cannot be installed from here.
plan-admin-needed = This run will ask for administrator permission once, before it starts. If this account is not an administrator, Windows asks for the password of an administrator account. When you press the button, WinForge closes and reopens as administrator, so this window disappears for a moment. The plan is rebuilt in the new window, and the run starts on its own if nothing has changed.
plan-admin-not-needed = This run does not need administrator permission.
plan-admin-already = This run needs administrator permission, and WinForge already has it.
plan-back = Back to applications
plan-install =
    Install { $count ->
        [0] 0 applications
        [one] 1 application
       *[other] { $count } applications
    }
plan-word-install = Install
plan-word-skip = Skipped
plan-group-skipped = Skipped ({ $count })
plan-op-title = { $index }. { $name } - { $source }
plan-op-required-by = Added because { $by } needs it: { $reason }
plan-left-for-unelevated =
    { $count ->
        [one] Left for a run without administrator permission: this WinForge window was started as administrator, and this application installs for one account only, from that account and without that permission. When this run is over, start WinForge again normally (not with "Run as administrator"), tick it again and press the install button.
       *[other] Left for a run without administrator permission: this WinForge window was started as administrator, and these { $count } applications install for one account only, from that account and without that permission. When this run is over, start WinForge again normally (not with "Run as administrator"), tick them again and press the install button.
    }
plan-will-leave-for-unelevated =
    { $count ->
        [one] Will be left for a run without administrator permission: WinForge restarts as administrator for this run and will not install this application, which installs for one account only. When that run is over, start WinForge again normally (not with "Run as administrator"), tick it again and press the install button.
       *[other] Will be left for a run without administrator permission: WinForge restarts as administrator for this run and will not install these { $count } applications, which install for one account only. When that run is over, start WinForge again normally (not with "Run as administrator"), tick them again and press the install button.
    }
plan-op-left-out = Left for a run without administrator permission.
plan-op-will-be-left-out = Will be left for a run without administrator permission.
plan-op-per-user = Installed only for the account running WinForge: other users of this computer will not have it.
plan-op-needs-admin = Needs administrator permission.

# Why an application is left out of a plan.
skip-already-present = Already installed.
skip-already-present-version = Already installed, version { $version }.
skip-no-source = No way to install it automatically exists yet.
skip-cannot-run-silently = Its installer cannot run without a window.
skip-cannot-detect = WinForge cannot yet check whether it is already installed here, so it is left alone.
skip-excluded = It is not meant to be installed on this kind of computer.
skip-not-in-catalog = It is not in the catalog.
skip-not-installed = It is not installed, so there is nothing to update.
skip-no-update-offered = No update is offered for it.
skip-presence-disputed = WinForge does not find it, but winget reports it installed with a newer version on offer. The disagreement is reported, not settled.
skip-unknown = WinForge read a reason it does not know.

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
progress-see-afterwards = See the result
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
state-not-attempted = Not attempted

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
outcome-update-did-not-move = Version unchanged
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
detail-update-unverified-blocker = The update ran, but detection could not look afterwards, so it is not known whether it worked. { $blocker }
detail-update-unverified-blocker-before = The update ran and version { $before } was read before, but detection could not look afterwards, so it is not known whether it worked. { $blocker }
detail-update-unverified-both = The update ran, but the versions read, { $before } before and { $after } afterwards, cannot be compared, so it is not known whether it worked.
failure-with-code = { $cause } (code { $code }). { $detail }
failure-class-restart-started = The installer restarted the computer.
failure-class-already-running = Another installation was already in progress.
failure-class-closed = The installer was closed before it finished.
failure-class-another-version = A different version is already installed.
failure-class-no-applicable-upgrade = winget found nothing applicable to update.
failure-class-no-installed-package = winget does not see this application as installed, so it is not the package WinForge believes is installed.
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
after-heading = Result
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
after-entry-restart-needed = Restart needed to finish.
after-left-for-unelevated =
    { $count ->
        [one] Left for a run without administrator permission:
       *[other] Left for a run without administrator permission ({ $count }):
    }
after-left-for-unelevated-reason = Not installed here: this application installs for one account only, and this WinForge window was started as administrator. Start WinForge again normally (not with "Run as administrator"), tick it again and press the install button.
after-not-attempted = Not attempted: the run stopped first.
after-group-failed = Failed ({ $count })
after-group-installed = Installed ({ $count })
after-group-present = Already present ({ $count })
after-group-updated = Updated ({ $count })
after-group-unverified = Not verified ({ $count })
after-group-left-out = Not installed ({ $count })
after-group-left-out-update = Left out of the run ({ $count })
after-save-profile = Save this selection as a profile
after-start-over = Choose more applications
after-start-over-update = Check for updates again

# Messages above a page.
banner-profile-unreadable = The profile { $path } could not be used: { $detail } Choose applications below instead.
banner-profile-empty = The profile { $path } ticks neither an application nor a setting. Choose applications below instead.
banner-handoff-unreadable = WinForge started again with the plan you approved, but this window could not use the selection it was handed ({ $path }): { $detail } Nothing was installed or updated. Close this window and start WinForge again.
banner-handoff-empty = WinForge started again with the plan you approved, but this window could not use the selection it was handed ({ $path }): it ticks neither an application nor a setting. Nothing was installed or updated. Close this window and start WinForge again.
banner-profile-saved = Saved as { $path }. Put that file next to winforge-gui.exe and hand the folder on.
banner-show-folder = Show the folder
banner-resume-interrupted =
    { $count ->
        [one] An earlier run stopped before the end of its plan. 1 application is left to install.
       *[other] An earlier run stopped before the end of its plan. { $count } applications are left to install.
    }
banner-resume-also-damaged =
    { $damaged ->
        [one] Another saved state could not be read and is not counted here.
       *[other] { $damaged } other saved states could not be read and are not counted here.
    }
banner-resume-damaged =
    { $count ->
        [one] An earlier run left a saved state that could not be read, so there is nothing to pick up from it. { $detail }
       *[other] Earlier runs left { $count } saved states that could not be read, so there is nothing to pick up from them. The first: { $detail }
    }
banner-resume-open = Open the plan for them
banner-resume-dismiss = Not now
banner-resume-forget = Do not offer this again
banner-forget-another-run = Another run is in progress, so nothing was changed. Try again once it is over.
banner-forget-failed = The saved run could not be set aside: { $detail }
banner-resume-update-unsupported =
    { $count ->
        [one] An earlier update run stopped before the end of its plan. 1 application is left to update. This window cannot continue an update run. To update what is left, open Updates and press "Check for updates", or run "winforge update { $ids }" in a terminal. WinForge does not notice that it was done: this message comes back until you press "Do not offer this again".
       *[other] An earlier update run stopped before the end of its plan. { $count } applications are left to update. This window cannot continue an update run. To update what is left, open Updates and press "Check for updates", or run "winforge update { $ids }" in a terminal. WinForge does not notice that it was done: this message comes back until you press "Do not offer this again".
    }
banner-save-failed = The selection could not be saved: { $detail }
banner-open-failed = Could not open it: { $detail }
banner-elevation-failed = Administrator permission was not given: { $detail } Nothing was installed. To try again, press the install button again and answer "Yes" in the Windows window (it may ask for an administrator password).
banner-tool-missing = { $tool } is not installed on this computer, or Windows cannot find it for your account. It is needed for: { $applications }. Nothing was installed.
banner-tool-missing-winget = To add it, press "Open the winget installation page" below, install winget from that page, then come back here and press the install button again. Or, in a terminal opened as administrator, first go to the folder that holds winforge.exe, then type "{ $command }".
banner-tool-missing-winget-page = Open the winget installation page
banner-tool-missing-other = Install { $tool }, then come back and press the button again.
banner-plan-changed-since-approval = The plan changed between the moment it was approved and the moment this administrator copy rebuilt it. Nothing was installed. Read it again and press the button if it is still what you want.
banner-elevation-not-prepared = The administrator prompt could not be asked for: { $detail } Nothing was installed.

# The typed causes the core reports, one sentence each. The window's own sentences above stay
# short; these name the precise cause for a surface that wants it.
cause-detection-command = Detection by running a command is not implemented yet.
cause-detection-store-app = A Store package could not be checked: a list of registered packages could not be read (the provisioned list needs administrator permission).
cause-detection-windows-feature = Detection of a Windows optional feature is not implemented yet.
cause-detection-no-candidate = The file rule lists no place to look.
cause-detection-too-many-wildcards = The path { $path } has more than one wildcard, and only one * is supported.
cause-detection-leaves-known-folder = The path { $path } leaves its known folder.
cause-detection-missing-environment = The environment variable { $variable } is not set.
cause-detection-path-unreadable = Could not look at { $path }: { $detail }
cause-detection-registry-unreadable = Could not read the registry key { $key }: { $detail }
cause-detection-unsupported-platform = This inventory reads the Windows registry and only works on Windows.
cause-detection-other = { $detail }
cause-detection-failure-unknown = WinForge read a reason it does not know.
cause-detection-obstacle-unknown = WinForge read a reason it does not know.
cause-detection-blocker-unknown = WinForge read a reason it does not know.
cause-unattended-response-file-required = InstallShield needs a response file recorded with /r and replayed with /s /f1
cause-unattended-deployed-by-package-manager = an MSIX package is deployed through the package manager, not run
cause-unattended-family-not-recorded = there is no installer family this version can act on
cause-unattended-needs-window = no more precise reason is recorded

# Why a run stopped, and what went wrong beside it. The engine reports typed causes; each
# has a sentence here. What a foreign program said (the system, the parser, the network) is
# shown as it came, between parentheses or after a colon.
cause-run-ended-without-report = It ended without saying what it did.
cause-warning-receipt-not-saved = The receipt could not be saved. { $cause }
cause-warning-resume-state-not-saved = The state needed to resume the run could not be saved. { $cause }
cause-file-not-found = { $head }: it does not exist.
cause-file-permission-denied = { $head }: access is denied.
cause-file-other = { $head }: { $detail }
cause-io-create = Cannot create { $path }
cause-io-save = Cannot save { $path }
cause-io-write = Cannot write { $path }
cause-io-list = Cannot list the content of { $path }
cause-io-mark-done = Cannot mark { $path } as done
cause-io-read = Cannot read { $path }
cause-io-share = Cannot share { $path }
cause-io-open = Cannot open { $path }
cause-spawn-head = Cannot start { $program }
cause-json = Cannot process { $path }: { $detail }
cause-json-at = Cannot process { $path }: the text is wrong at line { $line }, column { $column }. { $detail }
cause-tool-missing-winget = winget is not installed or is not on the PATH.
cause-tool-missing-choco = Chocolatey (choco) is not installed or is not on the PATH.
cause-tool-missing-uninstaller = The uninstall program this receipt recorded could not be found.
cause-url-no-scheme = there is no http:// or https:// in front of it
cause-url-unsupported-scheme = only http and https are supported
cause-url-user-info = a user name in the address is not accepted
cause-url-ipv6-host = an IPv6 address is not accepted
cause-url-invalid-port = the port is not a number from 0 to 65535
cause-url-no-host = it names no host
content-kind-executable = Windows executable
content-kind-installer-package = Windows Installer package
content-kind-web-page = web page
content-kind-archive = ZIP archive
content-kind-unrecognised = unrecognised content
list-more = { $head }, { $next }
list-last = { $head } or { $last }
list-last-and = { $head } and { $last }
cause-refusal-web-page = the server answered with a web page (Content-Type: { $media })
cause-refusal-text = the server answered with text (Content-Type: { $media })
cause-refusal-wrong-kind = the file is not of the expected kind (found: { $found }; expected: { $expected })
cause-refusal-wrong-kind-media = the file is not of the expected kind (found: { $found }; expected: { $expected }; Content-Type: { $media })
cause-refusal-wrong-kind-open = the file is not of the expected kind (found: { $found })
cause-refusal-wrong-kind-open-media = the file is not of the expected kind (found: { $found }; Content-Type: { $media })
duration-seconds =
    { $count ->
        [one] 1 second
       *[other] { $count } seconds
    }
cause-engine-invalid-url = The download address { $url } was refused: { $reason }.
cause-engine-host-not-allowed = Download refused: the host { $host } (from { $url }) is not on the list of allowed hosts.
cause-engine-host-not-allowed-redirect = Download refused: { $original } redirected to { $url }, and the host { $host } is not on the list of allowed hosts.
cause-engine-host-not-allowed-redirect-chain = Download refused: { $original } was redirected, { $via } redirected to { $url }, and the host { $host } is not on the list of allowed hosts.
cause-engine-insecure-url = Download refused: { $url } does not use HTTPS.
cause-engine-insecure-url-redirect = Download refused: { $original } redirected to { $url }, which does not use HTTPS.
cause-engine-insecure-url-redirect-chain = Download refused: { $original } was redirected, { $via } redirected to { $url }, which does not use HTTPS.
cause-engine-too-many-redirects =
    { $limit ->
        [0] Download refused: { $url } redirects, and no redirect is followed.
        [one] Download refused: { $url } redirects more than once.
       *[other] Download refused: { $url } redirects more than { $limit } times.
    }
cause-engine-http-status = The server answered with HTTP status { $status } for { $url }.
cause-engine-network = Cannot download { $url }: { $detail }
cause-engine-not-an-installer = The file from { $url } was refused: { $reason }.
cause-engine-too-large = Download refused: { $url } is larger than { $limit }.
cause-engine-digest-mismatch = The download from { $url } does not have the SHA-256 digest pinned by the catalog. Expected { $expected }, received { $actual }.
cause-engine-timeout = { $program } did not finish within { $duration } and was stopped.
cause-engine-cannot-run-unattended = { $app_id } cannot be installed without a window: { $obstacle }
cause-engine-receipt-format = { $path } was written in receipt format { $found }, and this version reads formats { $min } to { $expected }.
cause-engine-resume-format = { $path } was written in saved state format { $found }, and this version reads formats { $min } to { $expected }.
cause-engine-artifact-changed = The installer { $path } changed after it was saved: it was { $recorded } and is now { $actual }, so it is not run.
cause-engine-no-driver = No installer driver handles this source: { $source }.
cause-engine-missing-artifact = No downloaded installer is available for { $app_id }.
cause-engine-upgrade-not-supported = An update is not possible from this source: { $source }.
cause-engine-mixed-operation-kinds = The plan mixes operation kinds: the operation for { $app_id } is not of the same kind as the first one.
cause-engine-update-source-not-winget = The update for { $app_id } does not go through winget, and only winget can update.
cause-engine-inventory = Cannot read what is installed: { $detail }
identifier-kind-application = an application
identifier-kind-category = a category
identifier-kind-profile = a profile
cause-identifier-empty = it is empty
cause-identifier-too-long = it is too long
cause-identifier-forbidden-character = it may only contain lower case ASCII letters, digits, hyphens and dots
cause-identifier-edge-separator = it may not start or end with a hyphen or a dot
cause-core-chain-step = { $head } -> { $next }
cause-core-invalid-identifier = { $value } is not a valid identifier for { $kind }: { $reason }.
cause-core-priority-out-of-range = The priority { $value } is outside the allowed range.
cause-core-parse = Cannot parse { $path }: { $detail }
cause-core-named-twice-application = The profile { $path } names the application { $name } twice. Keep one of the two lines.
cause-core-named-twice-setting = The profile { $path } names the setting { $name } twice. Keep one of the two lines.
cause-core-named-twice-parent = The profile { $path } names the parent profile { $name } twice. Keep one of the two.
cause-core-min-version = The file { $path } asks for a minimum version of { $app_id }, which this version cannot check. Remove its min_version line.
cause-core-format-one = The file { $path } is in format { $found }, and this version reads format { $expected } only.
cause-core-format-range = The file { $path } is in format { $found }, and this version reads formats { $min } to { $expected }.
cause-core-duplicate-application = The application { $app_id } is declared more than once.
cause-core-unknown-application = The application { $app_id } is not in the catalog.
cause-core-unknown-profile = The profile { $name } is named as a parent, but the catalog does not have it.
cause-core-profile-cycle = Profile inheritance loops: { $chain }, then back to the first one.
cause-core-dependency-order-impossible = No installation order could be found. Could not be placed: { $names }. The list can include applications that only depend on one that is blocked.
cause-core-missing-embedded-file = The embedded catalog is missing the file { $name }.
cause-core-embedded-catalog-empty = This build carries no catalog: the embedded catalog holds no files under the { $directory } directory.

# What the shell, the profile writer and the planner can report. The first two are clauses that
# complete a banner, so they have no final period; what the system said is shown as it came.
cause-shell-refused = { $detail }
cause-shell-executable-unknown = WinForge cannot find its own file to start itself again: { $detail }
cause-shell-not-windows = this is not Windows, so there is no shell to ask
cause-save-serialize = it could not be turned into a TOML file: { $detail }
cause-elevation-not-written = the selection to hand to the new copy could not be written: { $cause }

## Why an operation failed, one sentence each

cause-failure-not-in-catalog = The catalog does not have this application.
cause-failure-not-detected = This application is not detected as installed, so it is not updated: updating something absent would be a reinstall.
cause-failure-detection-inconclusive = Detection could not determine whether this application is installed, so it is not updated. { $blocker }
cause-failure-elevation-required = This needs administrator permission, and this WinForge window does not have it. Start WinForge as an administrator and run the plan again.
cause-failure-source-not-supported = No driver handles this source: { $source }.
cause-failure-not-obtained = The installer could not be obtained. { $refusal }
cause-failure-could-not-start = The program could not be started or finished. { $refusal }
cause-failure-program-failed = The program that ran ({ $program }) failed. { $after }
cause-failure-unknown = WinForge read a reason it does not know.
cause-acquisition-address-refused = The download address was refused.
cause-acquisition-unreachable = The server could not be reached, or the transfer broke.
cause-acquisition-server-refused = The server answered with a status that is not a success.
cause-acquisition-not-runnable = What arrived is not an installer that can be run.
cause-acquisition-too-large = What the address serves is larger than the limit.
cause-acquisition-digest-mismatch = The installer does not have the SHA-256 digest it should have.
cause-acquisition-not-saved = The downloaded file could not be saved: { $failure }
cause-acquisition-not-downloaded = No download was made for this operation, so there is nothing to run.
cause-acquisition-unknown = WinForge read a reason it does not know.
cause-start-could-not-start = The program could not be started: { $failure }
cause-start-timed-out = The program ran for longer than the limit of { $duration } and was stopped.
cause-start-needs-window = The installer cannot run without a window: { $obstacle }
cause-start-log-unavailable = The log the program writes to could not be prepared: { $failure }
cause-start-no-file = The driver was given no installer file to run.
cause-start-update-not-supported = The driver for this source cannot carry out an update.
cause-start-unknown = WinForge read a reason it does not know.
cause-io-failure-not-found = it was not found
cause-io-failure-denied = access was denied
cause-io-failure-other = { $detail }
cause-io-failure-unknown = WinForge read a reason it does not know
cause-post-run-inconclusive = Detection could not confirm anything afterwards. { $blocker }
cause-post-run-not-found = The application was not found afterwards.
cause-post-run-versions = Detection read { $before } before and { $after } afterwards.
cause-post-run-no-version = no version
cause-post-run-unknown = WinForge read a reason it does not know.
cause-what-ran-winget = winget
cause-what-ran-chocolatey = Chocolatey
cause-what-ran-msiexec = msiexec
cause-what-ran-downloaded-file = the installer
cause-what-ran-unknown = a program this version does not know

# The window's update path. Every key below is the update wording of a key above: the words of a
# run of updates are chosen by the kind of plan, and an update never says it installs. An
# update that cannot be read afterwards is "Not verified", and no text says "Updated" before
# the verdict is in.
nav-updates = Updates
updates-heading = Updates
updates-intro = WinForge asks winget once which of the applications in its catalog have a newer version, and builds a plan from the answer. Nothing changes until you press the button on that plan.
updates-outcomes-note = Each update is checked afterwards by reading the application's version again. The result can be Updated, Version unchanged, Older version, Not found afterwards, Not verified or Failed, and a result that needs a restart says so. When the version cannot be read, WinForge says so and does not claim that the update worked.
updates-scope-note = The plan holds only applications WinForge found on this computer. WinForge cannot put the previous version back.
updates-check = Check for updates
updates-checking = A check for updates is already running. It can take a minute or more, and this button works again when it ends.
update-check-failed-winget-missing = winget is not installed or cannot be started.
update-check-failed-exit = winget ended with exit code { $code }.
update-check-failed-run = winget gave no answer that could be read.
plan-building-update = Asking winget what has a newer version and building the plan...
plan-building-update-wait = This can take a minute or more: winget is asked about every application of the catalog, and each one is looked for again on this computer.
plan-building-elevated-update = WinForge, started as administrator, is rebuilding the plan you approved. The updates will start by themselves.
plan-summary-update = { $update } to update, { $skip } left out
plan-nothing-update = Nothing to update: winget lists no newer version for what WinForge found on this computer. That is what winget says, not proof that each application is current.
plan-update-not-asked = Not checked: none of the applications in the catalog has a winget source, so winget was not asked. Nothing is known about what has a newer version.
plan-update-not-checked = Not checked: { $detail } Nothing is known about what has a newer version, and this plan is empty for that reason only.
plan-update-winget-missing-next = Add winget with the button below, then press "Check for updates" again.
plan-update-winget-page = Open the winget page
plan-update-ticks-note = This plan looks at the whole catalog: the applications ticked on the applications page are not part of it. To see the plan of what you ticked, press "Review the plan" there.
plan-update-note = Each update brings an application to the version winget offers when it runs, which can be newer than the one listed here. WinForge cannot put the previous version back. When the version afterwards cannot be read, the result says Not verified and not Updated.
plan-heading-update = Update plan
plan-back-update = Back to updates
plan-start-update =
    Update { $count ->
        [one] 1 application
       *[other] { $count } applications
    }
plan-word-update = Update
plan-word-skip-update = Left out
plan-group-skipped-update = Left out ({ $count })
plan-op-offered-update = From version { $from } to version { $to }, as winget lists it now.
plan-op-per-user-update = Updates the copy that belongs to the account running WinForge.
plan-skipped-folded-update =
    { $count ->
        [one] 1 application was not found on this computer, or is not meant for this kind of computer: there is nothing to update.
       *[other] { $count } applications were not found on this computer, or are not meant for this kind of computer: there is nothing to update.
    }
progress-heading-update = Updating
progress-stages-note-update = Updates run one at a time, so at most one application shows Updating.
progress-cancel-update = Stop after the current update
progress-stopping-update = Stopping after the current update
progress-stopping-left-update =
    { $count ->
        [0] Nothing else is waiting.
        [one] 1 application will not be updated.
       *[other] { $count } applications will not be updated.
    }
state-downloaded-update = Downloaded, waiting to update
state-updating = Updating
state-updating-note = winget is running the update. It gives no progress, so there is no bar.
state-retrying-update = Waiting to retry ({ $attempt } of { $of })
state-retrying-note-update = Windows was busy, so this update is tried again.
state-checking-update = Reading the new version
state-checking-note-update = Reading the version again, check { $attempt }.
state-not-attempted-update = Not attempted
log-updating = { $name }: updating.
log-retrying-update = { $name }: Windows was busy, trying again ({ $attempt } of { $of }).
log-checking-update = { $name }: reading its version again, check { $attempt }.
log-ended-restart-update = The run stopped because an update started a restart.
after-cancelled-update =
    You stopped the run. { $count ->
        [one] 1 application was
       *[other] { $count } applications were
    } not updated.
after-restart-started-update =
    An update started a restart, so the run stopped. { $count ->
        [0] Nothing was left to do.
        [one] 1 application is left to do.
       *[other] { $count } applications are left to do.
    } Start WinForge again after the restart, open Updates and press "Check for updates": winget offers again what still has a newer version.
after-aborted-update =
    The run could not carry on: { $detail } { $count ->
        [one] 1 application was
       *[other] { $count } applications were
    } not updated.
banner-elevation-failed-update = Administrator permission was not given: { $detail } Nothing was updated. To try again, press the update button again and answer "Yes" in the Windows window (it may ask for an administrator password).
banner-elevation-not-prepared-update = The administrator prompt could not be asked for: { $detail } Nothing was updated.
banner-tool-missing-update = { $tool } is not installed on this computer, or Windows cannot find it for your account. It is needed for: { $applications }. Nothing was updated.
banner-tool-missing-winget-update = To add it, press the button below to open the page that shows how to install it, then check for updates again.
banner-plan-changed-since-approval-update = The plan changed between the moment it was approved and the moment this administrator copy rebuilt it. Nothing was updated. Read it again and press the button if it is still what you want.
plan-left-for-unelevated-update =
    { $count ->
        [one] Left for a run without administrator permission: this WinForge window was started as administrator, and this update does not need that permission. The application belongs to one account only: from that account, start WinForge normally (not with "Run as administrator") and press "Check for updates" again.
       *[other] Left for a run without administrator permission: this WinForge window was started as administrator, and these { $count } updates do not need that permission. The applications belong to one account only: from that account, start WinForge normally (not with "Run as administrator") and press "Check for updates" again.
    }
plan-will-leave-for-unelevated-update =
    { $count ->
        [one] Will be left for a run without administrator permission: WinForge restarts as administrator for this run and will not run this update, which does not need that permission. The application belongs to one account only: when that run is over, start WinForge normally from that account (not with "Run as administrator") and press "Check for updates" again.
       *[other] Will be left for a run without administrator permission: WinForge restarts as administrator for this run and will not run these { $count } updates, which do not need that permission. The applications belong to one account only: when that run is over, start WinForge normally from that account (not with "Run as administrator") and press "Check for updates" again.
    }
after-left-for-unelevated-reason-update = Not run here: this update does not need administrator permission, and this WinForge window was started as administrator. The application belongs to one account only: from that account, start WinForge normally and press "Check for updates" again.

# Closing the window while a run is going, and a second run refused by the run lock.
state-closing-note = WinForge closes once the step in progress ends (downloads or the current installation). Closing the window again quits at once, without recording what is left.
state-closing-note-update = WinForge closes once the step in progress ends (downloads or the current update). Closing the window again quits at once, without recording what is left.
cause-another-run = Another WinForge run is in progress for this account. Wait for it to end, then start again.

# Shipped profiles: how they are called and what they are for.
profile-name-base = Base
profile-name-office = Office
profile-name-gaming = Gaming
profile-name-enterprise = Enterprise
profile-name-personnel = Geek / Dev / AI
profile-about-base = The minimum for every PC: the Visual C++ and .NET runtimes, Java, a browser, a media player, an archiver, Notepad++ and PowerToys; diagnostic tools are offered but not ticked.
profile-about-office = Base, plus open source office tools: LibreOffice and Thunderbird ticked; the ArtCraft suite and open source creative and PDF tools are offered, and Microsoft 365 for households that have a subscription.
profile-about-gaming = Base, plus the Steam and Epic Games launchers; other game stores and video recording are offered.
profile-about-enterprise = Base, plus compliance tools, a hardened configuration and IT management utilities.
profile-about-personnel = Geek, development and AI: Git, VS Code, Python, Node.js LTS, PowerShell 7, Everything and LM Studio ticked; containers, AI assistants and network and diagnostic tools are offered.

## Saved profiles: changing them from the applications page
apps-profile-update = Update profile
apps-profile-save-as = Save as
apps-profile-rename = Rename
apps-profile-delete = Delete
apps-profile-confirm = Confirm
apps-profile-cancel = Cancel
apps-profile-name-label = Name:
apps-profile-name-rule = Lower case letters, digits, hyphens and dots only.
apps-profile-shipped-note = A profile that ships with WinForge is never changed. Save a copy under another name to adapt it.
apps-profile-nothing-ticked = Tick at least one application to save or update a profile.
apps-profile-unchanged = The ticks are the ones of the profile: there is nothing to update.
apps-profile-delete-ask = Delete the profile { $name }? Its file will be removed and this cannot be undone.
apps-profile-problem = The saved profile { $path } cannot be used: { $detail }
apps-profile-problem-empty = The saved profile { $path } ticks neither an application nor a setting.
apps-row-per-user = Installed only for the account running WinForge: other users of this computer will not have it.
banner-profile-updated = The profile { $name } was updated.
banner-profile-renamed = The profile { $from } is now called { $to }.
banner-profile-deleted = The profile { $name } was deleted.
banner-profile-store-failed = The profile could not be changed: { $detail }

## Why a saved profile could not be written, one sentence each
store-invalid-name = This name cannot be used: { $reason }.
store-reserved = { $name } is a reserved Windows name and cannot be used.
store-taken-shipped = The name { $name } belongs to a profile that ships with WinForge. Choose another one.
store-taken-overlay = The name { $name } belongs to a profile of the catalog overlay. Choose another one.
store-taken-user = The name { $name } is already used by the saved profile { $path }. Choose another one.
store-folder-exists = The folder { $path } already exists, so nothing was written there.
store-not-found = No saved profile is named { $name }.
store-ambiguous = { $count } saved profiles are named { $name }.
store-changed = The file { $path } changed since WinForge read it. The list was read again: check the profile, then try again.
store-empty = Tick at least one application first: a profile must tick an application or a setting.
store-serialize = The profile could not be turned into a TOML file: { $detail }

# The preferences: the theme and the language of the window.
nav-preferences = Preferences
preferences-heading = Preferences
preferences-relay-note = WinForge opened this window itself to carry out a plan you approved. Choose the theme and the language in the window you open yourself.
preferences-file-unreadable = Your saved preferences could not be read. WinForge left the file as it is. { $detail }
preferences-file-later = Your preferences were saved by a newer version of WinForge (format { $found }, this version reads format { $expected }). WinForge left the file as it is: { $path }
preferences-theme-title = Theme
preferences-theme-dracula = Dracula (dark)
preferences-theme-light = Light
preferences-theme-not-saved = This theme stays until WinForge closes, but it was not saved. { $detail }
preferences-language-title = Language
preferences-language-windows = Windows language
preferences-language-english = English
preferences-language-french = Français
preferences-language-note = The language changes the next time WinForge opens.
preferences-language-not-saved = Your choice of language was not saved, so it will not apply the next time WinForge opens. { $detail }
preferences-not-saved-file = WinForge never saves over a preferences file it cannot use.
preferences-not-saved-no-folder = Windows gave WinForge no folder for its preferences.
preferences-not-saved-form = The preferences could not be written as text: { $detail }
