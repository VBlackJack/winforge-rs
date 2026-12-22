# Copyright 2026 Julien Bombled
# Licensed under the Apache License, Version 2.0. See LICENSE.
#
# Every sentence the winforge command line prints. Keys are <area>-<thing>-<detail>: a
# Fluent identifier cannot contain a dot, so the hyphen takes the place of the dot of the
# workspace convention (plan.skipped.already-present is plan-skipped-already-present).
#
# The causes the core reports (why detection cannot run, why an installer cannot be
# silent) are typed, and each has a message below. What still arrives as free text (what an
# installer printed, the detail of a failure, a message from the operating system) is
# inserted as it is, in a variable of its own.

## Command line: what --help says

cli-about = Install, check and remove Windows applications from a catalog. With no command, a profile.toml beside this program is offered for installation.
# clap writes the colon after these three headings itself.
cli-heading-usage = Usage:
cli-heading-commands = Commands
cli-heading-options = Options
cli-heading-arguments = Arguments

cli-arg-help = Show this help.
cli-arg-version = Show the version.
cli-arg-language = The language of the messages: en or fr. Default: the language of Windows.
cli-arg-json = Print results as JSON, for scripts.
cli-arg-quiet = Print less while working.
cli-arg-catalog = A folder of catalog entries that adds to and overrides the shipped ones.

cli-command-list = List the applications in the catalog.
cli-command-search = Search the applications by name, description or tag.
cli-command-status = Show whether applications are installed.
cli-command-profiles = List the profiles: the shipped ones, those of the catalog folder and the ones you saved, with where each comes from and how many applications it selects. Subcommands save, rename and delete manage the saved ones.
cli-command-save-profile = Write a selection as a profile file: the file that goes next to this program so that a double click installs it. The selection is built as for "plan" and "install".
cli-command-plan =Show what an installation would do, and what it would not, without doing it.
cli-command-install = Install applications, after showing the plan and asking.
cli-command-update = Update applications through winget, after showing the plan and asking. The previous version cannot be put back by this program.
cli-command-resume = Pick up what a restart interrupted: show the plan for what is left, ask, then install it.
cli-command-receipts = Show what past installations did.
cli-command-receipts-list = List the receipts.
cli-command-receipts-show = Show one receipt.
cli-command-uninstall = Remove applications that WinForge installed.
cli-command-settings = List, check and apply Windows settings. Without a subcommand, lists them.
cli-command-settings-list = List the settings the catalog has. The registry is not read.
cli-command-settings-status = List the settings and show what is in place for each.
cli-command-settings-apply = Apply settings to the account running this program, after showing what will change and asking. The values they replace are kept in a record.
cli-command-settings-show = Show the record of one settings run.
cli-command-catalog = Check or convert the catalog.
cli-command-catalog-validate = Load the catalog and report what this program cannot do with it.
cli-command-catalog-import-legacy = Convert the catalog of the product being replaced.

cli-arg-list-category = Only this category.
cli-arg-list-installed = Only what is installed.
cli-arg-list-available = Only what is not installed and could be.
cli-arg-search-text = The words to look for.
cli-arg-status-apps = The applications to check. Default: all of them.
cli-arg-status-updates = Also ask winget which applications it offers a newer version of. It takes about twenty seconds.
cli-arg-profile = A shipped profile name (see "winforge profiles") or a profile file to take the selection from. A value with a slash or a backslash, ending in .toml, or naming an existing file is a file.
cli-arg-selection-apps = Applications to add to the profile's.
cli-arg-save-destination = The file to write, or a folder to write profile.toml in. A value ending in a slash or a backslash is a folder, and so is one that exists as a folder.
cli-arg-save-name = The name declared in the file. Default: the shipped profile named by --profile. Lower case letters, digits, hyphens and dots only.
cli-arg-save-description = The line on who the profile is for. Default: none.
cli-arg-save-force = Replace the file when it already exists.
cli-arg-install-yes =Do not ask for confirmation.
cli-arg-install-dry-run = Show the plan and stop.
cli-arg-update-yes = Do not ask for confirmation.
cli-arg-update-dry-run = Show the plan and stop.
cli-arg-resume-yes = Do not ask for confirmation.
cli-arg-resume-dry-run = Show the plan and stop.
cli-arg-resume-list = List the interrupted runs and stop.
cli-arg-resume-forget = Set the newest interrupted run aside, so that it is not offered again.
cli-arg-receipts-plan-id = The plan identifier, as "receipts list" shows it.
cli-arg-uninstall-apps = The applications to remove.
cli-arg-uninstall-yes = Do not ask for confirmation. An application is then left for you to confirm when nothing shows that its Windows entry appeared during the installation, unless a package manager removes it.
cli-arg-import-root = The folder of the old product.
cli-arg-settings-status-ids = The settings to check. Default: all of them.
cli-arg-settings-apply-ids = The settings to apply.
cli-arg-settings-apply-yes = Do not ask for confirmation.
cli-arg-settings-profile = A shipped profile name, a saved profile name or a profile file: the settings it ticks are used in place of the ones named.
cli-arg-settings-show-plan-id = The plan identifier of the run, as the run printed it.

cli-value-app = APP
cli-value-setting = SETTING
cli-value-category = CATEGORY
cli-value-profile = PROFILE
cli-value-folder = FOLDER
cli-value-destination = DESTINATION
cli-value-name = NAME
cli-value-description = TEXT
cli-value-language = LANGUAGE
cli-value-plan-id = PLAN_ID
cli-value-text = TEXT

## Prompts

prompt-hint = [y/N]
prompt-answers-yes = y, yes

## Sizes

size-bytes = { $value } B
size-kib = { $whole }.{ $fraction } KiB
size-mib = { $whole }.{ $fraction } MiB
size-gib = { $whole }.{ $fraction } GiB

## Tables and listings

table-header-id = ID
table-header-name = Name
table-header-category = Category
table-header-status = Status
table-header-plan = Plan
table-header-started = Started
table-header-result = Result
table-header-stopped = Stopped
table-header-reason = Why
table-header-left = Left
table-header-profile = Profile
table-header-description = Description
table-header-applications = Applications
table-header-settings = Settings
table-header-winget-installed = winget installed
table-header-winget-available = winget available
table-header-update = Update check

list-none = No application to show.
list-count =
    { $count ->
        [one] { $count } application.
       *[other] { $count } applications.
    }
profiles-none = No profile to show.
profiles-count =
    { $count ->
        [one] { $count } profile.
       *[other] { $count } profiles.
    }
save-profile-written =
    Wrote { $path }: the profile { $name } holds { $apps ->
        [one] { $apps } application
       *[other] { $apps } applications
    } and { $settings ->
        [one] { $settings } setting
       *[other] { $settings } settings
    }. Put that file next to WinForge and hand the folder on.
search-none =No application matches "{ $text }".

status-installed = installed
status-installed-version = installed (version { $version })
status-absent = not installed
status-unsupported = cannot tell ({ $reason })
status-failed = could not check ({ $reason })
status-not-in-catalog = not in the catalog

## What winget says about newer versions (status --updates)
# These sentences attribute: they say what winget reports and never that an application is
# or is not current.

