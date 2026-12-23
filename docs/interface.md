# The graphical interface

[Francais](fr/interface.md)

The people this is for do not type commands. They have a new computer, or one they have
just reinstalled, and they want their applications back. Everything below follows from
that.

The interface is built with `iced`, as in the other Rust project of this author, so the
conventions are shared. It is one window, not a wizard.

## The one gesture that has to work

Somebody is handed a folder holding `winforge-gui.exe`, `winforge.exe` and `profile.toml`. They
double click `winforge-gui.exe`. They see what is about to be installed, press one button, and
watch it happen.

So: when a `profile.toml` sits next to the executable, the window opens **on the plan**,
with that selection already loaded and one primary button. Choosing applications is a
different entry point, not a step on the way.

A `profile.toml` that cannot be used is not half loaded. It is refused with a banner that
says why: it cannot be read, it names something twice, it inherits from a profile that is not there, it ticks neither an
application nor a setting,
or it ticks an application the catalog does not have (one the person could not untick,
since it has no row, and which would fail every plan). The same rule applies to the saved
profiles, which then stay in the chooser, greyed, with the reason.

## Six places, in a left-hand list

The list shows Applications, Updates, Plan, Progress, Result and Preferences, in that order. An
entry that has nothing to show yet, or that cannot be opened while a run is in progress, is dimmed,
and a sentence under the list says so. The list marks the place on screen with a check mark in front
of its name, never by changing the name. Every button says one thing with its look: the solid
violet one is the action of the page, a pale tint with a violet edge is the choice in force among
several, and red destroys something.
There is at most one violet button at a time in the window. It is the page's own, when the page has
one. The offer to resume an interrupted run, above the page, takes it only where that button can do
nothing yet: on Applications while nothing is ticked, and on a plan with nothing to run. A form
that saves or renames a profile takes it while it is open.

### 1. Applications

- A search field that is focused when the window opens.
- Categories down the side, from the catalog, never a fixed list in code. Each is a chip as wide
  as the column and two lines tall, whatever its name, so choosing one moves nothing. The current
  one carries the check mark in front of its name.
- When the page is short of room, under 700 pixels wide or 480 tall once the zoom is counted (from
  110 % in the smallest window, from 140 % in the one that opens), it takes another form. The
  profiles, the categories and any message above the page move into the list and scroll with it;
  the search stays above and the count with "Review the plan" below, always in view. The categories
  are behind one button that names the one in force, "Category: All (209)": it opens them under it,
  and choosing one closes them. The list of places is narrower, on every page. Nothing changes in
  a page that has the room.
- Typing in the search shows the list from its first result.
- One row per application: name, one-line description, the version installed when it is
  there, a tick box. An application already on the computer is shown as such rather than
  hidden, because hiding it makes the list change under somebody who reinstalls.
- A profile chooser at the top: the shipped profiles, the user ones, and "None (untick all)". It
  fills the tick boxes; it does not lock them. A shipped profile shows a translated name and
  description (in French "Geek / Dev / IA" for `personnel`, shown in English as "Geek / Dev / AI"); its identifier is unchanged.
  The profile in force carries the check mark in front of its name, the same mark the tick boxes
  draw. The mark is on the profile that was chosen, never on another one that happens to tick
  the same applications, and it goes as soon as a tick differs from that profile. "None" carries
  it when nothing is ticked and no profile is chosen.
- An application that cannot be installed on this computer is shown greyed with the
  reason written under it. It is never silently absent.
- Under the chooser, once a profile is chosen, the buttons that edit it. A saved profile
  offers "Update profile" (enabled when the ticks differ from it), "Save as", "Rename" and
  "Delete", which asks first, with Cancel focused. In that question Delete is drawn red and
  no button is the violet one: it exists because the delete cannot be undone. A shipped
  profile is never changed: it offers only "Save as", with `<name>-2` suggested, and says why.
  A profile beside the
  executable offers only "Save as". A copy that WinForge starts to carry out an approved plan
  offers no edit at all, nor the save on Result, whether or not it obtained the administrator
  permission, because it may run as another account whose Documents are not the person's.
  When a form or the delete question closes, confirmed or cancelled, and after "Update profile",
  the focus goes to the search field, where a second press of Enter or Escape loses nothing.
