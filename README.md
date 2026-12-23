# winforge-rs

[Francais](README.fr.md)

**Set up a Windows PC in one go: pick the applications, look at the plan, let it run.**

WinForge is a portable folder that installs and updates Windows applications
from a catalog you own. Put it in a folder with a `profile.toml`, hand the folder to
somebody, and a double click on `winforge-gui.exe` (today the window; `winforge.exe` is the
command line) shows the plan for the selection. The window writes that file, and so does
`winforge save-profile`.

Status: **a second pre-release, v0.1.0-pre.2, is published on [GitHub Releases](https://github.com/VBlackJack/winforge-rs/releases).** It is a
pre-version: the file formats (profile, receipts, resume state, configuration) may change in
a later version with no migration. The binaries are not signed, so Windows SmartScreen warns
("Windows protected your PC": More info, then Run anyway). See the
[release notes](docs/release-notes/v0.1.0-pre.2.md) for its known limits and for what was not
tried on a real computer, and [docs/format.md](docs/format.md) for what each file on disk is, which numbers each reader
accepts, and what is deliberately not promised.

## Why another one of these

| | Ninite | winget / UniGetUI | WinForge |
| --- | --- | --- | --- |
| Catalog you can add to | no | yes | yes |
| Works with nothing pre-installed | yes | needs App Installer | bootstraps it |
| Offline or air-gapped | no | partly | first slice, command line only |
| Updates without paying | no | yes | yes |
| Says what it cannot do | no | partly | yes, by design |
| Portable, no runtime to install | yes | .NET for UniGetUI | yes |
| Open source | no | yes | Apache 2.0 |

## What it will not pretend to do

These are deliberate limits, written down so nobody has to discover them.

- **It does not decline bundled extras.** Doing that means shipping the vendor enterprise
  installer, and most applications do not have one. Where the catalog has one, it is used.
- **It removes only what it can remove silently.** Removal is done on the command line, with
  `winforge uninstall <application>`: the window has no button for it, and only an application
  that WinForge installed can be removed. An application installed for the whole computer is
  removed from a terminal opened with administrator permission, one installed for a single
  account from a terminal opened without it. About a third of installed packages
  publish a quiet uninstall command. For the rest, the command is shown to you to run,
  not run behind your back. Before it runs one, it checks that Windows still lists the
  application with that same command. When that is no longer true, which happens after some
  updates, it says so and leaves the application alone. The one exception is an application
  installed through Windows Installer whose entry is gone: when one other product of the same
  family is there, it names it and asks, from a terminal with administrator permission if it is
  installed for the whole computer. With `--yes`, it also leaves aside an
  application when nothing shows that its Windows entry appeared during the installation,
  unless a package manager removes it: run the command without `--yes`, check the name it
  shows, and answer. With administrator permission, winget is only asked to remove what is
  installed for the whole computer. An application installed for your account only, as many
  from the Store are, is removed from a terminal without that permission.
- **It does not restore an older version or a Windows setting.** Removal takes off what
  was installed. That is all it claims.
- **Installing is not running.** Detection decides whether an application ended up on the
  computer; an installer exit code only explains a failure.
- **A screen reader cannot read the window.** The toolkit it is built with publishes no
  accessibility tree, so the window is one opaque rectangle to assistive software. The
  window is fully operable from the keyboard and every state is a word rather than a
  colour, but if you use a screen reader, use `winforge` on the command line instead: it
  is a console program, your reader handles it natively, and it can do what the window does.
  It does not open the administrator prompt itself: when a plan needs that permission, which is
  the usual case, run it from a terminal opened with "Run as administrator". Nor does it change
  the window's Preferences; its own language is the `--language` option. `winforge profiles`
  lists the selections the window offers and
  `winforge install --profile <name>` runs one of them.

## How it works

1. The catalog is one file per application under `catalog/apps`, compiled into the
   executable, with your own additions read by the `winforge` command from
   `%APPDATA%\WinForge\config\catalog` (or from the folder named by `--catalog`). The window
   uses the shipped catalog only and ignores that folder.
2. A plan is built and shown first: what will be installed, in what order, and
   everything that will be skipped with the reason.
3. Downloads run at the same time; installations run one at a time, because a second
   Windows Installer transaction fails while the first holds the installer mutex.
4. Each application is checked again afterwards. The run writes one receipt holding what
   happened and how each application could be taken off again.

The source of each application is chosen when the plan is built, in a configured order:
winget first, then the vendor installer. If the tool the plan chose is missing, the run does not start (exit code 6); if it
disappears during the run, that operation fails. Neither falls back to the other source. The
shipped catalog reaches 200 of its 209 applications through winget and 21 <!-- figure: catalog-applications = 209 --> <!-- figure: winget-sources = 200 --> <!-- figure: direct-sources = 21 -->
through a vendor URL, so the other way round would mean maintaining a resolver per vendor
for the whole catalog.

## Setting up a family PC, step by step

For whom: a person installing applications for a relative. The principle is in the
introduction above and in [Installing is not running](#what-it-will-not-pretend-to-do).
The window itself is described in [docs/interface.md](docs/interface.md).

### 1. Get the folder

- [ ] Download the newest pre-release from GitHub Releases, or build from source (see [Building](#building)).
- [ ] Find `winforge-gui.exe` in the folder: it is the window.
- [ ] Note that `winforge.exe` is the command line: it shows the profile's plan in a console and asks before installing. It never opens the administrator prompt itself. When the plan needs that permission, which is the usual case, start it with "Run as administrator": otherwise it says so and installs nothing.
- [ ] Put `profile.toml` next to `winforge-gui.exe` if you have one.

### 2. First launch

- [ ] Double-click `winforge-gui.exe`.
- [ ] If Windows shows a SmartScreen warning, that is expected: the program is not signed yet (More info, then Run anyway).
- [ ] With a `profile.toml` beside it, the window opens on the plan.
- [ ] With no profile, it opens on Applications.
- [ ] To change the look or the language of the window: open Preferences, the last entry of the left-hand list. The theme ("Dracula (dark)" or "Light") changes at once, the language the next time WinForge opens.
- [ ] Do it in the window you open yourself: the one WinForge reopens as administrator shows the page, but its choices are disabled.

### 3. Choose what to install

- [ ] Open Applications in the left-hand list.
- [ ] Either: in the "Profile:" row of buttons, press "Base", "Office", "Gaming", "Enterprise" or "Geek / Dev / AI" (on the command line: `base`, `office`, `gaming`, `enterprise`, `personnel`).
- [ ] Or: type in "Search applications" and tick applications one by one.
- [ ] A profile from the folder shows "(from this folder)"; "None (untick all)" unticks everything.
- [ ] With the window zoomed in (Ctrl and +), from 140 % at the size it opens in and sooner in a smaller window, the "Profile:" row scrolls with the list (go back to its top to see it) and the categories are behind one button, "Category: ...". The search and "Review the plan" stay in view.
- [ ] Press "Review the plan".

### 4. Read the plan

- [ ] Read the line like "N to install, N skipped".
- [ ] Read the reason written under each skipped application.
- [ ] To change your mind: "Back to applications".

### 5. Administrator permission and winget

- [ ] If the plan says "This run will ask for administrator permission once, before it starts.", accept the Windows prompt. There is one per run ([details](docs/interface.md#administrator-permission)).
- [ ] If this account is not an administrator, Windows asks for the password of an administrator account.
- [ ] If the prompt is refused, the banner says "Nothing was installed.": press the install button again and answer "Yes".
- [ ] winget is checked when you press "Install N applications". If it is missing, a banner says so.
- [ ] Press "Open the winget installation page", install it, then come back and press "Install N applications" again.
- [ ] WinForge asks winget for an install for all accounts, but that is not guaranteed: some applications (Microsoft Store, Electron, direct MSI) stay per account. A plan line marks the applications known to stay per account.

### 6. Run and watch

- [ ] Press "Install N applications".
- [ ] When the run needs administrator permission, the window closes once you accept the Windows prompt, and WinForge reopens as administrator. If the plan it rebuilds is the one you approved, the run starts by itself; if the plan has changed, a banner says so and nothing starts.
- [ ] Watch Progress: several downloads at once, but only one installation at a time.
- [ ] For the detail: "Show the log".
- [ ] To stop: "Stop after the current installation". The running installer is not cut off.
- [ ] Closing the window during a run also stops it after the step in progress (the downloads or the current installation). Unlike the button, it saves what is left for a later launch, then the window closes by itself. Do not close it a second time: it would quit at once without saving what is left, and an installer already started may finish with no receipt.
- [ ] One run at a time per account: while another WinForge run is in progress, in a window or on the command line, a run started from the window does not go ahead, and Result says so.
- [ ] At the end, the window opens Result by itself. If you had left Progress for another page, open Result in the left-hand list.

### 7. Read the result

- [ ] Open Result.
- [ ] The groups are "Installed", "Already present", "Failed", "Not installed".
- [ ] A "Failed" application gives its reason. The exit code alone decides nothing: detection does.
- [ ] "Not installed": left out by the plan, or not reached; each line says why.
- [ ] "Left for a run without administrator permission" lists the applications that install for one account only; under "Not installed" each one says "Not installed here". Start WinForge again normally (not with "Run as administrator"), tick them again and install them.

### 8. Restart

- [ ] If Result says "Restart your computer to finish", restart once the run is over (code 3010: the run goes on).
- [ ] If an installer starts the restart itself (code 1641), the run stops.
- [ ] After that restart, start `winforge-gui.exe` again from the same folder.

### 9. Pick up an interrupted run

- [ ] Start again from the same folder.
- [ ] If what is left matches the profile, it is covered by the profile's plan, with no banner.
- [ ] Otherwise a banner offers "Open the plan for them", "Not now" (it comes back at the next launch) or "Do not offer this again".
- [ ] On the command line: `winforge resume --list`, then `winforge resume`, or `winforge resume --forget` to set the newest one aside.
- [ ] Known limit: after the administrator prompt, the pick-up mark can be lost ([details](docs/interface.md#3-progress)).

### 10. Keep the selection for the next PC

- [ ] Do this before you install. When the run needs administrator permission, which is the usual case, WinForge reopens as administrator, and that window saves no profile: its Result page has no button for it.
- [ ] On Applications, press a profile in the "Profile:" row first (it replaces the ticks), then tick or untick applications. "Save as" is offered only when a profile is chosen; a window opened on a `profile.toml` already has that one chosen.
- [ ] Press "Save as", type a name, press "Confirm".
- [ ] After an installation that did not reopen the window as administrator, Result also offers "Save this selection as a profile".
- [ ] Read the path in the banner, or press "Show the folder".
- [ ] The file is in a WinForge folder in the current account's Documents, already named `profile.toml`.
- [ ] Copy it next to the program for the next PC.
- [ ] On the command line: `winforge save-profile <folder>\profile.toml --profile base git`. The folder is created when it does not exist yet.

### 10b. Edit a profile

- [ ] On Applications, press a profile in the "Profile:" row, then tick or untick applications.
- [ ] A shipped profile is never changed: press "Save as", type a name (lower case letters, digits, hyphens, dots), press "Confirm".
- [ ] A saved profile: press "Update profile" to keep the new ticks, "Rename" to change its name, "Delete" to remove it (it asks first).
- [ ] A ticked application that installs only for the account running WinForge says so under its row: the other accounts of the PC will not have it.
- [ ] On the command line: `winforge profiles save family --from office vlc`, then `winforge profiles save family git --update`.
- [ ] And: `winforge profiles rename family home`, `winforge profiles delete home`.
- [ ] `winforge profiles` lists shipped and saved profiles, with where each comes from.

### 10c. Windows settings

- [ ] On the command line only: the window neither shows nor changes a Windows setting.
- [ ] `winforge settings` lists the settings of the catalog, `winforge settings status` shows what is in place for each.
- [ ] `winforge settings apply show-file-extensions` shows the value it is asked to set, asks, then sets it for the account running the command and no other: run it from the account that is to have the setting.
- [ ] The values it replaced are kept in a record, which `winforge settings show <plan identifier>` shows. WinForge has no command that puts them back.
- [ ] A profile can name settings too. Installing it does not apply them: `winforge settings apply --profile <name>` does.

### 11. With no network

- [ ] Follow [Offline archive](#offline-archive): `winforge pack D:\archive <applications>`, then on the other PC, in a terminal opened with "Run as administrator", `D:\archive\winforge.exe install --from D:\archive`.
- [ ] Do not double-click the executable in the archive folder: it installs nothing, prints the `install --from` command to type and ends with exit code 2. Use `install --from`.
- [ ] It is all or nothing: `pack` refuses the whole archive if one application cannot be packed.

### 12. Updates, later

- [ ] Open Updates in the left-hand list.
- [ ] Press "Check for updates", read the plan, then press the "Update N applications" button.
- [ ] A result can be "Updated", "Version unchanged" or "Not verified" ([details](docs/interface.md#5-updates)).
- [ ] An interrupted update cannot be continued from the window: open Updates and press "Check for updates", or use the `winforge update` command the banner gives. WinForge does not notice that it was done: the banner comes back at each launch until you press "Do not offer this again" (on the command line: `winforge resume --forget`).

## Offline archive

For a computer with no network, fetch the installers once on one that has one:

```powershell
winforge pack D:\archive git steam google-chrome
```

then take the folder to the other computer, open a terminal there with "Run as administrator" and
run `D:\archive\winforge.exe install --from D:\archive`. The folder holds
`profile.toml`, a copy of `winforge.exe` and
`artifacts/<app-id>/<file>` with `artifacts/manifest.json` that says what each file is.

- **It is all or nothing.** The archive holds vendor installers only, because a package
  manager needs the network. If any selected application (or required dependency) has no
  vendor URL this program follows, or an installer that cannot run without a window,
  `pack` refuses the whole archive, names each application and why, and writes nothing.
  Today that serves 7 of the 209 applications. <!-- figure: direct-resolvable-unattended = 7 -->
- **It checks before it installs.** `install --from` hashes and inspects every file again
  before the first one runs, and refuses the whole run if one is missing, changed, not an
  installer, or no longer matches the catalog's URL. It never reaches for winget, and it
  cannot be combined with `--install-winget`.
- **A hash proves less than it seems.** 2 of those 7 entries (`git`, `epic-games-launcher`) pin a digest in
  the catalog. For the other 5 the manifest hash shows that a file is unchanged since it was packed, not that
  it is what the vendor published, and a "latest" URL is frozen at the moment of packing.
- **There is no offline resume.** If an installer restarts the computer, run
  `winforge install --from <folder>` again afterwards: `winforge resume` plans from the
  network.

## Exit codes

For scripts: the `winforge` command ends with one of these codes.

| Code | Meaning |
| --- | --- |
| 0 | The command did what was asked. |
| 1 | The command failed, or an installation or a removal ended as a problem. Another run of the same account being in progress is also a 1: only one run goes at a time, and the second does nothing. |
| 2 | The command line was not understood. |
| 3 | The plan needs administrator permission and this run does not have it. |
| 4 | Something is left for you to do by hand, such as an uninstall command to run. |
| 5 | You were asked to confirm and did not. |
| 6 | The plan needs a program this computer does not have, such as winget. |
| 7 | The run did not attempt everything it was asked to: an installation or an update that left a resume state with work in it, or a removal that left entries unattempted. A second Ctrl+C ends the process at once with this code. |

A failure is never masked: when several apply, 1 wins over 7, and 7 over 4.

A launch with no command that finds no profile, or finds an archive, waits for Enter before it closes only when both input and output are terminals, and never with `--json`. A launch that runs the profile beside the executable asks for Enter whenever `--json` is absent, as it did before; it reads one line, so a closed input ends the wait at once. The run lock is released before the wait.

## Building

```powershell
cargo xtask check
```

That runs formatting, clippy, the tests, `cargo deny` and the typography guard. CI runs the same
steps with `cargo xtask ci`, which fails when `cargo deny` is not installed, where `check` skips
it. The toolchain is pinned in `rust-toolchain.toml`.

## Layout

| Crate | What is in it |
| --- | --- |
| `winforge-core` | Domain types, the catalog, the profiles. No platform code. |
| `winforge-detect` | What is installed, read from the registry and the file system. |
| `winforge-engine` | Plan building, download, installation, receipts. |
| `winforge-i18n` | Localisation shared by the crates that show text. |
| `winforge-cli` | The `winforge` command, which is also the accessible path. |
| `winforge-gui` | The window. |
| `xtask` | Developer tooling. |

## License

Apache 2.0. See [LICENSE](LICENSE).