updates-asking = Asking winget which applications have a newer version. This takes about twenty seconds.
updates-offers-none = winget offers no newer version for any application.
updates-offers-count =
    { $count ->
        [one] winget offers a newer version for { $count } application.
       *[other] winget offers a newer version for { $count } applications.
    }
updates-unchecked-none = Every application was compared with winget.
updates-unchecked-count =
    { $count ->
        [one] { $count } application could not be checked against winget.
       *[other] { $count } applications could not be checked against winget.
    }
update-offers-newer = winget offers { $available }
update-not-listed = not listed by winget
update-installed-unreadable = winget offers { $available } but cannot read the installed version
update-several-installs = winget lists several installs, not compared
update-row-unreadable = the winget row could not be read
update-store-source = listed by the Store source, not compared
update-no-winget-source = no winget source in the catalog
update-prefers-source = updated through { $source }, not checked
update-not-checked = not checked
update-failed-winget-missing = winget is not installed or cannot be started, so no update was checked.
update-failed-source = winget ended with exit code { $exit_code }, so no update was checked.
update-failed-run = winget gave no answer that could be read ({ $detail }), so no update was checked.

update-gap-check-failed = the update check gave no answer, so nothing is known about it
update-gap-winget-did-not-list = winget did not list it, which does not prove it is current
update-gap-installed-version-unreadable = winget lists it (version { $available } offered) but could not read the installed version
update-gap-several-installs = winget lists it twice, so there are two installs and not one
update-gap-row-unreadable = winget's row for it could not be trusted
update-gap-store-source = winget lists it from the Store source, whose versions are not compared
update-gap-no-winget-source = it declares no winget source
update-gap-prefers-another-source = it asks to be updated from { $source }, which this program does not do

## Why detection cannot decide, and why an installer cannot run without a window

detection-obstacle-command = detection by running a command is not implemented yet
detection-obstacle-store-app = a Store package could not be checked: a list of registered packages could not be read (the provisioned list needs administrator permission)
detection-obstacle-windows-feature = detection of a Windows optional feature is not implemented yet
detection-failure-no-candidate = the file rule lists no place to look
detection-failure-too-many-wildcards = the path { $path } has more than one wildcard, and only one * is supported
detection-failure-leaves-known-folder = the path { $path } leaves its known folder
detection-failure-missing-environment = the environment variable { $variable } is not set
detection-failure-path-unreadable = could not look at { $path }: { $detail }
detection-failure-registry-unreadable = could not read the registry key { $key }: { $detail }
detection-failure-unsupported-platform = this inventory reads the Windows registry and only works on Windows
detection-failure-other = { $detail }
detection-failure-unknown = this program read a reason it does not know
detection-obstacle-unknown = this program read a reason it does not know
detection-blocker-unknown = this program read a reason it does not know
unattended-obstacle-response-file-required = InstallShield needs a response file recorded with /r and replayed with /s /f1
unattended-obstacle-deployed-by-package-manager = an MSIX package is deployed through the package manager, not run
unattended-obstacle-family-not-recorded = there is no installer family this version can act on
unattended-obstacle-needs-window = no more precise reason is recorded

## The plan

environment-physical-machine = a physical computer
environment-windows-sandbox = Windows Sandbox
environment-hyper-v = a Hyper-V virtual machine
environment-vmware = a VMware virtual machine
environment-virtualbox = a VirtualBox virtual machine

plan-title = Plan { $id }
plan-operations-none = Nothing to install.
plan-operations-heading =
    { $count ->
        [one] To install, in this order ({ $count } application):
       *[other] To install, in this order ({ $count } applications):
    }
plan-operation = { $index }. { $name } ({ $id }) - { $source } { $identifier }
plan-operation-required-by = needed by { $app }: { $reason }
plan-operation-elevation = needs administrator permission
plan-operation-per-user = installs only for the account running WinForge, so other users of this computer will not have it, and is never run elevated

plan-skipped-none = Nothing is left out.
plan-skipped-heading =
    { $count ->
        [one] Left out ({ $count } application), with the reason:
       *[other] Left out ({ $count } applications), with the reason:
    }
plan-skipped = - { $name } ({ $id }): { $reason }
plan-skipped-already-present = already installed
plan-skipped-already-present-version = already installed (version { $version })
plan-skipped-no-source = no source this program can install from
plan-skipped-cannot-run-unattended = its installer cannot run without a window: { $obstacle }
plan-skipped-detection-unsupported = cannot tell whether it is installed, so it is left alone: { $reason }
plan-skipped-excluded = not installed on this kind of computer: { $environment }
plan-skipped-not-in-catalog = not in the catalog
plan-skipped-not-installed = not installed, so there is nothing to update
plan-skipped-unknown = this program read a reason it does not know
plan-skipped-no-update-offered = no update planned, because { $reason }
plan-skipped-presence-disputed = this program does not find it, but winget sees { $installed } installed and offers { $available }. The two disagree: that is reported here and not settled, and nothing is planned for it

plan-summary = { $install } to install, { $skipped } left out.
plan-needs-elevation = Administrator permission is needed for: { $apps }.

update-plan-heading =
    { $count ->
        [one] winget offers a newer version for { $count } application, in this order:
       *[other] winget offers a newer version for { $count } applications, in this order:
    }
update-plan-operation = { $index }. { $name } ({ $id }) - winget sees { $installed } installed and offers { $available }
update-plan-operation-no-versions = { $index }. { $name } ({ $id }) - the plan holds an update for it but does not carry winget's versions
update-plan-nothing-newer = winget offers no newer version for any selected application.
update-plan-not-asked = winget was not asked: no selected application declares a winget source, so there was nothing to ask it about.
update-plan-summary =
    { $offered ->
        [one] { $offered } update planned
       *[other] { $offered } updates planned
    }, { $skipped } left out.
update-plan-check-failed = The update check gave no answer, so what follows is not an answer about whether anything is up to date.

## Outcomes, as a clause after the application name

outcome-installed = installed
outcome-installed-version = installed (version { $version })
outcome-already-present = already installed
outcome-already-present-version = already installed (version { $version })
outcome-pending-restart = installed, restart the computer to finish
outcome-not-detected = the installer reported success (code { $code }) but the application was not found afterwards, so it counts as failed
outcome-failed = failed: { $detail }
outcome-failed-code = failed with code { $code }: { $detail }
outcome-skipped = skipped: { $reason }
outcome-updated = updated from version { $from } to version { $to }
outcome-updated-pending-restart-none = winget reported the update, restart the computer to finish (no version could be read before or afterwards, and the new version cannot be read until the restart)
outcome-updated-pending-restart-before = winget reported the update, restart the computer to finish (version { $before } was read before and none afterwards, and the new version cannot be read until the restart)
outcome-updated-pending-restart-after = winget reported the update, restart the computer to finish (no version was read before and { $after } afterwards, and the new version cannot be read until the restart)
outcome-updated-pending-restart-moved = winget reported the update and version { $before } became { $after }, restart the computer to finish
outcome-updated-pending-restart-both = winget reported the update, restart the computer to finish (version { $before } was read before and { $after } afterwards, and the new version cannot be read until the restart)
outcome-update-did-not-move = the update ran but the version did not move: { $before } before, { $after } afterwards, which is not a newer release, so it counts as failed
outcome-update-not-detected = the update ran but the application was not found afterwards, so it counts as failed
outcome-update-not-detected-before = the update ran, version { $before } was read before, but the application was not found afterwards, so it counts as failed
outcome-update-moved-backwards = the version read went from { $from } to the older { $to } after the update, so it counts as failed
outcome-update-unverified-none = the update ran but no version could be read before or afterwards, so it is not known whether it worked
outcome-update-unverified-before = the update ran, version { $before } was read before and none afterwards, so it is not known whether it worked
outcome-update-unverified-after = the update ran, no version was read before and { $after } afterwards, so it is not known whether it worked
outcome-update-unverified-blocker = the update ran but detection could not look afterwards ({ $blocker }), so it is not known whether it worked
outcome-update-unverified-blocker-before = the update ran, version { $before } was read before, but detection could not look afterwards ({ $blocker }), so it is not known whether it worked
outcome-update-unverified-both = the update ran, but the versions read, { $before } before and { $after } afterwards, cannot be compared, so it is not known whether it worked