- "Update profile" writes the ticks into the file and nothing else. The profiles it inherits
  stay, an installation order it declares for an application stays, and a tick that differs from
  what its parents give is written as a line of its own. A tick that agrees with them is not
  written, so a later change to the parent still reaches the profile. "Save as" and the save on
  the Result page are the other way round on purpose: they create a new profile out of what is
  ticked, which is a flat snapshot with no parent. It holds applications only: the Windows settings
  of the profile it was made from are not copied, and the window does not say so.
  `winforge profiles save <new name> --from <name>` keeps them.
- A profile name holds lower case letters, digits, hyphens and dots; it may not be the name of
  a shipped profile, nor a Windows device name such as `con` or `nul`. A refusal is written
  beside the field.
- A saved profile that cannot be used (unreadable, naming an application the catalog no longer
  has, ticking neither an application nor a setting) stays in the chooser, greyed, with its
  reason, and can be deleted.
- A profile ticks Windows settings as well as applications, and one that ticks only settings
  is a usable profile: it is offered in the chooser, listed without a problem, and shows no
  ticked application. The settings it names cannot be seen or changed here yet, and are
  applied by `winforge settings apply --profile <name>`. "Update profile" and "Save as"
  still need at least one ticked application, and say so, so such a profile is offered and kept but
  is not re-saved from here. "Rename" and "Delete" need none. Tick an application and "Update
  profile" writes that tick and leaves the settings exactly as the file has them, since nothing in
  the window can edit one.
- Saved profiles live in a `WinForge` folder in the account's Documents, one folder each
  holding a `profile.toml`, the same place `winforge profiles` reads. An update refuses to write
  over a file that changed since the window read it.
- A ticked application that installs only for the account running WinForge says so under its
  row, as the plan does.
- The count of what is ticked is always visible, next to the button that leaves for the
  plan.

### 2. Plan

The screen that makes this product trustworthy. It shows, before anything runs:

- what will be installed, in the order it will happen, with the source chosen for each;
- what was added because something else needs it, and what needs it;
- **what will be skipped and why**, in the same list, not in a footnote: already present,
  no source, cannot be installed silently, cannot be detected on this computer.
- whether the run will ask for administrator permission, once, before it starts.

One primary button. One way back.

### 3. Progress

- A row per application with its own state: waiting, downloading with bytes and a bar,
  installing, checking, done, failed.
- Downloads and installations are different stages and look different: several rows
  download at once, exactly one installs at a time. The interface must not suggest
  otherwise, because somebody watching one installation at a time will otherwise think it
  has frozen.
- An overall bar and a plain sentence: "4 of 17 done".
- A log pane, collapsed, that can be opened without stopping anything. It opens on its newest
  line and follows the run. Scrolling it back stops that, and returning to its end starts it again.
- The row being worked on is brought into view when the run goes on to it.
- "Stop after the current installation" ("Stop after the current update" in a run of updates) lets
  the installer in progress finish rather than killing it mid-write.
- Closing the window while a run is going does the same as that button and also saves what is left
  as an interrupted run, so that it can be taken up again, then the window closes by itself when the
  run has ended. While it waits, the window says that it closes once the step in progress ends
  (downloads or the current installation). A second close quits at once and writes nothing for what
  was left. An installation in progress at that moment may still finish, and no receipt says that
  WinForge made it, so `winforge uninstall` will refuse to remove it. A window with no run going
  closes at once. Downloads are not interrupted, so a close during the downloads waits for them. A
  resumed run closed half way replaces its old state with what is left, and one closed twice keeps
  the state it came from.
- One run at a time per account. When another run of this account holds the lock (the other
  window, or the command line), the run does not start: the Result page says "Another WinForge
  run is in progress for this account" and nothing was downloaded, run or written.
- When an installer starts a restart, the run stops and says so plainly, with how many
  applications are left. Nothing starts by itself after the restart: the page asks the person to
  start WinForge again to take up what is left. After a run of updates it asks to start WinForge
  again, open Updates and press "Check for updates".
- A window opened on a portable profile looks at a saved interrupted run too. The plan stays
  the profile's. When the saved install run leaves only applications the profile selects,
  the run of that plan takes it up when it ends, with no banner and no extra button. When
  it leaves anything else, or is an update run, the usual banner shows above the plan
  without blocking it. The copy started by the elevation handoff does not look at saved
  runs; that the "taken up" mark can be lost across the handoff remains.
- The banner of a saved run has a button for not wanting it any more, "Do not offer this again".
  It sets the file aside, renamed and not deleted, and throws away the installers that were
  downloaded for it. Another saved run, if there is one, is offered at the next launch and not in
  the same place at once, where a second press would set it aside too. While another WinForge run
  is in progress the button changes nothing, and says so.

### 4. Result