## Installing

install-confirm =
    { $count ->
        [one] Install { $count } application now? { $hint }
       *[other] Install { $count } applications now? { $hint }
    }
install-declined = Cancelled. Nothing was installed.
install-nothing-to-do = There is nothing to install.
profile-settings-not-applied-note =
    { $count ->
        [one] The profile { $profile } also names { $count } setting. Install does not apply it; "winforge settings apply --profile { $profile }" does.
       *[other] The profile { $profile } also names { $count } settings. Install does not apply them; "winforge settings apply --profile { $profile }" does.
    }
install-needs-elevation =
    { $count ->
        [one] Nothing was installed: { $apps } needs administrator permission, so close WinForge and open it again with "Run as administrator".
       *[other] Nothing was installed: { $apps } need administrator permission, so close WinForge and open it again with "Run as administrator".
    }

install-tool-missing = Nothing was downloaded: { $tool } is not installed on this computer, and the plan needs it for { $apps }. Install { $tool }, then run this command again.

install-tool-missing-flag = Nothing was downloaded: { $tool } is not installed on this computer, and the plan needs it for { $apps }. Install { $tool }, or run this command again with { $flag } and WinForge will install it first.

## Installing winget first

cli-arg-install-install-winget = Install winget first if this computer has none. With --yes, this flag is the agreement to download and install it.
bootstrap-offer = { $tool } is not installed on this computer. WinForge can download about { $size } MB from { $hosts } and install { $tool } for { $account }. Download and install { $tool } now? { $hint }
bootstrap-declined = Cancelled. { $tool } was not installed, and no application was installed either.
bootstrap-account-known = the account { $account }
bootstrap-account-unknown = an account WinForge could not read
bootstrap-needs-elevation = Nothing was downloaded: installing { $tool } needs administrator permission, so close WinForge and open it again with "Run as administrator".
bootstrap-step-download = Downloading about { $size } MB to install { $tool }, this takes a few minutes...
bootstrap-step-deploy = Installing { $tool }...
bootstrap-step-check = Checking that { $tool } answers...
bootstrap-done = { $tool } is installed and answers.
bootstrap-failed-download = { $tool } was not installed: downloading { $file } failed ({ $cause }).
bootstrap-failed-deploy = { $tool } was not installed: installing { $file } failed ({ $cause }).
bootstrap-failed-check = { $tool } was installed but does not answer ({ $cause }).
bootstrap-kept = The downloaded files and the logs were kept in { $path }.
bootstrap-cause-http = the server answered HTTP { $status }
bootstrap-cause-network = the network failed
bootstrap-cause-too-small = the file is too small, { $bytes } bytes
bootstrap-cause-refused-host = the host { $host } is not allowed
bootstrap-cause-not-https = a link that is not HTTPS was refused
bootstrap-cause-redirects = too many redirects
bootstrap-cause-wrong-content = the file is not what was expected
bootstrap-cause-too-large = the file is too large
bootstrap-cause-io = a file could not be written
bootstrap-cause-other = the download failed
bootstrap-cause-exit = exit code { $code }
bootstrap-cause-hresult = error { $code }
bootstrap-cause-timeout = no end after { $seconds } seconds
bootstrap-cause-cannot-start = the program could not be started
bootstrap-cause-system-root = the system folder is not known

install-progress-started = [{ $index }/{ $total }] Installing { $name }...
install-progress-retrying = Another installation is running, trying { $name } again ({ $attempt } of { $of })...
install-progress-waiting = Waiting for { $name } to finish installing (check { $attempt })...
install-progress-notice = { $name }: { $message }
install-progress-finished = { $name }: { $outcome }
install-stopped-restart = Stopped: the installer of { $name } restarted the computer. The rest of the plan was not installed.
install-stopped-interrupted = Stopped before the end of the plan.
install-stopped-unknown = Stopped before the end of the plan, for a reason this program does not know.
install-resume-saved = What is left was saved in { $path }.
install-stop-requested = Stop requested. The installation in progress will finish, then the run will stop. Press Ctrl+C again to stop at once.
install-stopped-left =
    { $count ->
        [one] { $count } application was not installed: { $apps }. To install it, run "winforge resume".
       *[other] { $count } applications were not installed: { $apps }. To install them, run "winforge resume".
    }
install-warning = Warning: { $detail }
install-summary = { $succeeded } succeeded, { $failed } failed.
install-receipt-saved = The receipt was saved in { $path }.
install-restart-pending = Restart the computer to finish installing.
install-resume-waiting =
    { $count ->
        [one] A run that a restart interrupted is waiting: { $count } application is left (plan { $id }). It stays saved if you start a new plan. To pick it up instead, run "winforge resume".
       *[other] A run that a restart interrupted is waiting: { $count } applications are left (plan { $id }). It stays saved if you start a new plan. To pick it up instead, run "winforge resume".
    }

download-started = Downloading { $name }...
download-progress-percent = { $name }: { $percent }% ({ $done } of { $total })
download-progress-bytes = { $name }: { $done } received
download-finished = { $name }: downloaded ({ $size }), not checked against a published digest
download-finished-verified = { $name }: downloaded ({ $size }) and checked against its published digest
download-failed = { $name }: the download failed. { $message }

## Receipts

receipts-none = No receipt yet.
receipts-row-counts = { $succeeded } succeeded, { $failed } failed
receipts-row-counts-update = { $updated } updated, { $unverified } not verified, { $failed } failed
receipts-row-counts-unverified = { $succeeded } succeeded, { $unverified } not verified, { $failed } failed
receipts-unreadable = This receipt could not be read: { $detail }
receipts-all-unreadable =
    { $damaged ->
        [one] The only receipt could not be read, so there is none to list.
       *[other] None of the { $damaged } receipts could be read, so there is none to list.
    }
receipts-some-unreadable =
    { $damaged ->
        [one] Another receipt could not be read and is not listed here.
       *[other] { $damaged } other receipts could not be read and are not listed here.
    }

receipt-moment = { $moment } UTC
receipt-title = Plan { $id }, started { $started }
receipt-finished = Finished { $finished }
receipt-unfinished = Not finished
receipt-entry = { $name } ({ $id }): { $outcome }
receipt-entry-source = source { $source } { $identifier }, took { $whole }.{ $fraction } s
receipt-entry-source-millis = source { $source } { $identifier }, took { $millis } ms
receipt-entry-log = log: { $path }
receipt-entry-unverified = the installer was not checked against a published digest
receipt-summary = { $succeeded } succeeded, { $failed } failed.
receipt-summary-unverified = { $succeeded } succeeded, { $unverified } not verified, { $failed } failed.
receipt-restart-pending = Restart the computer to finish installing.
receipt-by-hand-heading = These cannot be removed silently, so WinForge will not run them for you:
receipt-by-hand-command = To remove { $name }, run this command yourself:
receipt-by-hand-none = { $name } publishes no way of removing it: use Windows Settings, Installed apps.

## Uninstalling

settings-none = The catalog has no setting.
settings-entry = { $id }: { $name }
settings-entry-description = { $description }
settings-location = { $hive }\{ $key }, value { $value }
settings-entry-location = { $location }, wanted: { $wanted }
settings-state-holds = In place: { $current }. Already as wanted, nothing would be written.
settings-state-differs = In place: { $current }. It would be changed.
settings-state-unreadable = Cannot be read: { $detail }. It would be left alone.
settings-value-dword = the number { $value }
settings-value-sz = the text "{ $value }"
settings-value-absent = no value
settings-value-other = a value of kind { $kind } that this program does not write
settings-value-unknown = not known
settings-apply-heading = Asked to apply:
settings-apply-entry = { $name } ({ $id }): { $location }, wanted: { $wanted }
settings-apply-account = This run changes HKEY_CURRENT_USER of the account { $account }. No other account of this computer is changed.
settings-apply-account-unknown = This run changes HKEY_CURRENT_USER of the account running this program, whose name the system did not give. No other account of this computer is changed.
settings-apply-elevated = This run is elevated.
settings-apply-confirm =
    { $count ->
        [one] Apply { $count } setting? { $hint }
       *[other] Apply { $count } settings? { $hint }
    }
settings-apply-declined = Cancelled. Nothing was changed.
settings-record-title = Settings run { $id }, started { $started }
settings-record-finished = Finished { $finished }.
settings-record-unfinished = This run did not finish.
settings-line-written = { $name } ({ $id }): set to { $wanted }. It was { $previous }.
settings-line-already = { $name } ({ $id }): already { $wanted }, nothing written.
settings-line-unrecorded = { $name } ({ $id }): whether it was written was not recorded. It was { $previous }.
settings-line-failed = { $name } ({ $id }): not changed. { $detail }
settings-record-summary = Written: { $written }. Already correct: { $already }. Failed: { $failed }.
settings-record-kept = The record of this run can be read again with "winforge settings show { $id }".
settings-explorer-note = Some of these changes do not appear until Explorer is restarted, or until you sign out and in again.

uninstall-list = Asked to remove:
uninstall-entry-registered = { $name }, by removing the Windows entry named { $registered }
uninstall-entry-registered-unsure = { $name }, by removing the Windows entry named { $registered }, though nothing shows that it appeared when WinForge installed the application: check that it is the right one
uninstall-entry-family = { $name }, by removing the Windows entry named { $registered }: the entry recorded for it was not found, this one is of the same product family, and nothing shows that it replaced the other: check that it is the right one
uninstall-registered-version = { $registered }, version { $version }
uninstall-entry-unattended = { $name }, by running the method this run recorded
uninstall-entry-by-hand = { $name }, which this program will not remove on its own: it shows you the command instead
uninstall-entry-by-hand-none = { $name }, which this program will not remove on its own, and no command to run was recorded for it
uninstall-entry-already-removed = { $name }, already removed, so nothing will be done
uninstall-entry-refused = { $name }, which will not be removed: { $reason }

uninstall-confirm =
    { $count ->
        [one] Remove { $count } application? { $hint }
       *[other] Remove { $count } applications? { $hint }
    }
uninstall-receipt-unreadable = This receipt could not be read, so it cannot say what was installed or how to remove it: { $detail }
uninstall-declined = Cancelled. Nothing was removed.
uninstall-removed = { $name } was removed.
uninstall-restart-pending = Restart the computer to finish removing it.
uninstall-failed = Could not remove { $name }: { $detail }
uninstall-by-hand = { $name } was not removed: { $reason }
uninstall-by-hand-command = Run this command yourself to remove it:
uninstall-by-hand-none = { $name } publishes no command to run: use Windows Settings, Installed apps.
uninstall-by-hand-confirm = To remove it, run "winforge uninstall { $id }" without --yes: it names the Windows entry and asks first.
uninstall-by-hand-elevated = To remove it, run "winforge uninstall { $id }" from a terminal opened with "Run as administrator", or use Windows Settings, Installed apps.
uninstall-by-hand-unelevated = To remove it, run "winforge uninstall { $id }" from a terminal opened without administrator permission, or use Windows Settings, Installed apps.
uninstall-by-hand-again = To remove it, run "winforge uninstall { $id }" again and check what it says will be removed.
uninstall-by-hand-settings = To remove it, use Windows Settings, Installed apps.
uninstall-already-removed = { $name } was already removed ({ $moment } UTC): nothing to do.
uninstall-stop-requested = Stop requested. The removal in progress will finish, then the run will stop. Press Ctrl+C again to stop at once.
uninstall-progress-started = [{ $index }/{ $total }] Removing { $name }...
uninstall-stopped-left =
    { $count ->
        [one] Stopped before the end of the list. { $count } application was not attempted: { $apps }. To remove it, run "winforge uninstall { $ids }".
       *[other] Stopped before the end of the list. { $count } applications were not attempted: { $apps }. To remove them, run "winforge uninstall { $ids }".
    }
removal-blocker-not-installed-by-this-run = it was not installed by this run
removal-blocker-method-not-recorded = no way of removing it was recorded
removal-blocker-publishes-no-quiet-command = it publishes no command that removes it without a window
removal-blocker-publishes-no-method = the application publishes no way of removing it
removal-blocker-manager-not-supported = the package manager { $manager } is not one this version can drive
removal-blocker-needs-elevation = it needs administrator permission and this run does not have it
removal-blocker-registry-not-read = the list of installed applications could not be read
removal-blocker-registration-not-found = its Windows entry was not found: it may have been updated or removed since
removal-blocker-registration-changed = its Windows entry now publishes another way of removing it than the one recorded
removal-blocker-weak-evidence = nothing shows that its Windows entry appeared during the installation, so it may belong to another application
removal-blocker-registered-for-one-account = it is registered for one account only, and this run has administrator permission
removal-blocker-program-not-a-full-path = its uninstall command does not start with the full path of an .exe on a drive of this computer
removal-blocker-program-outside-protected-folders = its uninstall program is not named by a path under Program Files, so it is not run with administrator permission
removal-blocker-identifier-not-plain = the identifier recorded for the package manager is not a valid one
removal-blocker-record-changed = what was recorded about it changed while the question was on screen
removal-blocker-only-the-family-matches = its Windows entry was not found, and nothing shows that the other one of the same product family replaced it
removal-blocker-listing-changed = what Windows lists for it has changed since the question was asked
removal-blocker-not-removed-for-the-computer = this run has administrator permission, so winget was only asked to remove it for the whole computer, and it could not
removal-blocker-not-found-by-winget = winget does not find it: it may have been removed since