- Installed, already present, failed and not installed, each with its reason where there is one,
  read from the receipt and, for what the plan left out or the run did not reach, from the plan and
  the run. After a run of updates the groups are "Updated", "Not verified", "Failed" and "Left out
  of the run".
- A banner when a restart is pending.
- After a run of installations, "Save this selection as a profile", which writes a `profile.toml`
  the user can hand on, in a folder named for the moment to the millisecond; a save never overwrites
  an existing one. A run of updates has no selection to save, and no such button.
- "Show the folder", which opens the folder that holds the receipt and the installer logs, not
  the receipt itself. The button is not there when no receipt was written.

### 5. Updates

- One button, "Check for updates". It asks winget once, for the whole catalog and not for what
  is ticked, which applications have a newer version, and opens the plan with the answer. This
  is the question `winforge status --updates` asks when no application is named.
- The plan is the plan of installations in the words of an update: "Update N applications",
  "N to update, M left out", and beside each row the move winget lists ("From version 1.0 to
  version 2.0"). The words of the plan, the progress and the log are chosen by the kind of
  plan, and an update never says it installs.
- The plan says what it cannot know. Each update brings the application to the version winget
  offers when the run starts, which can be newer than the one listed, so no version is part of
  what was approved. This program cannot put the previous version back. The result is read from
  the application afterwards and can be Updated, Version unchanged, an older version, not found
  afterwards or Not verified: no text says Updated before that reading.
- The applications that are not found on this computer, or that are not meant for this kind of
  computer, are one count line. A disagreement (winget lists the application as installed with
  a newer version and detection does not find it) and a detection that cannot conclude keep
  a row of their own, because they say something.
- A check that could not be made says "Not checked" and what failed. It never says nothing is
  outdated. A check that was never asked, because no application of the catalog has a winget
  source, says so. In both cases the button is disabled.
- While a check is running, "Check for updates" is disabled, and the page says that it can take a
  minute or more.
- Opening the plan from the list on the left keeps an update plan. It is headed "Update plan" and,
  when the person has ticked applications, says that they are not part of it. The button of the
  applications asks for what is ticked, which is an installation, and replaces it. A plan of
  updates is spent by its run: opening the plan again afterwards does not offer the same
  updates a second time, and the check is asked again from this place.
- Limits, for now. The window still refuses to continue a saved update run: it says how to update
  what is left, and no update run ever marks the saved one as done, so its banner comes back until
  "Do not offer this again" is pressed. There is no listing of what is installed beside what has a newer version, no way to
  run what an elevated copy left out, and a package that winget pins is not offered.

### 6. Preferences

- The last entry of the list. Like Applications, it can always be opened, a run in progress
  included.
- The theme, Dracula or light, applied to the window at once. The page opens with the focus on
  the theme in force, so a second press of Enter changes nothing on screen and saves that theme.
- The language: the one of Windows, English or French. It applies the next time WinForge opens,
  and the page says so in a sentence. Nothing in the running window changes language.
- The choices are kept in `%APPDATA%\WinForge\config\preferences.toml`, described in
  `docs/format.md`. The file is written when somebody chooses, never when the window opens.
- A file that cannot be read, is damaged or was written by a newer version is left exactly as it
  is: the window opens with the defaults, the page says why, and no choice is saved over it. A
  choice that could not be saved says so under the choices it belongs to. The theme then lasts
  until the window closes; the language would have no effect at all, so its mark does not move.
- The copy WinForge starts with administrator permission shows the page with every choice
  disabled and a sentence saying why. It may run as another account, so it neither reads nor
  writes that account's file: the window that starts it hands over the language and the theme it
  is showing, on the command line, from a closed set of values.
- Limits, for now. The theme does not follow the light or dark mode of Windows. The command line
  does not read this file: it has `--language`, for one command at a time.

## Administrator permission

One prompt, at the start of the run, when the plan needs it. Never one per application.
The executable itself runs as the invoking user, so the read-only screens work for
somebody with no administrator account at all.

An operation that does not need elevation is **not run by the elevated copy**: an elevated
`winget upgrade` of an application that lives under the user profile can install a second,
machine-wide copy, and an installer that starts the application afterwards leaves it running
elevated. The elevated copy started by the relaunch (the one given a profile and an approved
digest) leaves those operations out, says which ones on the plan page and again afterwards
("Left for a run without administrator permission"), and runs the others. The window that asks
for elevation warns first, on its own plan page ("Will be left for a run without administrator
permission"), before it relaunches. Two kinds of operation are left out: an update of an
application installed for one account only, and the installation of an application that installs
for one account only (`per_user = true`). Both are meant to run from that account, without
administrator permission. Any other installation is for every user of the computer (decision of
2026-12-08), and a plan row for an installer offered at user scope alone says it reaches only
the account running WinForge. The key is the operation's `requires_elevation`, which the plan
sets to false for an installation with `per_user = true` and for an update of an application
detected only under the user profile. The digest is checked on the whole plan the person
approved, before anything is left out. A window the person started elevated themselves was not
given those arguments and runs everything, as before. There is no gesture yet to run what was
left out: start WinForge again normally, tick it again and install it, or for an update press
"Check for updates" again.

A copy stays a copy when the selection it was handed cannot be used. It then opens on
Applications, and says why, that nothing was installed or updated, and to start WinForge again. If
it is used all the same, it leaves the same operations out and edits no profile.

When the window cannot be shown at all, or an error it cannot recover from ends it, a Windows
message box says so, with what was reported and the folder of the diagnostics files. The copy
started with administrator permission says it too: the window that started it has closed by then.
A run in progress goes on while that box is open, and pressing OK ends the program. A crash inside
a graphics driver, or a process ended by Windows, leaves no box.

When the window is not elevated and the plan needs it, pressing the button hands the
selection to an elevated copy of the program, which opens, rebuilds the plan and **starts the
run by itself** when that plan is the one that was approved: the person presses the button
once. "The one that was approved" is checked by a digest of the plan, passed on the command
line, which a process without elevation cannot alter after the prompt. When the rebuilt plan
differs, the copy stays on the plan, starts nothing and says so, so that it can be read again.
A copy that was not given elevation ignores the digest and never asks again by itself.

A plan of updates goes the same way with two differences. The profile handed to the copy holds
the identifiers of the plan's operations and nothing else: not what is ticked, and not the
catalog. And the command line carries `--update` beside `--start <digest>`, so that the copy asks
winget again for those applications and builds a plan of updates. The flag is acted on only
together with a profile, a digest and elevation. A copy that lost it would build the plan of
installations of the same identifiers, whose digest is another one, so it starts nothing and
says that the plan changed.

**Before that prompt, the window checks the tools the plan needs.** When the button is pressed,
the window asks, off its own thread, whether each tool the plan uses (winget, for the winget and
Store sources) is present for the person's own account, because the answer can take seconds and
the button cannot be pressed twice meanwhile. A missing tool starts no run and shows no prompt:
a banner on the plan page names the tool, the applications that need it and, for winget, the
command to type in a terminal opened as administrator, from the folder that holds
`winforge.exe`: `winforge install --install-winget` followed by the plan's application
identifiers, since the command installs nothing without them. The elevated copy runs the same
check before it starts by itself, and shows the same banner instead. When winget is missing, the
banner also offers one button that opens Microsoft's official winget page in the default
browser; the command line stays the alternative. For a plan of updates the banner has that button
and names no command. A check for updates that finds no winget offers the same page, with "Open the
winget page" under the empty plan. The window does not download or install winget itself, and its
rows are unchanged.

## Accessibility

The product being replaced was tested with screen readers and the result was published.
This document first said that bar does not drop because the toolkit changed. It did drop,
and the rest of this section is what was measured rather than what was intended. What was
asked for was all four of these:

- Every control reachable and operable from the keyboard, in a sensible order, with a
  visible focus ring.
- Every row and every state has an accessible name that says what a sighted user sees,
  including the reason an application is unavailable.
- Nothing conveyed by colour alone; a failure is a word, not a red dot.
- Text scales with the system setting.

The first and the third were built. The second is not possible in this toolkit at all, and
the fourth is not done.

**Measured, 2026-12-03, and worse than this document first assumed.** There is no
occurrence of `accesskit` anywhere in the `iced` 0.14 sources, and none in this project's
dependency graph. iced publishes no accessibility tree, so **a screen reader reads nothing
inside this window**. It is one opaque rectangle.

What was done about it, and what it is worth:

- Every state is a word, never a colour alone, and every reason an application is
  unavailable is visible text rather than only a tooltip. Someone reading the screen gets
  the whole truth.
- Keyboard operation was built by hand, because in iced 0.14 only a text input takes part
  in focus at all: a focus ring, Tab and Shift+Tab, arrows that scroll a row into view,
  Space and Enter to activate, Ctrl+F to search. The profile chooser is a row of buttons rather
  than a dropdown for the same reason. Escape leaves the plan for Applications, or for Updates when
  it is a plan of updates. On Applications it closes the form or the question that is open, or goes
  to the search. On the other pages it does nothing.
- The arrows, Page Up, Page Down, Home and End read on in a long page when the control that has
  the focus does not use them. On Applications the arrows only move from one row to the next. The
  log of a run, once open, takes the focus with Tab, and is then read with the same keys.
- The plan puts the focus on the way back and not on the button that starts the run, so a second
  press of Enter starts nothing. Space or Enter held down presses a button once.
- A control that takes focus with Tab, Shift+Tab or the arrows, or when a page opens, is brought
  into view with what is written under it, in the list that holds it: the applications, the
  categories, the preferences and the places on the left, which scroll like the rest. A zoom does
  the same when the control is not far from view. Resizing the window does not, and what is outside
  a list is not moved.
- When Applications changes form with a zoom, the focus stays on the search, on an application, on
  a place and on "Review the plan". The profiles, the categories and the buttons of a message are
  not at the same place in both forms and lose it: it then goes to the search, or to the field or
  the Cancel of the form that is open. The same goes for a zoom made while nothing had the focus.
  Tab walks the same controls in the same order in both forms, but for two things: one button
  stands for the categories, and the buttons of a message come after the search, not before it.
- That makes the window usable without a mouse. It does not make it usable without sight.

**Decided 2026-12-03: this ships, and it is stated plainly.** The accessible path is the
command line, which a screen reader handles natively. The limitation belongs in the README
and in the release notes, where somebody affected reads it before downloading, and not in a
changelog; it is in both READMEs now. The alternative, a window on a toolkit with a real
accessibility tree, was priced at weeks and rejected for this version. It can be
reconsidered; waiting for iced cannot, because upstream support has been requested for
years with nothing shipped and no date.

That decision puts a load on the command line that it did not carry before: **anything the
window can do, `winforge` has to be able to do**, or the accessible path is a smaller
product rather than a different one. That is now a test obligation, not a sentence. The
first thing it caught: the window lists the shipped profiles and lets you pick one, and the
command line could only be handed a file path.
Editing profiles follows the same rule: `winforge profiles save`, `profiles save --update`,
`profiles rename` and `profiles delete` do what the window's buttons do, on the same folder.

One page of the window has no such command: the Preferences choose the look and the language of
the window, and mean nothing without it. The language of a command is its `--language` option.

Also measured and not yet addressed: the window offers two themes, Dracula and light, and both
are measured by the contrast tests, but there is no high-contrast mode, and text does not follow
the system text size (Ctrl+plus and Ctrl+minus zoom, Ctrl+0 goes back to 100%).

## Rendering on a computer with no graphics driver

A freshly installed Windows runs the Microsoft Basic Display Adapter until a vendor driver
arrives. That is exactly the computer this product is for, and the hardware backends of
the renderer can fail there.

The software renderer has to be enabled in the feature set and the window has to be shown
to open on such a machine before this is called done. Decided 2026-12-09: the gate is a
disposable virtual machine with no guest tools (Microsoft Basic Display Adapter, WARP software
rendering), run twice, once with the default renderer and once with `ICED_BACKEND=tiny-skia`.
The project already has the tooling for one. A real PC with no driver is best effort: it adds
what a virtual machine cannot prove (real firmware display modes, panel DPI, WARP speed on a
weak CPU, a half-installed vendor driver). Measured 2026-12-09 on a VMware virtual machine whose
display adapter was disabled and whose guest tools stayed installed, so not the gate exactly as
written: the window opened, drew itself and answered clicks and typing, once with the default
renderer and once with `ICED_BACKEND=tiny-skia`. Not proven: which adapter the default renderer
picked, and what a real PC adds.

## Things deliberately not in the interface

- No account, no sign-in, no telemetry.
- No modal that blocks a run in progress.
- No progress that lies: a bar only moves on a measured quantity. Where nothing can be
  measured, the interface says what it is doing in words instead.
- No claim that something was installed before detection has confirmed it.
- No removal. It is done on the command line, by `winforge uninstall`, which lists what it is about to
  remove and asks. When it does not go through a package manager, it names the Windows entry and
  checks that Windows still publishes the recorded way of removing it. When that entry is gone and
  Windows Installer has one other product of the same family, which is what a major update leaves, it
  names that one with its version, and says that nothing shows it replaced the first.
  An application registered for one account only is removed from a terminal opened without
  administrator permission, and one registered for the computer from a terminal opened with it.