## Catalog

validate-title = Catalog { $revision }: { $apps } applications, { $profiles } profiles, { $settings } settings.
validate-no-source-heading = No source this program can install from ({ $count }):
validate-detection-heading = Whether they are installed cannot be checked ({ $count }):
validate-unattended-heading = Installer cannot run without a window ({ $count }):
validate-entry = { $id } ({ $name })
validate-entry-reason = { $id } ({ $name }): { $reason }
validate-summary = { $affected } of { $total } applications have at least one of these gaps. They are expected and documented, so they do not make the catalog invalid.
validate-overlay = User catalog { $path }: { $added } added, { $replaced } replaced, { $profiles } profiles.
validate-consistent = No inconsistency found: every profile resolves and every dependency can be ordered.
validate-problems-heading = Inconsistencies in the catalog ({ $count }):
validate-problem-profile = profile { $profile } cannot be resolved: { $detail }
validate-problem-unknown-application = profile { $profile } names { $id }, which the catalog does not have
validate-problem-ordering = the dependencies cannot be put in order: { $detail }

import-written = Wrote { $applications } applications and { $profiles } profiles to { $path }.
import-not-written = Nothing was written. Pass --catalog with a folder to write the converted catalog there.

## Portable mode

portable-found = Found { $file } next to WinForge: using it as the profile.
portable-nothing-found = Nothing to do: give a command, or put a file named { $file } next to WinForge.
portable-press-enter = Press Enter to close this window.

## Errors

error-profile = This profile could not be used: { $detail }
error-profile-file-missing = The profile file { $path } does not exist.
error-profile-unknown = "{ $value }" is neither a profile this program has nor a file that exists. Profiles: { $known }. "winforge profiles" lists them.
error-profile-exists = The file { $path } already exists. Pass --force to replace it, or give another destination.
error-profile-name-missing = No profile name to write in the file: pass --name, or name a shipped profile with --profile to reuse its name.
error-profile-name-invalid = "{ $value }" is not a profile name: { $detail }. A name may hold lower case ASCII letters, digits, hyphens and dots, up to 64 characters, and may not start or end with a hyphen or a dot.
error-profile-serialize = The profile could not be turned into a file: { $detail }
error-current-executable = The path of this program could not be found, so it cannot be copied into the archive: { $detail }
error-catalog-directory-missing =The catalog folder { $path } does not exist.
error-invalid-application = "{ $value }" is not an application name: { $detail }
error-invalid-category = "{ $value }" is not a category name: { $detail }
error-applications-not-in-catalog =
    { $count ->
        [one] { $apps } is not in the catalog, so nothing was written: a file handed to somebody else must not name an application this program does not have. Check the spelling, or find it with "winforge search".
       *[other] { $apps } are not in the catalog, so nothing was written: a file handed to somebody else must not name applications this program does not have. Check the spelling, or find them with "winforge search".
    }
error-nothing-selected = Nothing is selected: name some applications, or pass --profile with a profile that ticks an application or a setting.
error-no-such-category = No application is in the category "{ $category }". Categories: { $known }.
error-setting-unknown = There is no setting named { $value }. The settings are: { $known }.
error-profile-setting-unknown = The profile { $profile } names a setting the catalog does not have: { $value }. The settings are: { $known }. Nothing was changed.
error-profile-ticks-no-setting = The profile { $profile } ticks no setting, so there is nothing to check or apply. Nothing was changed.
error-no-settings-record = There is no settings record for plan { $id }.
error-settings-record-format = { $path } is a settings record in format { $found }, and this version reads formats { $min } to { $expected }.
error-receipt-not-found = There is no receipt for plan { $id }. "winforge receipts" lists them.
error-no-receipt-for = No receipt shows that WinForge installed { $id }, so it will not remove it.
error-no-readable-receipt-for = No receipt that WinForge could read shows that it installed { $id }, so WinForge will not remove it.
error-io = Cannot access { $path }: { $detail }
error-output = Cannot write the output: { $detail }
error-json = Cannot produce JSON: { $detail }
error-no-home-directory = Cannot find your user folders.
error-import = The legacy catalog could not be imported: { $detail }

## Errors: what the catalog reports. Each key is a whole sentence.

core-error-invalid-identifier = "{ $value }" is not { $kind }: { $reason }.
core-error-priority-out-of-range = The priority { $value } is outside the allowed range.
core-error-read = Cannot read { $path }: { $detail }
core-error-read-not-found = Cannot read { $path }: the path was not found.
core-error-read-denied = Cannot read { $path }: access is denied.
core-error-parse = The file { $path } could not be loaded: { $detail }
core-error-named-twice-application = The profile { $path } names the application { $name } twice. Keep one of the two lines.
core-error-named-twice-setting = The profile { $path } names the setting { $name } twice. Keep one of the two lines.
core-error-named-twice-parent = The profile { $path } names the parent profile { $name } twice. Keep one of the two.
core-error-min-version = The file { $path } asks for a minimum version of { $app_id }, which this version cannot check. Remove its min_version line.
core-error-format-one = The file { $path } is in format { $found }, and this version reads format { $expected } only.
core-error-format-range = The file { $path } is in format { $found }, and this version reads formats { $min } to { $expected }.
core-error-duplicate-application = Two files declare the application { $app_id }.
core-error-unknown-application = The catalog has no application { $app_id }.
core-error-unknown-profile = The catalog has no profile { $name }.
core-error-profile-cycle = Profile inheritance forms a cycle: { $profiles }, then back to { $first }.
core-error-dependency-order-impossible = No installation order was found for the selected applications and their dependencies. Applications that could not be placed, in alphabetical order: { $unorderable }. This list is not a cycle: it holds every application still waiting when none could be placed, which can include applications that are on no cycle.
core-error-missing-embedded-file = The catalog built into this program is missing the file { $name }.
core-error-embedded-catalog-empty = This build carries no catalog: the catalog built into this program holds no files under the { $directory } directory.

identifier-kind-application = an application name
identifier-kind-category = a category name
identifier-kind-profile = a profile name

identifier-refusal-empty = it is empty
identifier-refusal-too-long = it is too long
identifier-refusal-forbidden-character = it may only contain lower case ASCII letters, digits, hyphens and dots
identifier-refusal-edge-separator = it may not start or end with a hyphen or a dot

## Errors: what the engine reports. Each key is a whole sentence.

io-action-create = Cannot create { $path }
io-action-save = Cannot save { $path }
io-action-write = Cannot write { $path }
io-action-list = Cannot list the contents of { $path }
io-action-mark-done = Cannot mark { $path } as done
io-action-read = Cannot read { $path }
io-action-share = Cannot share { $path } between two streams
io-action-open = Cannot open { $path }

engine-error-io = { $action }: { $detail }
engine-error-io-not-found = { $action }: the path was not found.
engine-error-io-denied = { $action }: access is denied.
engine-error-json = Cannot process { $path }: { $detail }
engine-error-json-at = Cannot process { $path }, at line { $line }, column { $column }: { $detail }
engine-error-invalid-url = The download address "{ $url }" was refused: { $reason }.
engine-error-host-not-allowed = The download was refused: the host { $host } is not on the list of allowed hosts (from { $url }).
engine-error-host-not-allowed-redirect = The download was refused: the host { $host } is not on the list of allowed hosts. { $original } redirected to { $url }.
engine-error-host-not-allowed-redirect-chain = The download was refused: the host { $host } is not on the list of allowed hosts. { $original } was redirected, and { $via } redirected to { $url }.
engine-error-insecure-url = The download was refused: { $url } is not an HTTPS address.
engine-error-insecure-url-redirect = The download was refused: { $original } redirected to { $url }, which is not an HTTPS address.
engine-error-insecure-url-redirect-chain = The download was refused: { $original } was redirected, and { $via } redirected to { $url }, which is not an HTTPS address.
engine-error-too-many-redirects =
    { $limit ->
        [0] Download refused: { $url } redirected, and no redirect is followed.
        [one] Download refused: { $url } redirected more than once.
       *[other] Download refused: { $url } redirected more than { $limit } times.
    }
engine-error-http-status = The server answered HTTP { $status } for { $url }.
engine-error-network = The request to { $url } failed: { $detail }
engine-error-not-an-installer = The download from { $url } was refused: { $reason }.
engine-error-too-large = The download from { $url } was refused: it is larger than { $limit }, the most that is allowed.
engine-error-digest-mismatch = The file from { $url } does not match the SHA256 digest the catalog pins: expected { $expected }, received { $actual }.
engine-error-tool-missing-winget = winget is not installed or is not on the PATH.
engine-error-tool-missing-choco = choco is not installed or is not on the PATH.
engine-error-tool-missing-uninstaller = The uninstall program recorded in the receipt could not be found.
engine-error-spawn = Cannot start { $program }: { $detail }
engine-error-spawn-not-found = Cannot start { $program }: it was not found.
engine-error-spawn-denied = Cannot start { $program }: access is denied.
engine-error-timeout =
    { $seconds ->
        [one] { $program } was stopped after running for more than { $seconds } second.
       *[other] { $program } was stopped after running for more than { $seconds } seconds.
    }
engine-error-cannot-run-unattended = The installer of { $app_id } cannot run without a window: { $obstacle }.
engine-error-receipt-format = The receipt { $path } is in format { $found }, and this version reads formats { $min } to { $expected }.
engine-error-resume-format = The saved state { $path } is in format { $found }, and this version reads formats { $min } to { $expected }.
engine-error-artifact-changed = The installer { $path } changed after it was saved: it was { $recorded } and is now { $actual }, so it is not run.
engine-error-no-driver = This program cannot install from { $source_kind }.
engine-error-missing-artifact = There is no downloaded file for { $app_id }, which needs one.
engine-error-upgrade-not-supported = This program cannot update an application through { $source_kind }.
engine-error-mixed-operation-kinds = The plan mixes kinds of operation, so nothing was run: the operation for { $app_id } is not the same kind as the first one.
engine-error-update-source-not-winget = Only winget can update, and the update for { $app_id } names another source.
engine-error-inventory = Cannot read what is installed: { $detail }

url-refusal-no-scheme = it has no scheme such as https://
url-refusal-unsupported-scheme = only http and https are supported
url-refusal-user-info = a user name in the address is not accepted
url-refusal-ipv6-host = an IPv6 address is not accepted
url-refusal-invalid-port = the port is not a number from 0 to 65535
url-refusal-no-host = it has no host

installer-refusal-declared-web-page = the server answered with a web page (Content-Type: { $media }), not an installer
installer-refusal-declared-text = the server answered with text (Content-Type: { $media }), not an installer
installer-refusal-wrong-kind =
    { $count ->
        [0] the file is { $found }, which is not what was expected
       *[other] the file is { $found }, which is not what was expected ({ $expected })
    }
installer-refusal-wrong-kind-declared = { $reason }; the server's Content-Type was { $media }

content-kind-portable-executable = a Windows executable
content-kind-windows-installer-package = a Windows Installer package
content-kind-html = a web page
content-kind-archive = a ZIP archive
content-kind-unrecognised = something that is not recognised

source-kind-winget = winget
source-kind-chocolatey = Chocolatey
source-kind-store = the Microsoft Store
source-kind-direct = a direct download from the vendor
source-kind-windows-feature = the optional features of Windows

## Where an application came from, in the compact line of a receipt

receipt-source-winget = winget
receipt-source-chocolatey = Chocolatey
receipt-source-store = Microsoft Store
receipt-source-direct = direct download
receipt-source-windows-feature = Windows feature

## Updating

update-confirm =
    { $count ->
        [one] Update { $count } application now? This program cannot put the previous version back. { $hint }
       *[other] Update { $count } applications now? This program cannot put the previous versions back. { $hint }
    }
update-declined = Cancelled. Nothing was updated.
update-needs-elevation =
    { $count ->
        [one] Nothing was updated: { $apps } needs administrator permission, so close WinForge and open it again with "Run as administrator".
       *[other] Nothing was updated: { $apps } need administrator permission, so close WinForge and open it again with "Run as administrator".
    }
update-progress-started = [{ $index }/{ $total }] Updating { $name }...
update-progress-retrying = Another installation is running, trying to update { $name } again ({ $attempt } of { $of })...
update-progress-waiting = Waiting for the version of { $name } to change (check { $attempt })...
update-stopped-restart = Stopped: the update of { $name } restarted the computer. The rest of the plan was not updated.
update-stop-requested = Stop requested. The update in progress will finish, then the run will stop. Press Ctrl+C again to stop at once.
update-stopped-left =
    { $count ->
        [one] { $count } application was not updated: { $apps }. To update it, run "winforge update { $ids }".
       *[other] { $count } applications were not updated: { $apps }. To update them, run "winforge update { $ids }".
    }
update-summary = { $updated } updated, { $unverified } not verified, { $failed } failed.
update-restart-pending = Restart the computer to finish updating.
update-resume-waiting =
    { $count ->
        [one] An update run that stopped is waiting: { $count } application is left (plan { $id }). It stays saved if you start a new plan. "winforge resume" cannot continue an update run. To update what is left, run "winforge update { $ids }". WinForge does not notice that it was done, so this message comes back until "winforge resume --forget".
       *[other] An update run that stopped is waiting: { $count } applications are left (plan { $id }). It stays saved if you start a new plan. "winforge resume" cannot continue an update run. To update what is left, run "winforge update { $ids }". WinForge does not notice that it was done, so this message comes back until "winforge resume --forget".
    }

## Resuming

resume-none = Nothing to pick up: no run stopped before the end of its plan.
resume-taken-up = The saved state this run had read is no longer waiting: another WinForge took it up, or it was set aside. There is nothing left for this one to do.
resume-unreadable = This saved state could not be read: { $detail }
resume-all-unreadable =
    { $damaged ->
        [one] The only saved state could not be read, so there is nothing to pick up from it.
       *[other] None of the { $damaged } saved states could be read, so there is nothing to pick up from them.
    }
resume-some-unreadable =
    { $damaged ->
        [one] Another saved state could not be read and is not counted here.
       *[other] { $damaged } other saved states could not be read and are not counted here.
    }
resume-damaged = This saved state could not be read, so it is not counted among the runs that are waiting: { $detail }
resume-intro =
    { $count ->
        [one] Picking up plan { $id }, which stopped { $stopped } because { $reason }. { $count } application was left. What the restart finished is checked again below.
       *[other] Picking up plan { $id }, which stopped { $stopped } because { $reason }. { $count } applications were left. What the restart finished is checked again below.
    }
resume-reason-restart = the installer of { $name } restarted the computer
resume-reason-interrupted = the run was interrupted
resume-reason-unknown = this program read a reason it does not know
resume-row-left =
    { $count ->
        [one] { $count } application
       *[other] { $count } applications
    }
resume-others-waiting =
    { $count ->
        [one] { $count } older interrupted run is also waiting. "winforge resume --list" shows them all.
       *[other] { $count } older interrupted runs are also waiting. "winforge resume --list" shows them all.
    }
resume-nothing-left = Everything that was left is already on the computer, so there is nothing to do.
resume-forgotten =
    { $count ->
        [one] The saved run of plan { $id }, which stopped { $stopped }, is set aside. { $count } application was left: { $apps }. It is not offered again. Its file is kept as { $file }.
       *[other] The saved run of plan { $id }, which stopped { $stopped }, is set aside. { $count } applications were left: { $apps }. It is not offered again. Its file is kept as { $file }.
    }
resume-update-refused =
    { $count ->
        [one] Plan { $id } was an update run that stopped { $stopped } because { $reason }. { $count } application is left: { $apps }. "winforge resume" cannot continue an update run, so the saved state was left as it is. To update what is left, run "winforge update { $ids }". WinForge does not notice that it was done, so this message comes back until "winforge resume --forget".
       *[other] Plan { $id } was an update run that stopped { $stopped } because { $reason }. { $count } applications are left: { $apps }. "winforge resume" cannot continue an update run, so the saved state was left as it is. To update what is left, run "winforge update { $ids }". WinForge does not notice that it was done, so this message comes back until "winforge resume --forget".
    }

## Why an operation failed, as a clause that follows "failed:"

failure-cause-not-in-catalog = the catalog does not have this application
failure-cause-not-detected = this application is not detected as installed, so it is not updated: updating something absent would be a reinstall
failure-cause-detection-inconclusive = detection could not determine whether this application is installed ({ $blocker }), so it is not updated
failure-cause-elevation-required = it needs administrator permission and this run does not have it: start WinForge as an administrator and run the plan again
failure-cause-source-not-supported = no driver handles this source: { $source }
failure-cause-not-obtained = the installer could not be obtained: { $refusal }
failure-cause-could-not-start = the program could not be started or finished: { $refusal }
failure-cause-program-failed = the program that ran ({ $program }) failed; { $after }
failure-cause-unknown = this program read a reason it does not know
acquisition-refusal-address-refused = the download address was refused
acquisition-refusal-unreachable = the server could not be reached, or the transfer broke
acquisition-refusal-server-refused = the server answered with a status that is not a success
acquisition-refusal-not-runnable = what arrived is not an installer that can be run
acquisition-refusal-too-large = what the address serves is larger than the limit
acquisition-refusal-digest-mismatch = the installer does not have the SHA256 digest it should have
acquisition-refusal-not-saved = the downloaded file could not be saved: { $failure }
acquisition-refusal-not-downloaded = no download was made for this operation, so there is nothing to run
acquisition-refusal-unknown = this program read a reason it does not know
start-refusal-could-not-start = the program could not be started: { $failure }
start-refusal-timed-out =
    { $seconds ->
        [one] the program ran for more than { $seconds } second and was stopped
       *[other] the program ran for more than { $seconds } seconds and was stopped
    }
start-refusal-needs-window = the installer cannot run without a window: { $obstacle }
start-refusal-log-unavailable = the log the program writes to could not be prepared: { $failure }
start-refusal-no-file = the driver was given no installer file to run
start-refusal-update-not-supported = the driver for this source cannot carry out an update
start-refusal-unknown = this program read a reason it does not know
io-failure-not-found = it was not found
io-failure-denied = access was denied
io-failure-other = { $detail }
io-failure-unknown = this program read a reason it does not know
post-run-inconclusive = detection could not confirm anything: { $blocker }
post-run-not-found = the application was not found afterwards
post-run-versions = detection read { $before } before and { $after } afterwards
post-run-no-version = no version
post-run-unknown = this program read a reason it does not know
what-ran-winget = winget
what-ran-chocolatey = Chocolatey
what-ran-msiexec = msiexec
what-ran-downloaded-file = the installer
what-ran-unknown = a program this version does not know

## The offline archive

cli-command-pack = Fetch the installers of a selection once into a folder, to install them later on a computer with no network. Every application must be a vendor installer this program can fetch and run without a window, or nothing is written.
cli-arg-pack-folder = The folder to write the archive in. It must not exist yet, or be empty.
cli-arg-offline-from = Install from an archive written by "winforge pack", with no network. Every file is checked before anything runs, and one that is missing or differs from what was packed refuses the whole run.

pack-written =
    { $count ->
        [one] Packed { $count } installer into { $path }.
       *[other] Packed { $count } installers into { $path }.
    }
pack-unpinned =
    { $count ->
        [one] The catalog pins no digest for { $apps }: the archive records the file as it was downloaded, so on the other computer its hash proves that the file is unchanged since it was packed, and no more.
       *[other] The catalog pins no digest for { $apps }: the archive records those files as they were downloaded, so on the other computer their hashes prove that the files are unchanged since they were packed, and no more.
    }
pack-next-step = To install from it, run: winforge install --from { $path }

archive-checked =
    { $count ->
        [one] { $count } installer in { $path } was checked and is the file that was packed.
       *[other] { $count } installers in { $path } were checked and are the files that were packed.
    }
archive-unpinned =
    { $count ->
        [one] The catalog pins no digest for { $apps }: the check shows that the file is unchanged since it was packed, not that it is what the vendor published.
       *[other] The catalog pins no digest for { $apps }: the check shows that the files are unchanged since they were packed, not that they are what the vendor published.
    }
archive-offline-resume = To carry on with no network, run "winforge install --from { $path }" again once the computer has restarted. "winforge resume" would plan again from the network.

archive-refused =
    { $count ->
        [one] The archive is refused: one application cannot be served from it.
       *[other] The archive is refused: { $count } applications cannot be served from it.
    }
archive-refusal = - { $app }: { $reason }
archive-refused-nothing-done = Nothing was done: an archive is all or nothing.
archive-reason-no-vendor-url = no vendor URL this program can follow, and an archive holds vendor installers only
archive-reason-not-packed = the archive has no installer for it
archive-reason-url-changed = the catalog declares { $current } now, and the archive was packed from { $packed }
archive-reason-unsafe-file-name = the manifest names its file { $file }, which is not a plain file name
archive-reason-file-missing = the file { $file } is not in the archive
archive-reason-unreadable = the file could not be read: { $detail }
archive-reason-reparse-point = { $file } is reached through a symbolic link or a junction, and an archive holds plain files only
archive-reason-changed = the file is not the one that was packed: its SHA256 is { $actual } and the manifest records { $expected }
archive-reason-pin-mismatch = the file does not match the digest the catalog pins: its SHA256 is { $actual } and the catalog pins { $expected }
archive-reason-bad-signature = the file is not an installer: its first bytes say it is { $found }
archive-download-failed = Could not fetch the installer of { $app }, so nothing was written: { $detail }
archive-destination-not-empty = { $path } is not empty. Pack into a folder that does not exist yet, or into an empty one.
archive-manifest-missing = There is no manifest at { $path }: this folder is not an archive written by "winforge pack", or writing it was cut short.
archive-manifest-format = The archive manifest is in format { $found }, and this version reads formats { $min } to { $expected }.

## The exit codes in the help, a usage error, and a bootstrap file that changed

cli-help-exit-codes =
    Exit codes:
      0  The command did what was asked.
      1  The command failed, or an installation or a removal ended as a problem.
      2  The command line was not understood.
      3  The plan needs administrator permission and this run does not have it.
      4  Something is left for you to do by hand, such as an uninstall command to run.
      5  You were asked to confirm and did not.
      6  The plan needs a program this computer does not have, such as winget.
      7  The run did not attempt everything it was asked to: an installation or an update
         that left a resume state with work in it, or a removal that left entries unattempted.
         A second Ctrl+C ends the process at once with this code.

    A failure is never masked: when several apply, 1 wins over 7, and 7 over 4.
cli-usage-error = Error: { $message }
cli-usage-unknown-argument = { $argument } was not expected here
cli-usage-unknown-command = the command { $command } is not known
cli-usage-invalid-value = the value "{ $value }" is not valid for { $argument }
cli-usage-accepted-values = accepted values: { $values }
cli-usage-missing = missing from the command line: { $arguments }
cli-usage-conflict = { $argument } cannot be used together with { $other }
cli-usage-suggestion = Did you mean { $suggestion }?
cli-usage-other = the command line was not understood
cli-usage-more = Run "winforge --help" for the list of commands and options.
bootstrap-cause-changed = the file changed after it was downloaded

## Run lock, offline archive launched by a double click, waiting console

error-run-busy = Another WinForge run is in progress for this account. Wait for it to end, then start this one again.
portable-archive-refused = This folder is an offline archive, and a double-click does not use it. Open a command prompt and type:
portable-archive-command = "{ $program }" install --from "{ $folder }"
portable-archive-command-powershell = In PowerShell: & "{ $program }" install --from "{ $folder }"
profile-about-base = The minimum for every PC: the Visual C++ and .NET runtimes, Java, a browser, a media player, an archiver, Notepad++ and PowerToys; diagnostic tools are offered but not ticked.
profile-about-office = Base, plus open source office tools: LibreOffice and Thunderbird ticked; the ArtCraft suite and open source creative and PDF tools are offered, and Microsoft 365 for households that have a subscription.
profile-about-gaming = Base, plus the Steam and Epic Games launchers; other game stores and video recording are offered.
profile-about-enterprise = Base, plus compliance tools, a hardened configuration and IT management utilities.
profile-about-personnel = Geek, development and AI: Git, VS Code, Python, Node.js LTS, PowerShell 7, Everything and LM Studio ticked; containers, AI assistants and network and diagnostic tools are offered.

cli-command-profiles-save = Save a selection as a profile of your own, or replace one you saved. The selection is the profile given with --from plus the applications listed, minus those named with --without. With --update and no --from, it starts from the applications the saved profile already ticks.
cli-command-profiles-rename = Give a saved profile another name.
cli-command-profiles-delete = Delete a saved profile. It asks first unless --yes is given; a reader with no terminal counts as a no.
cli-arg-profiles-save-name = The name to save the profile under. Lower case letters, digits, hyphens and dots only. A name that ships with the program cannot be used.
cli-arg-profiles-save-from = A profile to take the selection from: a shipped or saved profile name, or a profile file.
cli-arg-profiles-save-apps = Applications to add to the selection.
cli-arg-profiles-save-without = Applications to take out of the selection. Put it after the others, since it takes every word that follows.
cli-arg-profiles-save-description = The line on who the profile is for. Default: the one of the profile given with --from, or, with --update, the one already saved.
cli-arg-profiles-save-update = Replace the saved profile of that name, which must exist, instead of creating a new one. Without --from, the applications it already ticks are kept and the ones listed are added.
cli-arg-profiles-rename-old = The name the saved profile has.
cli-arg-profiles-rename-new = The name it is to have.
cli-arg-profiles-delete-name = The name of the saved profile. A saved file that cannot be read can be deleted by the name of its folder.
cli-arg-profiles-delete-yes = Do not ask for confirmation.

table-header-origin = Origin
profiles-origin-shipped = shipped
profiles-origin-overlay = catalog folder
profiles-origin-user = saved
profiles-problem = { $name } ({ $path }) cannot be used: { $problem }
profiles-problem-unknown-apps = it ticks applications this catalog does not have: { $apps }
profiles-problem-empty = it ticks neither an application nor a setting
profiles-saved =
    Saved { $path }: the profile { $name } holds { $apps ->
        [one] { $apps } application
       *[other] { $apps } applications
    } and { $settings ->
        [one] { $settings } setting
       *[other] { $settings } settings
    }.
profiles-saved-per-user = { $app } is installed only for the account running WinForge: other users of this computer will not have it.
profiles-renamed = The profile { $old } is now { $new }: { $path }
profiles-delete-confirm = Delete the profile { $name } ({ $path })? { $hint }
profiles-delete-declined = Cancelled. Nothing was deleted.
profiles-deleted = Deleted the profile { $name }: { $path }

error-store-reserved = "{ $name }" is a name Windows reserves for devices and cannot name a profile.
error-store-taken-shipped = The name "{ $name }" belongs to a profile that ships with the program. Choose another one.
error-store-taken-overlay = The name "{ $name }" belongs to a profile of the catalog folder. Choose another one.
error-store-taken-user = A saved profile is already named "{ $name }": { $path }. Choose another name, or pass --update to replace it.
error-store-taken-user-rename = A saved profile is already named "{ $name }": { $path }. Choose another name.
error-store-folder-exists = The folder { $path } already exists and is not written into. Choose another name.
error-store-not-found = No saved profile is named "{ $name }". "winforge profiles" lists them.
error-store-ambiguous = Several saved profiles are named "{ $name }": { $files }. Remove or rename the extra ones by hand.
error-store-changed = The file { $path } changed since it was read. Nothing was written; run the command again.
error-store-empty = The profile would tick neither an application nor a setting. Nothing was written.
error-store-io = Cannot access { $path }: { $detail }
error-store-serialize = The profile could not be turned into a file: { $detail }
error-profile-in-both = "{ $name }" is both a profile of the catalog and a saved profile ({ $path }), so it is not clear which one is meant. Rename the saved one, or pass the path of the file.
