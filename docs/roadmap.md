# Roadmap

Milestones, in the order they are built, with what each one has to be able to do before it
is called finished. A milestone is finished when its tests pass and its limits are written
down, not when the code exists.

The order changed once, on 2026-12-02: the interface moved from fourth to second, because
the people this is for do not type commands.

## v0.1 - the engine and a command line

The foundation. No interface yet, but everything the interface will call.

- Catalog of one TOML file per application, compiled in, with a user overlay read from
  disk. The 195 entries and 5 profiles of the product being replaced, imported, with every
  gap named in a report.
- Detection: registry keys in both views, files under the known folders, and Store packages
  through the package API (since 2026-12-08). Detection by command and by Windows feature
  parse and report themselves as unsupported rather than answering "absent", and so does a
  Store package whose lists could not both be read.
- Plan building: dependency order, priority, and every skip with its reason.
- Download: concurrent, SHA256 when the catalog pins one, host allowlist, and a refusal
  when the server answered with a web page instead of an installer.
- Installation: serial, winget first and a vendor artifact as the fallback, exit codes
  classified per installer family, a started restart stopping the plan and writing a
  resume state.
- Receipts: one format, holding how each application could be removed, and a removal that
  runs only what it can prove silent.
- `winforge list`, `search`, `status`, `plan`, `install`, `receipts`, `uninstall`,
  `catalog validate`, `catalog import-legacy`.

**Done when** a plan of a dozen applications runs on a clean virtual machine and the
receipt matches what is actually installed.

## v0.2 - the interface

What makes this a product rather than a tool. Specified in `docs/interface.md`.

- The four places: applications, plan, progress, afterwards. Two came after this milestone:
  updates (2026-12-08) and preferences (2026-12-21).
- A `profile.toml` beside the executable opens the window on the plan, with one button.
  That is the gesture the whole product is sold on.
- One administrator prompt per run, never one per application, and operations that do not need it
  are left out of the elevated copy and reported.
- The software renderer enabled and the window proved to open on a machine with no
  graphics driver, which is exactly the machine this is for.
- Driven with a screen reader, and the result written down including what does not work.
  Done, and the answer was that the toolkit publishes no accessibility tree at all.
  Decided 2026-12-03: it ships, the limitation is in both READMEs, and the command line is
  the accessible path.
- Because of that decision, anything the window can do the command line can do too, which
  is now a test obligation rather than a claim.

**Done when** somebody who has never seen it can install five applications without being
told how, the accessibility result is published rather than assumed, and no gesture exists
in the window that the command line cannot perform.

## v0.3 - portable and offline

- The portable bundle: executable plus profile, handed over as a folder.
- An offline archive: the artifacts of a profile fetched once, verified, and installed on
  a machine with no network. This is the thing none of the competitors do.
  **First slice done 2026-12-08, as `winforge pack` and `winforge install --from`**, command
  line only. The archive is all or nothing: `pack` refuses the whole archive, naming each
  application and its reason, when any selected application or required dependency has no
  vendor URL this program follows or an installer that cannot run without a window, and
  `install --from` checks every file again before it runs the first one. Measured on the
  shipped catalog: 7 entries can be archived today (all 7 were run through `pack` on 2026-12-08;
  3 needed a redirect host added to the allowlist first), and 2 of them pin a digest, so for the other 5 the
  hash in the manifest proves only that a file is unchanged since it was packed. The
  reasoning, the folder layout and the manifest are in `docs/decisions.md` (entry of
  2026-12-08). The milestone stays open: the VM with its network adapter disconnected has
  not been measured.
- **Next, for the offline archive:** give silent switches to the 8 direct entries with family
  unknown, each measured on the VM. Pins are done for `git` and `epic-games-launcher`, each
  checked against a vendor-published or winget-published value (entry of 2026-12-08). They are
  deliberately not pinned for `google-chrome`, `parsec`, `roboform`, `steam` and `dotnet-sdk`,
  whose URLs are moving "latest" links (the owner's choice A: the archive proves only "unchanged
  since packed").
  Left out of the first slice on purpose: the window, the double click path, resolvers other
  than `static`, ZIP packages, Authenticode and winget or Chocolatey caches. There is no
  offline resume either: after a restart started by an installer, `install --from` is run
  again, because `winforge resume` plans from the network.
- **Option C for the archive, not implemented:** verify the publisher signature (Authenticode)
  through the planned `winforge-authenticode` crate with its single documented `unsafe`
  allowance. It needs Julien's explicit approval before that feature is implemented. It is not a condition of any release (decided 2026-12-09).
- Saving a selection as a profile. Done in both front ends: the window's Save button and
  `winforge save-profile`, which refuses to write an application the catalog does not have,
  because the file is meant to be handed to somebody else.

**Done when** a profile is installed on a virtual machine with its network adapter
disconnected.

## v0.4 - updates and what Windows ships with

- What has a newer version: done 2026-12-03, as `winforge status --updates`. One
  `winget upgrade` call asks winget, and the verdict is winget's own, attributed to it and
  never asserted as a fact about the world. Measured on the development machine: winget
  offers a newer version for 54 of 195 applications and 141 could not be checked.
- Updating a selection: **done 2026-12-04, as `winforge update`, through winget only.** The run
  has five verdicts of its own and every one of them states what was measured: the version moved,
  a restart is pending, it did not move, it moved backwards, or it cannot be verified and says so
  rather than claiming either outcome. An application that detection no longer finds afterwards is
  a failure of its own, because the user asked for a newer version and has nothing. A verdict that
  is neither a success nor a failure never exits 0. Measured by running it against real entries:
  `7-zip` becomes an operation carrying winget's own pair, `git` is left out because detection by
  running a command is not implemented, which is no longer true of `git` since its rule was
  replaced by a file rule later the same day, and `google-antigravity-ide` is left out as not
  installed,
  which is the entry that would have been reinstalled. Of the 54 applications winget offered on
  2026-12-03, 47 become operations, 6 are refused because detection is not conclusive and 1
  because detection says it is not installed, and the run says each refusal out loud: refusing is
  not the same thing as having nothing to do. The count itself moves from day to day, which is why
  it carries its date. The reasoning is in
  `docs/decisions.md`. The second-table twist turned out to be solved already for reading:
  `parse_offers` anchors on the identifier rather than on a table boundary, so it reads both of
  winget's tables by the same rules. What is left of the twist is the pin, which needs
  `--include-pinned` on the listing and has its own entry below.
  A real update run was measured on 2026-12-08, on the probe virtual machine (Windows 11, build
  10.0.26200, winget present), from an administrator prompt: winget installed 7-Zip 24.09 and VLC
  3.0.20 at machine scope, then `winforge update 7-zip vlc --yes` planned two updates and left
  none out. 7-Zip was verified, from 24.09 to 26.06. VLC was updated, winget listed 3.0.24
  afterwards, but the run said it could not verify it: its rule read a `Version` value that the
  VLC key does not hold. The verdict was honest and the rule was wrong; it is now a file rule on
  `vlc.exe`, whose version resource read 3.0.24 after the update. Both exit codes were 0 and the
  receipt recorded both entries.
- The installed version is read out of the file's own `VS_VERSIONINFO` resource, and
  `Version::is_newer_than` answers whether one version is a newer release. Neither decides
  the update verdict, on purpose: the version we read and the version winget offers are
  often two different schemes for one product, and comparing them would be a wrong answer
  dressed as a number.
- Windows settings and the startup list, carried over from the product being replaced,
  which already has the data for both. The settings are started: `winforge settings` lists, checks
  and applies them since 2026-12-15, with three in the catalog, and a profile can name them since
  2026-12-16. The startup list is not started.

**Done when** an update run changes only what it said it would in the plan.

## v0.5 - more than one computer

Deliberately last and deliberately modest in its claim: a profile applied to several
machines and the receipts collected, not patch management. The products that do patch
management employ people to repackage and test every application, which is the work this
project has already decided it cannot sustain at 209 entries (210 until 2026-12-09, then 208). <!-- figure: catalog-applications = 209 -->

## v1.0 - the on-disk format stops being free to change

Not a feature milestone. The only thing it adds is a promise: from this release on, a file
this program wrote stays readable by the builds that come after it, and a file a later build
wrote is refused with a sentence that says so rather than read wrong. Everything a user can
do is already in v0.1 through v0.5. This milestone exists because the promise cannot be made
backwards, and because the work that makes it cheap is only cheap before it.

Its scope is the strict minimum that freezes the format cleanly, decided on 2026-12-06.
Nothing is pulled into it for being worth shipping: an item that changes no serialised shape,
no file name and no parsing rule belongs in a later release, where it still costs what it
costs today. Two items were taken off the list on 2026-12-06 for failing exactly that test.

**Done when** every item of "Before the first release freezes the on-disk format" below is
settled, each one either repaired or written down as a property accepted on purpose, and
fixtures outside the code pin, for every file this program parses and every file it writes:
what it writes from a fixed value, the file and directory names it depends on, and what its
reader does with a file a later build could have written.

Three carve-outs, each because the plain reading of that sentence would promise something this
list says is not yet true.

"What it writes" means the bytes where the serialiser is fixed and the parsed value where it is
not. The JSON files are pinned byte for byte: their formatter is settled in shape and neither
tree holds a float. The TOML files are pinned as the body parsed to a
value and the header byte for byte, for the reason the serialiser item below gives. If that
item is settled by pinning the version exactly, the TOML half becomes bytes too. The header
carve-out written here earlier on 2026-12-06 was withdrawn the same day. It said the header was
checked only with `starts_with`, so that a line appended to it stayed green in both directions,
and a mutation that appended one turned a test red, because a second test compared the whole
written file against the header followed by the body. What was true in that wording is the part
it buried: the expected header was a hand copy of the production constant written into the test
file. That copy is gone. The header region of a written file, meaning everything up to and
including its first blank line, must now equal the header region of the committed golden, and
the same mutation turns two tests red.
And one of the three TOML shapes carries no header at all: a portable profile is written without
one, and a test pins that absence.

"What its reader does with an unknown variant" was only recorded for a type that has a fallback.
Since 2026-12-22 a refusal is the decided answer for the others, and
`crates/winforge-core/tests/frozen_variants.rs` pins it for every one that reaches a file. What
follows is how they were counted before that. The nineteen of that measurement were eleven
externally tagged unit-only enums, six internally tagged ones and two adjacently tagged ones
(`UpdateGap` and `UpdateOutcome`, which carry both `tag` and `content`). Measured on
2026-12-06, after the fallbacks of that day landed, by enumerating every enum outside test
code in `crates/*/src` that derives `Deserialize` (34) and checking each body for
`#[serde(other)]`: nineteen carried none and fifteen did. The rule decides the figure, and the
same set gives two answers. A filter on `#[serde(tag = ...)]` matches internal and
adjacent tagging alike and finds eight of them; a count of internal tagging alone finds six.
Corrected on 2026-12-06: this paragraph said twenty-four, eleven internally tagged and
thirteen externally tagged unit-only, and the old eleven was the `tag` filter, so it
included the two adjacent ones. Five enums gained a fallback afterwards (`DetectionRule`,
`UrlResolver` and `ResumeReason`, internally tagged, and `HiveScope` and `InstallerFamily`,
externally tagged), which takes the eleven to eight and the thirteen to eleven.
**The census went stale on 2026-12-15 and is corrected here on 2026-12-17.** Five enums that
derive `Deserialize` and carry no fallback have been added to `crates/*/src` since it was taken,
four of them in the settings work of 2026-12-15: `SettingHive` and `RegistryValue` in
`crates/winforge-core/src/setting.rs`, `PreviousValue` and `SettingOutcome` in
`crates/winforge-core/src/setting_record.rs`, and `ProfileOrigin` in
`crates/winforge-cli/src/profiles.rs`. So the figure is thirty-nine enums, twenty-four with no
fallback and fifteen with one. Two of the five are refusals by design rather than omissions, and
their doc comments say so: `SettingHive` has a single variant so that a catalog file naming
`HKLM` does not parse, and `RegistryValue` has no fallback because a fallback must sit on a unit
variant and would throw the payload away. Counting them among the twenty-four is still right,
because the freeze is about what a later build's file does to this one, not about intent.
A warning for whoever re-measures: grepping `#[serde(other)]` across `crates/*/src` returns
nineteen, not fifteen, because the string also appears in doc comments that say a type
deliberately has none, and because test modules live in the same files. The census counts enum
bodies outside test code, which is the figure that matters, and the two counts are not the same
question. Since that correction, on 2026-12-22, `ExitClass` gained a fallback and
`RegistrationSeen` arrived with one, which makes forty enums, twenty-three with no fallback and
seventeen with one. The same grep now returns twenty-one.

One more type has no fallback and is deliberately not counted at all: `Problem` (`crates/winforge-cli/src/maintenance.rs:41`) derives `Serialize` and <!-- cite: crates/winforge-cli/src/maintenance.rs = #[derive(Debug, Clone, PartialEq, Eq, Serialize)] -->
not `Deserialize`, so nothing ever reads it and it has no reader behaviour to record. That is
why the older figure of twelve internally tagged was not wrong for its own purpose: twelve was
eleven plus `Problem`, and with the three new fallbacks the same filter gives eight plus
`Problem`, which is nine. The earlier count of twelve came from a filter on `#[serde(tag = ...)]`,
which by construction cannot see an externally tagged enum. A figure of twenty-two, written
earlier the same day, was wrong in the other direction: it mixed two filters, one counting the
types that reach a file and one counting the types that exist, which is the same failure the
item on externally tagged enums already describes twice.

"A higher format number" applies to the files that declare one. Four did since 2026-12-07, and
the archive manifest is a fifth, which has declared one since it was written on 2026-12-08 and
whose reader accepts a range since 2026-12-14. They do not declare it the same way: the receipt,
the resume state and the manifest require it, so a file without one is refused naming the field,
while the application file and the profile accept its absence and read as format 1. That split
is the decision of 2026-12-07, strict about what the program writes and forgiving about what a
person types, and it is why the 209 catalog files, the 5 profiles and the 12 TOML fixtures did not have to change <!-- figure: catalog-applications = 209 --> <!-- figure: catalog-profiles = 5 -->
(210 on the day of that decision, and 208 before the .NET 10 runtime: the live number is in the
clause and the history in the parenthesis, because a reader reads the clause and skips the
parenthesis).
The sentence here used to say the resume state and the catalog and profile files declared none,
and that this was two items on the list. That was right, and a correction written on
2026-12-07 that called the count loose was wrong: the two items are the resume state's, and
the one that covers the catalog and the profile together. The format half of both is closed,
written up as two new items near the top of this list. The older resume-state item is marked
closed only in part, because the verb that state carries still has no fallback variant.
The manifest of the offline archive, added on 2026-12-08, is a fifth file that declares one, and
requires it like the receipt does. Three more declare one since: a setting of the catalog and the
settings record (2026-12-15), and the preferences of the window (2026-12-21). The settings record
requires it; the other two read its absence as format 1.

The first wording of this condition asked for the serialised shape of every file the program
*writes*. That was the same error as the census two sections below, made one layer up: it
followed the writer. A freeze binds the reader, and this program's readers parse files it
never writes, among them a tree left by the product it replaces, a catalog a user edited by
hand, and winget's own output. Corrected on 2026-12-06, before anything was released.

## Known gaps, found by building the thing

Each of these is real and written down rather than discovered. Most are reachable by a user; an
item that is only a hazard of the test harness says so in its own text, and the product cannot
reach it.

Swept against the code on 2026-12-07, every item, in three passes that each read a third of the
list and reported only a factual mismatch with the code as it stands. Of the 91 items read, 67
still described the code exactly; 3 described code that had been repaired days earlier and whose
headline was simply false; 18 were still real but carried one false sentence, usually a figure
that had moved or a mechanism that had since changed; 3 rest on measurements that need a Windows
machine or a virtual one and cannot be rechecked from the repository. Four items were left out
because they had been written the same day. Every repair in that pass is dated inside the item it
touches, so this paragraph is the only place that counts them.

Two things worth knowing about how the rot happened, because they will happen again. The repairs
of 2026-12-05 and 2026-12-06 were real work that landed with the item describing its own
pre-repair state left standing, which is the sweep-every-sentence rule of 2026-12-05 applied to
items rather than figures: a commit that repairs something has to go looking for the paragraphs
that claim it is broken. And two of those commits inserted lines into the middle of two files, so
every line citation below the insertion point in those files was low by exactly that amount; 24
such citations were corrected in this pass, counted as the line numbers this file's own diff
changed. The citation guard committed the same morning could
not see any of it, for two reasons now written into its own item: a citation without a full path
is outside its scope by design, and two of its markers had been anchored on the text that had
drifted into the cited line rather than on the construct the sentence names, so it certified them.

- **The per-user overlay catalog is read by the command line only.** `apply_overlay` has
  exactly one caller in production, in the command line crate; the window loads the shipped
  catalog and stops. So a user who puts an application in their own folder sees it with one
  interface and not the other. Measured on 2026-12-06 by listing the callers.
- **A build that carried no catalog served an empty one and said nothing. Closed 2026-12-07.**
  `shipped_catalog` returned `Ok` with an empty catalog whenever the embedded listing came back
  empty, so the product reported zero applications with no error. It now refuses an empty listing
  for the applications directory and for the profiles directory, naming the one it found nothing
  in, through an error of its own. Both callers already propagated, so failing closed needed no
  new plumbing.
- **This item called the defect developer-facing, and that was the weaker half of it.** A debug
  build does not embed the catalog, it reads a path baked in at compile time, so a moved checkout
  or a renamed drive breaks it; that is what the item described, and it is a developer's problem
  because a release build embeds the catalog instead of reading that path. The half it missed:
  the embed derive checks only that the
  folder **exists** at build time and never that it holds anything
  (`rust-embed-impl-8.14.0/src/lib.rs:482`, read in the registry source on 2026-12-07). So a
  **release** build made from a tree where `catalog/apps/` is present but empty compiles cleanly,
  embeds nothing, and ships a zero-application product to a user. A bad merge, a sparse or
  incomplete checkout, a `.gitignore` slip or a quarantined folder produces that tree. The repair
  is the same either way; the priority is not, which is why this closed before the release rather
  than after. Measured on 2026-12-06 by searching the built binaries, before the catalog grew: the
  release one carried all 195 application names then in it, the debug ones carry a path instead.
- **No test in this tree can prove that the unembedded configuration fails closed**, and the code
  says so where the check sits. The only way to make the dependency return nothing is to make the
  baked path not resolve, which means moving the real `catalog/` directory out from under a
  running test. The three tests that exist cover the assembly through a seam that takes the two
  listings and a reader, which is where the check is, and they catch a check that is absent,
  misplaced or mislabelled. That is the honest boundary of what they prove.
- **The translations are embedded the same way and die at the same instant, so the program cannot
  report this in a sentence.** `winforge-cli/src/locale.rs:32-34` and
  `winforge-gui/src/i18n.rs:29-31` both embed `i18n/` through the same mechanism and the same
  kind of compile-time path, and both
  fail open and silent by construction. In a moved checkout every lookup returns the loader's
  fallback, which names the key rather than saying anything. So what carries the diagnosis is a
  name, and it is worth knowing which one: on the command line the Fluent key, and in the window
  the variant's own name inside the `Debug` form that Rust prints for a returned error. **Not the
  error's English `Display` string**, which was written for this and which nothing prints:
  `CliError::Catalog` holds the cause as a `#[source]` under its own `#[error("catalog error")]`,
  the command line words the cause through Fluent instead, and the window's wrapper has a fixed
  sentence of its own that omits its source. Naming the variant well is therefore the thing that
  pays, and it is cheap; making that `Display` string reachable is a change to how two callers
  render an error and belongs to its own lot. Repairing the `i18n/` folders belongs to another
  one again: a program whose translations are gone cannot announce that through its translations,
  which is a different design problem.
- **Closed on 2026-12-22: refusing to start left the window with no way to say why, and in a
  release build it said nothing at all.** A Windows message box now says it, with the cause and the
  folder of the diagnostics files, and the window has written a diagnostics file since 2026-12-07.
  The reasons are in `docs/decisions.md`, entry of 2026-12-22 on a window that cannot open. What
  follows is the item as it stood. A release window is built with `windows_subsystem = "windows"`
  (`winforge-gui/src/main.rs:20`, deliberately, because people double click it), so it has no
  console and the error Rust prints on a returned `Err` goes nowhere. The window also installs no
  logger, so its `log::error!` lines are discarded too. Measured consequence of closing the gap
  above, and it is a trade rather than a win: in the release half that the gap item says reaches a
  user, the window used to open and list zero applications, and now it does not open and shows no
  message. Failing closed is still right, because a product that quietly claims to know about no
  applications is a wrong answer rather than a quiet one, but the reader is owed a sentence. The
  repair is a dialog on the one path that refuses to start, before `run` returns, and it is a lot
  of its own because the window has no mechanism for saying anything before it exists. Found on
  2026-12-07 by reviewing the repair above rather than by using the program.
- The neighbouring case is **not** a defect, and was checked again for the same reason: a missing
  download hosts file yields an empty list of *extra* hosts, which is the default set alone, so
  that one fails closed. It reads the file by name through `embedded_text` and never calls
  `shipped_catalog`, which is why the new error cannot reach its fail-open arm.
- **Every size this program printed read `{NUMBER()}` instead of a number, and that was
  repaired on 2026-12-04.** The three size messages and the duration in a receipt listing
  called Fluent's `NUMBER()`, which must be registered on the bundle with `add_builtins` and
  which the loader this program uses never registers. Read in the dependency's own source on
  2026-12-04. So "downloaded 4.1 MiB" came out as "downloaded {NUMBER()} MiB", in both
  languages, on every download line of every run. Nothing caught it because no test asserted
  a rendered size. The four keys now take a whole part and a fraction part, no `.ftl` in this
  workspace contains a Fluent function reference, and a guard in the i18n check crate refuses
  one, by parsing rather than by searching for a string. Corrected on 2026-12-07: this sentence
  said the loader refuses one. It does not. The loader renders the call literally, which is the
  whole reason the defect shipped; the refusal lives in the test suite. The entry of
  2026-12-04 in `docs/decisions.md` records the repair. This line was left in the present
  tense for a day after the repair landed, which is the drift this file is meant to prevent.

- **A bootstrap registers winget for the account that elevated, which is not always the person.**
  Deploying a package without asking for all users registers it for the user of the process
  token. Someone who elevates with another account's credentials installs winget into that
  account, and the person at the keyboard still has none. The program does not detect this: it
  names the account in its question so the reader can stop, and its own check says only that
  winget answers here, never that the person has it. Reading the token would need either unsafe
  code or a dependency.

- **A winget that is present but whose source index is broken is still not noticed.** The probe
  asks whether winget starts, on purpose, because asking whether it can search would declare a
  machine with no network to have no winget. So a machine whose index is missing answers
  "present", the run proceeds, and every operation fails with the raw code in its receipt while
  nothing anywhere says the index is the cause. A bootstrap performed by this program checks the
  index afterwards, so this is only about machines it did not bootstrap.

- **A bootstrap leaves no receipt.** Three artifacts are deployed and nothing on disk records
  it, so `winforge receipts` cannot show it and no removal is ever offered. This sits against
  the decision that installations are recorded so they can be taken back off. The cost is not
  the receipt format, which would accept it: it is that the end-of-run counters would count
  winget as an application and a run carries one kind of operation, so a bootstrap wants a
  record of its own.

- **The model now contradicts itself about MSIX.** The installer family for a package declares
  that it cannot run without a window because a package is deployed through an API rather than a
  process. Since 2026-12-04 this program deploys packages, so that sentence is false in general.
  No catalog entry uses that family, so no answer on any machine is wrong today, and the 18
  Store entries are where it will matter.

- **Closed on 2026-12-09: nothing stopped two runs at once.** A run takes `run.lock` in the
  receipts folder before it downloads or deploys anything, and a second run of the same account is
  refused: exit code 1 on the command line, an aborted run in the window. The lock is per account,
  so runs of two accounts of one computer can still overlap. What follows is the item as it stood.
  There is no instance lock anywhere, so two bootstraps
  started together collide in the deployment service, the same way two installations collide in
  the Windows Installer mutex. The second is already written down as a rule for whoever runs the
  program; the first is not enforced either.

- **A dry run says nothing about the 328 MB.** `--dry-run` returns before the tool probe, so the
  one command whose job is to say what would happen is the one command that cannot mention the
  largest thing a run might do.

- **A resolved download URL was reported to a reader, and for a GitHub release that URL is a
  short-lived credential. Closed 2026-12-07.** Measured 2026-12-04: `github.com` redirects a
  release asset to a signed URL carrying a signature and a token in its query string, valid for
  about an hour. `Target::parse` kept the query inside its path field and `Display for Target`
  reproduced it, so the string `fetch` returned as the final URL carried the token to 13 places.
  Counted on 2026-12-07 as the sites that format a URL derived from a target through `Display`:
  the 2 per-operation log lines in `executor.rs`, and 11 error construction sites in the download
  module across 7 distinct variants, being `Network` three times, `NotAnInstaller` and
  `HttpStatus` twice each, and `DigestMismatch`, `TooLarge`, `InsecureUrl` and `HostNotAllowed`
  once. Those 7 variants were worded by 8 Fluent keys in each language, and are worded by 11 since
  2026-12-07, when naming the hop that redirected added three keys per interface: a chain key for
  the host refusal, which already had a redirect key, and both a redirect key and a chain key for
  the insecure refusal. An earlier wording of this sentence said each refusal gained two keys,
  which is wrong by one and was written without re-deriving it from the commit. Counted as the
  keys the 7
  reach through `render.rs`, which excludes `engine-error-invalid-url` and
  `engine-error-too-many-redirects`: the first is fed raw text that is filtered separately, the
  second the URL the catalog declared. Repaired at the one place that produced all 13: the target
  keeps its query in a field of its own, hands it to the HTTP request alone, and never prints
  it. No serialised shape, no Fluent string and no existing
  assertion changed.
- **Three error messages still print a query, and that is deliberate.** `TooManyRedirects`, and
  the declared address inside the `RedirectOrigin` that `HostNotAllowed` and `InsecureUrl` both
  carry since 2026-12-07, hold the URL the **catalog declared**, not one a
  server minted, and 3 catalog entries declare a query today (`aimp`, `battle-net`, `discord`).
  That text is this project's own, a reader needs it to recognise which entry failed, and no
  catalog entry declares a credential. So the invariant this repair delivers is the narrower one:
  no **resolved** URL reaches a report. A declared URL does, whole.
- **This item was wrong about which site was exposed, and the document it came from said so
  itself.** What follows is kept because the error is more useful than the defect. The sentence
  above used to claim the log file held the token "for the 7 GitHub entries". It could not. The
  log line is written only after a download succeeds; 6 of those 7 entries declare a winget
  source first and never reach their direct URL, and the 7th, `fluent-cleaner`, is a `.zip`,
  which is refused as content before any log line exists. So the two sites this item named were
  the only ones that could not fire, and the eleven error sites it did not name were the ones that
  could: the reachable leak was a refusal message, not a log file.
  A working note of 2026-12-04, not published, states both halves four lines apart, its first
  finding ending "none of these 7 entries reaches its direct source today" and its second then
  claiming the log holds their tokens. The entry of 2026-12-04 in `docs/decisions.md`, the one
  about the allowed GitHub host having moved, had already recorded the reachability correctly, in
  a paragraph amended on 2026-12-05 to correct the same count. The claim
  was inherited twice by copying, into this item and then into the first design of the repair,
  and neither copy re-derived it. **Why no test caught it**: no test could. A claim about which
  code path a reader reaches is not a property of the code, so nothing in the gate was ever
  going to disagree with a sentence that was simply never checked against the catalog.
- **Two figures in these documents are recomputable and nothing guards them.** The count of sites
  that report a resolved URL, and the count of Fluent keys that word them, are both derivable from
  the code and both now sit in prose only. `documented_figures.rs` is the guard for exactly this
  species of claim, but it has no measurement for either, so marking them means extending its
  `measurements()` function with one that counts error construction sites and one that counts
  Fluent keys interpolating a URL. Written down on 2026-12-07 rather than done, because both
  measurements are more delicate than the figures they would lock: a construction-site count has
  to decide what counts as a site, which is the judgement the prose now states explicitly instead.
- **Closed on 2026-12-07: a refused HTTPS downgrade read as a catalog that declared an insecure
  address.** `Target::check` tests the scheme before the host, and `EngineError::InsecureUrl`
  carried the refused address alone, so a declared `https` URL that a server redirected to `http`
  was refused with the `http` address and nothing saying a server put it there. The reader
  concluded the catalog entry was wrong when the server was. Both refusals now carry
  `RedirectOrigin`, so the insecure refusal has its own redirect wording in both interfaces and
  both languages, and the sibling refusal stopped claiming that the declared address was the one
  that redirected. The address that redirected is stored as the reportable form of a target, which
  holds no query and no user information, because unlike the declared address it is minted by a
  server and could otherwise carry a credential. Neither `EngineError` nor `EngineCause` derives
  `Serialize`, so these fields touched no serialised shape; after the v1.0 freeze the same change
  would not be free.
- **A log line names the host of the last hop only, so it cannot tell a chain from a hop.** A
  declared `github.com` that redirects straight to `release-assets.githubusercontent.com` and one
  that passes through another allowed host on the way produce the same record. `fetch` already
  walks the whole chain, and `RedirectOrigin` now names the one hop that redirected to a refused
  address, so carrying every distinct host in order would cost a vector and a push. Left open on
  2026-12-07 as a diagnostic improvement. The wrong-sentence defect that once belonged here is
  repaired: a refusal after two or more redirects used to say the declared address redirected to
  the refused one, and now names the hop that did. The value of the ordered vector depends on a
  log that someone reads: the command line writes to the error stream only when
  `WINFORGE_LOG` is set, and since 2026-12-07 both front ends also write a diagnostics file
  at `warn` by default (see the item on the window's log below).
- **The bootstrap refusals discard where a refused address came from.**
  `BootstrapCause::NotHttps` is a unit variant worded as a link that is not HTTPS and prints no
  address, and `BootstrapCause::RefusedHost` keeps the host and drops the redirect origin the
  engine variant now carries. A field on the engine variant cannot improve either wording.
  Found on 2026-12-07 while naming the redirecting hop; left alone on purpose.
- **The last redirect target is never checked at a budget of zero.** With `max_redirects` at 0
  the loop in `fetch` runs once and the caller gets `TooManyRedirects`. The address a redirect
  points to is tested at every budget of 1 or more, and
  `a_redirect_that_leaves_the_allowlist_is_refused_and_names_the_host` proves it. What is never
  tested, at any budget, is the target of a redirect taken on the last pass the budget allows:
  the loop assigns it and then ends. The default is `DEFAULT_MAX_REDIRECTS`, which is 10. Noted
  on 2026-12-07, not repaired. An earlier wording of this item said the target of a *first*
  redirect is never tested, which is false from a budget of 1 upward; it was written while
  repairing a false sentence elsewhere, which is the whole reason this document states its
  counting rules.
- **No refusal here is serialised, so the shape of an error can still change.** Neither
  `EngineError` nor `EngineCause` derives `Serialize`, which made adding `RedirectOrigin` to two
  refusals free on 2026-12-07 in a way it will not be after the v1.0 freeze.

- **On a computer with no package manager, this program installs nothing at all.** Measured
  2026-12-04 on a Windows 11 virtual machine installed from the 25H2 image: winget is absent
  from that image, 186 of the 195 catalog entries name a winget source and are planned to it,
  and the run failed with nothing installed. Only 15 entries carry a vendor URL this program can <!-- figure: direct-resolvable = 15 -->
  resolve, and of those only 7 record an installer that can run without a window, so even a <!-- figure: direct-resolvable-unattended = 7 -->
  fallback would reach 7 of the 195 entries the catalog then held. Since 2026-12-04 the run is at least refused once, before <!-- figure: direct-resolvable-unattended = 7 -->
  anything is downloaded, with the tool named: that is honesty, not capability. The entry of
  2026-12-02 in `docs/decisions.md` promised that this case would be answered by installing the
  package manager, and the measured cost of doing so is now written there as an open decision.
  Since the second measurement of 2026-12-04 the chain itself is no longer the obstacle: it was
  carried out in one process, winget answered in that same process, and the run could have
  carried on.

  Repaired on 2026-12-04, and this item went on claiming otherwise until 2026-12-07. The headline
  is no longer true: with `--install-winget` the command line deploys the package manager and
  then carries out the plan in the same run. The mechanism this item called open was decided and
  shipped the same day: one named exception now allows this program to run `powershell.exe` with
  no profile, no interactivity and a single command, for the one act of registering the package.
  The "runs no PowerShell" premise the item reasoned from was withdrawn in `docs/decisions.md`
  on 2026-12-04, in the entry that grants exactly that permission and no more.

  What the item still measures correctly is the shape of the fallback if the deployment is
  declined or fails: 15 entries carry a resolvable vendor URL and 7 of those can install without
  a window, so a catalog-only path remains a small fraction of the whole. Both figures were
  re-measured on 2026-12-07.

- **The environment is always assumed to be ordinary hardware.** Nothing detects a virtual
  machine or Windows Sandbox yet, so the 28 environment restrictions in the catalog never <!-- figure: environment-restrictions = 28 -->
  trigger. On a physical machine the answer happens to be right; inside Sandbox or a guest
  it is wrong. The 28 rows sit on 18 entries: 18 name Windows Sandbox, and 5 entries name a <!-- figure: environment-restrictions = 28 --> <!-- figure: environment-restriction-entries = 18 --> <!-- figure: sandbox-restricted-entries = 18 --> <!-- figure: hypervisor-restricted-entries = 5 -->
  hypervisor, so inside Sandbox 18 applications that should be kept out would be offered and
  inside a guest 5 would. Measured 2026-12-05; this line said 24 and 17 before.
  The assumption is one constant: `crates/winforge-cli/src/install.rs:73` is <!-- cite: crates/winforge-cli/src/install.rs = ASSUMED_ENVIRONMENT: Environment -->
  `pub(crate) const ASSUMED_ENVIRONMENT: Environment = Environment::PhysicalMachine`, read
  at `install.rs:383`, `resume.rs:80` and `update.rs:77`, by the two readers of the offline
  archive at `archive.rs:123` and `archive.rs:220` of the command line, and the window answers the same
  from `crates/winforge-gui/src/machine.rs:228`. Nothing in the workspace detects a guest or <!-- cite: crates/winforge-gui/src/machine.rs =         Environment::PhysicalMachine -->
  a sandbox, so none of the 28 rows can match today. That did not take the spelling of
  these values off the pre-freeze list below, where the item is now closed: the freeze binds
  what a reader accepts, not what a writer emits. Citations read on 2026-12-06.
- **The command line is the accessible path and does not yet reach everything the window
  does.** Audited 2026-12-03 by walking every gesture the window can perform and looking
  for its equivalent command. Three holes, in order of how early a person meets them:
  picking one of the five shipped profiles, which the window lists and the command line <!-- figure: catalog-profiles = 5 -->
  could only be handed as a file path; saving the current selection as a `profile.toml`,
  which is how the portable bundle is produced and which only the window can do; and
  stopping a run after the installation in progress, which the window offers as a button
  and the command line did not offer at all. **All three are closed**: `--profile` takes a
  shipped profile name and `winforge profiles` lists them, `winforge save-profile` writes
  the file the portable bundle is built around, and Ctrl+C asks a run to stop after the
  installation in progress through the `ctrlc` crate rather than an exception to the ban on
  `unsafe`. Everything else the window does has a command. The audit is worth repeating
  whenever the window gains a gesture, because the obligation is now permanent.
- **A removal could not be stopped. Closed 2026-12-07.** `uninstall` ran one application at a
  time with no seam to stop between them, so Ctrl+C there was heard by a handler that nobody
  read. Found while building the stop seam for installations, 2026-12-03, and left rather than
  half done. It was worse than that wording said, measured before the repair: the handler was
  armed only inside the shared function the install, resume and update verbs go through, which a
  removal never reaches, so a removal process had no handler of ours at all and the first press
  ended it in the middle of whatever the uninstaller was doing.

  The removal now arms the handler after the confirmation question, reads the signal before every
  application including the first, finishes the one in progress, and names the ones it did not
  attempt together with the command that removes them. Re-running that command is safe because
  the entries already done report themselves as already removed. A line now names each
  application as its removal starts, without which the notice would promise that "the one in
  progress" will finish while never having said which one that is, and the reader would wait with
  no output for as long as the uninstaller takes.

  The signal arrives as a trait object through the session's services, not by reaching for the
  process-wide flag, so a test can ask for a stop after a chosen number of applications. That was
  the correction a challenge made to the design before it was built: a check written against the
  private static would have shipped with no test but a manual one.

  What this deliberately did not settle, and what settled it. A stopped run's exit code was
  left open here on purpose, because both verbs end through one rule and deciding it for the
  removal verb alone would have made the two disagree. It was settled on 2026-12-07 for both at
  once, in the item further down this file: a stopped run exits `Exit::Unfinished`, code 7, and
  a second press leaves by that code rather than by the failure code. Until that day a stopped
  removal exited exactly as a complete one did.

  Two rough edges a review found and that were left, both knowingly. The new line is said before
  the engine is consulted, which is the whole point of it, so an entry that turns out to need
  nothing reads as "removing" and then immediately as "already removed, nothing to do": the two
  lines contradict each other for the length of one call. And the removal verb reads nothing
  about quietness anywhere, so this line is printed whatever the reader asked for, where the
  install loop gates its own progress. Neither is a regression; both are now written down.
- **A closed pipe during a removal loses the run's own report, where the same thing during an
  installation is ignored on purpose.** Every narration call in the removal loop carries the
  error up, so a reader who pipes `uninstall` into a program that exits early aborts the command
  between two applications: the `--json` block and the exit computation are both skipped, and the
  process ends as a failure with some applications already removed and the receipt stamps
  written. The install loop writes its progress with the result deliberately discarded, under a
  comment saying a closed pipe must not stop an installation. One of the two verbs is wrong and
  it is not the install one. Measured 2026-12-07 by reading both loops; a removal is a rarer act
  than a plan, which is why it had not been met. Corrected on 2026-12-22: not every call. The line
  that says a removal starts has discarded its result since it was added on 2026-12-07. The lines
  that say how each removal ended still carry the error up, on purpose according to the comment in
  `crates/winforge-cli/src/receipts.rs`, and that is enough for the loss described here.
- **Closed on 2026-12-09: the window had never been opened.** It opened, drew itself and answered
  clicks and typing on the probe virtual machine with the display adapter disabled, and it has
  been looked at on the development machine since. The measurement is in `docs/decisions.md`,
  entry of 2026-12-08 on winget and the window. What follows is the item as it stood.
  Everything about it is covered by windowless tests
  and by reading its code. There is no Windows virtual machine on the development machine,
  so the first time a person sees this window will be the first time anybody does.
- **French output can still carry English in a few details.** The causes the core reports
  are typed (`DetectionObstacle`, `DetectionFailure`, `UnattendedObstacle`) and each has a
  message in English and French, in the command line and in the window. What remains is
  the detail of `DetectionFailure::Other` and the operating system messages inside the other
  detection failures. Narrowed on 2026-12-07: this item used to name the `detail` of a failed
  operation first, and called it free text by design. Both halves are now wrong. A failed
  operation has carried a typed cause since 2026-12-06, worded in both languages by both
  interfaces, and its free-text detail is no longer shown to anybody: it goes to the logs. The
  claim that the detail carries what an installer or a package manager said was itself retracted
  in the code, which never reads a child process's output, and typing the rest is open work
  rather than something the design refuses. Catalog content
  (descriptions, dependency reasons) is authored English and is a separate decision.
- **`>` is not an update test, and nothing enforces that but a doc comment.** `Version`
  orders two versions whose numbers are equal by their raw text, so `3.0.20.0 > 3.0.20`
  while both name the same build. That is deliberate, so that a sort is stable, and it is
  why `Version::is_newer_than` exists and is the only honest way to decide an update.
  Decided 2026-12-03. The gap that remains is that a future caller can still write `>` and
  get a wrong answer: the type cannot refuse it, and there is no lint for it.
- **Detection said "not installed" for 15 applications that winget saw installed. Closed
  2026-12-03**, each of the 15 measured one at a time against all three uninstall hives in
  both views and against the real paths on disk. They had five different causes, the
  opening diagnosis covered four of them, and 14 rules were corrected; the reasoning and the
  stability rule that replaces that diagnosis are in `docs/decisions.md`. Two of the 15 were
  not defects: `windows-firewall-control` and `google-antigravity-ide` are genuinely absent
  and winget is matching an uninstall record that outlived its files. What remains open is
  the general shape rather than this list, in the three gaps below.
- **`winget list` reporting an application installed is not evidence that it is present.**
  It matches uninstall records by display name, and a record can outlive everything it
  describes. Measured twice in one catalog of 195: Windows Firewall Control has a key, a
  version and an automatically starting service whose image path is the literal text
  `-update\wfcs.exe`, with no binary of that product anywhere on the machine; and the
  Antigravity IDE record survives an install that a sibling package of the same vendor
  destroyed in place, its removal command pointing at a `unins000.exe` that is gone. Any
  future comparison against a package manager has to treat its "installed" as a claim, the
  way the update check already treats its "newer version available".
- **A wildcard file candidate turned a permission refusal into "absent". Closed
  2026-12-03.** The branch without a wildcard reported `PathUnreadable`, which reads as a
  failure, while the branch with one logged a warning and returned nothing, which reads as
  confident absence. Found while settling how to detect Teams: a full path inside
  `C:\Program Files\WindowsApps` probes fine, while listing that folder is refused, so a
  wildcard there answered "not installed" for an installed application. The two branches now
  forgive the same error kinds through one shared rule, and the line between a miss and a
  failure was measured rather than chosen: an absent folder, an unmounted drive letter and an
  unreachable network host all answer `NotFound` to `read_dir`, a path component that exists
  as a file answers `NotADirectory` while the path beneath it probes as simply absent, and a
  refused folder or an invalid name is an error to both branches. The two further swallows in
  the same function, a discarded per-entry error and a discarded probe error, are kept and
  reported only when no entry matched at all, because a sibling that did match is a real
  install. It was reached by the 28 entries that use a wildcard (25 until 2026-12-09, then 27), not by all 173 file rules (174 until 2026-12-09, 172 after, 175 before that) as <!-- figure: wildcard-entries = 28 --> <!-- figure: detection-file-rules = 173 -->
  an earlier version of this line said. **The invariant to watch is not "no parent is
  ACL-locked" but "no parent yields an error kind neither branch forgives", measured on
  2026-12-03 as true for all of them.** The entry counts here read 18 and 145 until 2026-12-05;
  both were taken before 15 command rules and 2 feature rules became file rules.
- **A non-conclusive application disappears from `list` entirely.** `--installed` keeps what is
  present and `--available` keeps what is absent and installable, so an application whose
  detection could not decide appears under neither, with no third bucket and no reason column.
  Remeasured 2026-12-04, after 15 command rules became file and registry rules: **85 present, 95
  not installed and 15 that cannot tell, which was every one of the 195
  entries the catalog then held.** The 15 are invisible to
  both halves of `list`, together with any absent entry nothing can install. The count was 32
  unsupported on 2026-12-03, 15 on 2026-12-04 and 1 since 2026-12-08, so the hole narrowed without the <!-- figure: detection-unimplemented-entries = 1 -->
  defect in `list` itself changing at all. This predates the work of that day and is not a
  consequence of it, but it is the failure mode this project's own detection doctrine singles out
  as the worst, applied to its own output: a silent omission rather than a stated limitation.
- **An unattended caller cannot tell "already installed" from "could not decide".** A plan
  with nothing to do prints that it has nothing to do and exits 0, and a non-conclusive
  detection becomes a skip rather than an error, so `winforge install <app>` on a machine
  where that application's detection failed exits 0 having installed nothing. The skip is in
  the report with its typed reason, so a person reading the output is told; a script reading
  only the exit code is not. Found 2026-12-03 while weighing what turning a wrong "absent"
  into a failure costs. Giving a skipped-because-undecided plan its own exit code is a
  decision about the command line's contract and is not taken here.
- **A registry rule could name only one hive, so it could not say "per-machine or per-user".
  Repaired on 2026-12-03, and this item went on claiming otherwise until 2026-12-07.** A rule
  can now ask for both scopes: the local machine first, then the current user, with the first
  hive that holds the key answering, so a product installed in both scopes at different versions
  reports the machine one. Nine shipped entries already use it. Chrome, the catalog's
  `priority = 1` entry, is why the gap was found, and it is still a file rule with one candidate
  per scope, which the model also allows.

  What remains of the original asymmetry is only the shape of the rule, not what it can express:
  a registry rule still carries one path where a file rule carries a list of candidates, so a
  product whose key is named differently in the two scopes needs a file rule or a second entry.
  No shipped entry needs that today.
- **Three corrected entries have a second install shape that was not measured.** `mpc-hc`
  still ships a 32-bit build whose executable is named differently, `windirstat` 2.x offers a
  per-user install, and `google-antigravity-ide` has no measurable path at all while the
  vendor's other package occupies the folder it would use. No candidate was invented for any
  of them, so each stays undetected in that shape; the measured facts are in the entries'
  `maintainer_notes`.
- **Catalog and code disagree in writing about registry views.** Every `current_user` rule in
  the catalog declares `view = "both"` while the detection code documents that the per-user
  hive has one view only, so the second pass is a no-op. Harmless today, and one of the two
  statements is wrong.
- **"Up to date" is never written, and cannot be.** `winget upgrade` lists only what it
  considers upgradable, so an application missing from its table is either current, or
  unknown to winget, or known but unmatched to any installed entry. 173 of the 209 entries (174 of 210 until 2026-12-09, then 172 of 208) <!-- figure: detection-file-rules = 173 --> <!-- figure: catalog-applications = 209 -->
  are detected by file, and all but the fifteen added on 2026-12-06 register nothing for
  winget to match, so for most of the catalog "no row" is not evidence of anything. The
  command therefore reports "winget offers X", "not listed by winget" and the named reasons,
  and counts what it could not check.
- **The update check cannot be stopped for as long as it runs.** `run_process` polls every
  100 ms and consults no stop signal, so the first Ctrl+C during the single
  `winget upgrade` call is only read when the call returns, up to 21 seconds later. A
  second Ctrl+C ends the process, as everywhere else. Wiring `StopSignal` into the runner
  would touch the code path that runs installers and is its own lot.
- **A version cell holding a space is never matched.** winget prints the installed version
  it read from the registry, and 7 of the 648 versions on the development machine contain
  one, such as `08/26/2008 2.00.0000.54090` on driver packages. Such a row shifts the field
  count and is refused, so the application reports "not listed by winget" rather than a
  wrong number. Honest, and it loses a real update when it happens to a package this
  catalog carries. No shipped entry is known to be affected.
- **A pre-release outranks the release that supersedes it.** `Version` harvests every run of
  digits, so `4.0.0-rc.2` becomes `[4, 0, 0, 2]` and the released `4.0.0` becomes
  `[4, 0, 0]`. The release candidate therefore compares as the newer of the two, and
  `is_newer_than` answers `false` for the upgrade that should happen. The same mechanism is
  already visible in a passing test, `2.43.0.windows.1` giving `[2, 43, 0, 1]`. The type has
  no notion of a pre-release and cannot acquire one without a third answer, since
  `is_newer_than` returns a `bool` and has no way to say "cannot tell". Found 2026-12-03 by
  review, not by a failure. It was harmless while the update check only repeated winget's
  verdict, and it became a wrong answer on 2026-12-04, when carrying out an update began to
  compare two of this program's own readings to decide whether the version moved. Corrected on
  2026-12-07: this item still described that moment as being in the future. `windows-terminal-preview` is the entry in the
  shipped catalog that would meet it first.
- **Closed on 2026-12-22: a dependency's `min_version` was read and never enforced.** A file that
  carries it is refused, and the importer drops it with a line in its report. Enforcing it stays a
  feature nobody asked for. What follows is the item as it stood. The catalog can declare the
  lowest version of a dependency that satisfies it, the legacy importer fills it from
  `MinVersion`, and no code in the workspace ever looks at it afterwards. No shipped entry
  declares one today, and since 2026-12-06 a test sweeps the shipped catalog and fails the build
  if one does, so the shipped half can no longer go silent. A user's own overlay entry still can:
  the sweep reads only what is shipped, and plan building would treat the dependency as satisfied
  by any installed version. Found 2026-12-03 while separating the two comparisons, and narrowed
  here on 2026-12-07, since the item still said the first declaration of all would be silently
  ignored. It needs the
  numeric comparison `is_newer_than` is built on, never `>=`.
- **A version read from a file is the version of a file, not of a product.** Two of the
  three sources inside one resource routinely disagree: `explorer.exe` carries the fixed
  number `6.2.26100.9974` and the string `10.0.26100.9949`. The rule that picks between
  them is written down and tested against 13 measured files, but it is a rule of thumb, and
  an application that ships a stale resource will report a stale version. Detection by
  registry reads the vendor's own `DisplayVersion` and does not have this problem.
- **6 of the 85 applications detected on the development machine show no version, and three of
  those six are deliberate.** Measured 2026-12-04. The detected count went 55, then 73 on
  2026-12-03 when 15 wrong rules were corrected and four more were repointed at the files that
  are really there, then 83 on 2026-12-04 when 15 command rules became file and registry rules.
  Three of the six are defects nothing can fix: `epic-games-launcher`, `office365` and
  `ultimaker-cura` carry no version resource at all. `windows-sandbox` withholds it on purpose,
  its file carrying a component servicing number rather than a version of the feature. So do
  `dotnet-desktop-runtime8` and `dotnet-desktop-runtime9`, because the version those entries
  mean is in the matched folder's name and the resource inside the file reads a sixty-character
  servicing string. Returning the matched folder's version, which the wildcard
  branch already computes and discards, would answer those two exactly. **It is not the free
  change this entry first implied, measured 2026-12-04.** Of the 28 entries whose file rule <!-- figure: wildcard-entries = 28 -->
  carries a wildcard, the matched folder name is a bare version in exactly 3, the dotnet trio.
  In the other 24 it is not: the wildcard stands for a winget publisher hash in 17 of them, <!-- figure: publisher-hash-wildcard-entries = 17 -->
  and for a name with the version embedded in the remaining 7, `app-*`, `Blender*`,
  `Python3*`, `jdk-21*`, `UltiMaker Cura*`, `Creality Print*` and the executable name under
  Antigravity's own directory. This line said 17 for the middle group until 2026-12-05, which
  was at that time the number of entries that look under the winget package directory at all. Two of those
  17 are not publisher-hash wildcards: `microsoft-ai-shell` writes the hash out literally and
  carries no wildcard at all, so it is not one of the 28, and `google-antigravity-cli` <!-- figure: wildcard-entries = 28 -->
  wildcards the executable name with the hash literal. 3 plus 17 plus the 5 examples this line
  used to name came to 25 by coincidence; the true split was 3 plus 15 plus 7, and 3 plus 17 plus 7 since 2026-12-09, when claude-code and telegram gained a machine-scope winget candidate, and <!-- figure: publisher-hash-wildcard-entries = 17 -->
  `creality-print` belonged to no named group. The version the branch
  computes is therefore sound as an ordering key, which is all it is used for, and unsound as
  an answer. Reporting it would need a new per-entry field in the catalog format saying that
  this rule's folder name is a version, which buys a version for 3 entries at the cost of a
  format addition. That trade is the decision not yet taken, and it is larger than it looked.
- **One detected version carries build metadata and reads as 46 characters.**
  `proton-drive` reports `3.1.0+01410603a462352fe2ba092bf91a7655fb784fc4`, because
  `ProtonDrive.exe` puts a commit hash in its product version string and the reader prefers
  the product version over the fixed file version, which is `3.1.0.0`. Measured 2026-12-03:
  it is the only one in that state. **It stopped being cosmetic on 2026-12-04.** This entry
  said the number could not matter because an update verdict compared winget's own two columns
  and never this one; since an update is carried out, the verdict compares this program's own
  reading from before the run against its own reading afterwards, and a version that does not
  move is reported as a failure. This number is read the same way both times, so a successful
  update of `proton-drive` would be reported as a failure. Changing which of the two
  resources wins would touch all 173 file rules (174 until 2026-12-09, then 172), so it needs its own measurement across the <!-- figure: detection-file-rules = 173 -->
  13 files the current rule was tested against, not a local fix for one entry.
- **The interface test binary crashed in this machine's graphics driver, and the tests now
  draw through the software renderer.** Diagnosed on 2026-12-05 from a faulting stack. It
  had to be captured by running the binary under the Win32 debug API: the fault leaves no
  Application Error event behind (checked the Application log from 2026-11-28, 17061 events,
  8 crash records, none of them this binary) and this machine has no debugger installed and
  no permission to add a Windows Error Reporting LocalDumps key. The faulting thread is
  three frames deep and not one of them is ours: `RtlUserThreadStart`,
  `BaseThreadInitThunk`, `nvoglv64.dll+0xa3b748`. The access is an **execute** of
  `0x0e64ff60`, an address inside no loaded module, so an NVIDIA driver worker thread called
  a stale code pointer. The process that renders through wgpu maps 75 modules, among them
  `nvoglv64.dll`, NVIDIA's installable client driver, which is what serves Vulkan on
  Windows, and `ow-graphics-vulkan.dll`, an Overwolf Vulkan layer injected into the test
  process; through the software renderer it maps 28 and neither of those. So the fault is
  below iced and below wgpu, in this machine's graphics stack. The earlier guess that it sat
  "in the renderer or in the toolkit's test harness" was half right: it is in a renderer,
  the vendor's, not iced's.
  Figures, all measured on 2026-12-05 on this build, each with its own denominator and never
  pooled across settings or averaged into one another:
  `cargo test -p winforge-gui -- --test-threads=1` on wgpu, earlier that day, 9 runs,
  1 crash, the one that exited 0xc0000005 at that step of a full gate run after
  `the_log_is_collapsed_until_it_is_opened` reported ok, the other 8 clean; the same command
  on wgpu later the same day, 20 runs, 20 clean, which neither retracts the 9 nor is
  weakened by them, so the two stand side by side and the whole of it is one crash in 29
  runs of that command on wgpu, a figure now historical because the backend has changed;
  the interface binary alone under the debugger on one thread on wgpu, 43 runs,
  1 access violation, the one the stack above came from, and those 43 are two back to back
  batches of 3 and 40 rather than one series, because the first batch stopped when the
  harness that was recording it failed to format the very exit code it had just caught;
  the same binary under
  `ICED_TEST_BACKEND=tiny-skia`, 200 runs, 200 clean, mean 3.55 s against 32.6 s. A
  reproducer that did nothing but build and drop 1200 renderers, one per freshly spawned
  thread as libtest does, produced no fault at all, so the create and destroy churn is not
  sufficient on its own and the exact trigger inside the driver is still unnamed.
  `.cargo/config.toml` now sets `ICED_TEST_BACKEND=tiny-skia`, which takes the vendor driver
  out of the test process altogether and cut the interface binary from 19 s to 2.16 s. The
  2026-12-03 claim of 10 clean runs out of 10 on one thread is left standing as what it was:
  a small sample of a setting that lowered the rate without touching the cause. The
  2026-12-05 crash in 9 runs is counted once, in the figures above, and not again here.
  Which backend wgpu chose was measured too, not inferred: forcing `WGPU_BACKEND=vulkan`
  loads the same module set as the default, `nvoglv64.dll` and the Overwolf layer included,
  so the default path is Vulkan; forcing `WGPU_BACKEND=dx12` loads 55 modules and neither of
  those, and all 36 tests still pass. So dx12 is a third option if these tests are ever
  wanted on real hardware again: it keeps a GPU and drops the injected Vulkan layer. It was
  not chosen because it is slower than tiny-skia and still trusts a vendor driver, and
  nothing in these tests looks at a pixel.
  **What is no longer unknown:** the real window cannot take this path. `iced_wgpu` creates
  a device in exactly two places, the headless constructor that `iced_test` calls once per
  `draw()` and the window compositor that `winforge_gui::run` calls once at startup. The
  repeated create and destroy only ever happened in tests.

- **`i18n::use_language` races with text lookups; that, not the crash, is why the interface
  tests ran on one thread, and one thread now stays only to keep the other binaries from
  drifting into the same race.** Found on 2026-12-05 while measuring the crash above:
  one run in 40 with the default thread count failed with exit 101, a panic and not an
  access violation, in
  `a_run_whose_thread_vanished_ends_with_a_plain_sentence_not_a_frozen_screen`, where a text
  that is always drawn was not found as expected. The mechanism, corrected on 2026-12-05
  after the first diagnosis said a lookup "misses": no lookup ever misses. `select` in
  `crates/winforge-gui/src/i18n.rs` does two things that are not atomic together.
  `i18n_embed::select` builds a whole new set of Fluent bundles with
  `FluentBundle::new_concurrent`, whose `use_isolating` defaults to true, and publishes them
  with one atomic swap; only the following `set_use_isolating(false)` clears the flag, and it
  has to take a write lock. In between, the process-wide loader is live with isolation on,
  and a thread formatting a message there gets U+2068 and U+2069 around a placeable.
  Isolation applies when the flag is on, the pattern has more than one element, and the
  placeable is not a message reference, a term reference or a string literal; more than one
  element alone is necessary and not sufficient. A reader loads one consistent snapshot of
  the loader, so there is no half-built table to land in. Every `app_with` in
  `crates/winforge-gui/tests/support/mod.rs` called `use_language("en")` with no lock while
  another test was inside `draw()`, and `shows()` compares with exact equality, so
  `"3 to install, 2 skipped"` lost against the same text wrapped in isolation marks.
  `use_language` has one occurrence in `crates/winforge-gui/src/`, its own definition, so
  only tests reach it: the window calls `init()` once before iced exists. It is a
  test-harness hazard and not a product defect.
  Two things changed on 2026-12-05.
  `no_message_renders_an_unresolved_placeholder_or_a_missing_key` now asserts that no message
  of the sweep, in either language, carries U+2068 or U+2069, which is the invariant that
  matters. The oracle partly existed before: with the clear at the end of `select` commented
  out, two older tests failed as well, `every_size_band_is_rendered_in_both_languages` and
  `the_unit_is_chosen_from_the_rounded_value`, so only size bands were covered, and the sweep
  assertion generalises that to every key in both languages. And `use_language` returns early
  when the requested identifier equals the first of `LOADER.current_languages()`, compared
  whole and not through `current_language()`, so a regional folder is never skipped as its
  parent language. That closes the window for the interface binary: its only call, in
  `app_with`, passes `"en"`, so it is free from the first call and `select` is never reached in
  that binary at all. `app_with` takes no lock on purpose: `RENDERING` is a non-reentrant mutex
  held for a whole `Drawn` lifetime, and putting it in the most used constructor would turn a
  loud flake into a hang.
  The two `set_use_isolating(false)` calls in `src/i18n.rs` have disjoint oracles, so the new
  assertion does not guard both. It also no longer establishes the flag it checks:
  `FluentLanguageLoader::new` seeds `current_languages` with the fallback language (i18n-embed
  0.16.0, `src/fluent.rs:106-110`) and `en` is the fallback
  (`crates/winforge-gui/i18n.toml:7`), so the sweep's own setup call `use_language("en")` <!-- cite: crates/winforge-gui/i18n.toml = fallback_language -->
  returns early and the assertion observes whatever the process left behind. Deleting the clear
  at the end of `select` (`src/i18n.rs:124`) fails the sweep on `en/after-aborted`, and
  `every_size_band_is_rendered_in_both_languages` and
  `the_unit_is_chosen_from_the_rounded_value` fail too; the interface binary still passes,
  because it never calls `select`. Deleting the clear in the `LOADER` initializer
  (`src/i18n.rs:40`) leaves the sweep passing in a whole-binary run, because an earlier test's
  `select` clears the flag before the sweep runs; but the whole interface binary then fails
  deterministically on every run, because all 39 of its tests reach `use_language` only with
  `"en"` (every one reaches `app_with` either directly or through two local helpers that chain
  to it, `small_app` at `tests/interface.rs:86` and `half_way` at `:940`, remeasured 2026-12-07;
  only 11 of the 39 call `app_with` directly, and two of the tests named below as having failed
  reach it only through `half_way`), so after the early return they all skip and `select` is
  never called.
  Observed before the change, on `main` at e241520 with nothing changed in the tree, on 16 CPUs
  and tiny-skia: `cargo test -p winforge-gui --test interface` on the default thread count, 5
  runs, 2 failed. The list that follows is of the distinct assertions seen across the failing
  runs, not one failure per entry, and a run on the default thread count can fail more than one
  test; no per-run breakdown was recorded. The failing test differed from run to run and every
  failure was a `shows(...)` on a message carrying a placeable: `"3 to install, 2 skipped"` at
  `interface.rs:397`, `"Browsers (1)"` at `:156`, `"Already installed, version 3.0.20."` at
  `:242`, and two different lines of
  `a_download_and_an_installation_are_different_states_on_the_progress_screen`. Three runs each
  were also made at `--test-threads=1`, 2, 4, 8, 16 and 32; those samples are too small to
  compare settings and no rate is claimed from them. Three runs can show that a defect exists
  and cannot tell two settings apart. The 2 in 5 is likewise not a rate: the evidence for the
  mechanism is the reading of `select` plus the failure seen when the call was commented out,
  not the count.
  Figures, each with its command and its denominator, none pooled. The old one stands as
  what it was: `cargo test -p winforge-gui` on the default thread count, on wgpu, 40 runs,
  one exit 101. It is a different experiment from the ones below, not a wrong measurement.
  The 200 clean runs of one thread on tiny-skia in the crash item above are the largest
  one-thread sample in this repository. New, measured on 2026-12-05 in the working tree that
  carries the early return, on tiny-skia: `cargo test -p winforge-gui --test interface --
  --test-threads=1`, 20 runs, 20 clean; `cargo test -p winforge-gui --test interface`
  on the default thread count, 20 runs, 20 clean. Both were run with the early return in
  place, so they measure the fixed tree and say nothing about the rate before it.
  What parallelism would buy, measured the same day on tiny-skia, whole package, 20 runs each:
  `cargo test -p winforge-gui -q -- --test-threads=1` mean 11.23 s, 20 clean; `cargo test -p
  winforge-gui -q` on the default thread count mean 9.89 s, 20 clean. About 1.3 s per run, so
  one thread stays and the question is closed: that is too little to trade against a
  process-wide loader. When this was measured the loader's only guard was the convention of one
  test per binary, held by three binaries and already drifted in a fourth; since 2026-12-06 six
  of the seven binaries take a mutex instead (next item), which does not reopen this question,
  because a mutex serialises the tests that switch the language whatever the thread count is.
  One thread now stays for that reason and no longer because the interface binary can race.

- **On 2026-12-06 seven test binaries reached the process-wide language and six of them guarded
  themselves with a mutex; on 2026-12-22 they are twenty and thirteen. The real repair is still
  open.**
  Remeasured on 2026-12-06; the figures of this item counted on 2026-12-05 had drifted. Six of
  the seven call `use_language` directly: `causes.rs`, `engine_causes.rs`, `i18n.rs`,
  `skip_reasons.rs`, `update_after_page.rs` and `update_outcomes.rs`, in
  `crates/winforge-gui/tests/`. The seventh, `interface.rs`, reaches it through
  `support::app_with`, the only place in `tests/support/mod.rs` that calls it.
  `worker.rs` also declares `mod support`, but imports
  `FakeMachine`, `app_id`, `application`, `catalog_of` and `key_of` and not `app_with`, so it
  does not reach the loader. `interface.rs` is nonetheless the safe one after the early return
  of `use_language`: it only ever passes the language already current, so it never switches and
  never reaches `select`. It is the binary the flake was seen in, and it takes no mutex.
  Each of the other six now has a private `static LANGUAGE: Mutex<()>` and a `turn()` helper
  that recovers from a poisoned lock, the pattern `engine_causes.rs` and `i18n.rs` already
  used, and every test that switches the language, in its body or through a helper, takes
  `let _turn = turn();` first. The gate still runs the window's tests on one thread
  (`xtask/src/gate.rs:151-152`); the mutex is insurance for a bare `cargo test`, and changes
  nothing about that.
  What each file still exposes:
  - `engine_causes.rs` holds 34 `#[test]` functions. 25 take `turn()` in their own body and 5
    more take it through `assert_worded`, so 30 are guarded. The 4 that are not read static
    text or match enum variants and never render through the loader:
    `every_english_word_is_one_lowercase_word` (`:321`),
    `every_english_word_is_a_word_of_the_english_messages` (`:339`),
    `the_branch_lists_hold_every_variant_of_every_nested_enum` (`:1147`) and
    `every_english_word_occurs_in_the_english_messages` (`:1451`).
  - `i18n.rs` holds 8 `#[test]` functions. 5 take `LANGUAGE` in their own body, and one of
    them also reaches the loader through `render_every_message`, which is a helper and not a
    test; the 3 that do not (`no_language_lacks_a_key_or_names_other_variables`,
    `every_key_is_translated_into_every_language` and
    `each_supported_language_has_a_file_of_its_own`) never call `use_language` and read Fluent
    files and the language list only.
  - `causes.rs` and `skip_reasons.rs` hold 2 test functions each, not 1. The one that
    switches the language is guarded; the other,
    `every_english_word_occurs_in_the_english_messages` in both, reads the English `.ftl` as
    static text and renders nothing.
  - `update_after_page.rs` holds 1 test function and it is guarded. Its helper
    `app_after_an_update_run` reaches `use_language("en")` through `app_with`, inside the turn.
  - `update_outcomes.rs` holds 2 test functions. The one that switches the language is
    guarded; the other,
    `an_update_whose_application_vanished_counts_as_failed_and_never_as_unverified`, asserts
    `run.failed()` and `run.unverified()` and renders nothing.
  What remains is a convention again, one level down: a test added to any of these files that
  switches the language, or renders text, without taking `turn()` is unguarded, and nothing
  enforces it but review. The mutex is per binary and a binary is a process, so it protects
  no test of another binary, and none needs it to. This is the cheap repair the item named, not the
  real one; the real one is the next item, and this stays open until it is done.

- **The real repair for the language switch is a writer that never publishes a bundle a
  reader can see isolated, not readers that lock every lookup.** Not done, on purpose.
  `crates/winforge-cli/src/locale.rs` (`build_loader`) already does it: it keeps its loader
  private until it is returned, and clears isolation before anybody can see it. That is the
  writer half of the repair: keep the state private until it is published clean. The reader
  half has a precedent too, in `crates/winforge-cli/src/interrupt.rs`: its three statics
  (`STOP_ASKED`, `NOTICE`, `INSTALL`) are private, and their only mutator `arm()` has two
  callers: the shared install function, and the process-wide source the removal command asks.
  No test touches those statics, because the logic worth testing was lifted out of them:
  `register_press(&AtomicBool)` takes the flag as a parameter, so its unit test uses a local
  flag, and the removal verb reaches its signal through a trait the tests implement themselves.
  This paragraph said no test reaches the module at all until 2026-12-07, which the removal's
  own test file made false the same day by implementing that trait: what matters is that nothing
  outside the module can reach the statics, not that nothing names the module. `arm()` also stores `false` into `STOP_ASKED` instead of trusting the
  initial value, so a second run in one process inherits no stale stop. Two precedents in one
  workspace make the process-wide GUI loader the exception to a convention. In the window the
  repair means one indirection: a `RwLock<Arc<FluentLanguageLoader>>`, and a switch that builds
  a fresh loader, selects into it and clears isolation while it is still private, then takes
  the write lock only to move the pointer. It is feasible despite the `fl!` macro, because
  `i18n-embed-fl` parses the loader argument as an expression and emits a method call, so a
  guard-returning wrapper autoderefs. It would touch 322 lookup sites (324 occurrences of
  `fl!(` under `crates/winforge-gui/src/`, minus the 2 in `i18n.rs` that are the macro's own
  arms expanding `i18n_embed_fl::fl!(`, recounted on 2026-12-07 with `grep -rho 'fl!(' crates/winforge-gui/src | wc -l`; it was 278 on 2026-12-05 and
  grew with the wording of the typed failure cause) with an uncontended read lock,
  and rewrite the 3 external `LOADER` call sites, in two files: `tests/i18n.rs:136`,
  `tests/i18n.rs:167` and `tests/engine_causes.rs:1181`. It is owed the day a language control
  ships in the window, and not before, because the product cannot reach either race today: the
  language is chosen once, before iced exists. A language control shipped on 2026-12-21 and does
  not change that: the choice applies the next time the window opens, so the language is still
  chosen once, before iced exists. What is owed is owed the day a language applies at once.

- **The uninstall sweep reports a partial result as a complete one, and the caller it was
  built for is where that becomes dangerous.** `installed_packages` opens three roots, sets
  readable if any one of them opens, collects the other roots' errors into a list and then
  discards that list on the success path. So `Ok` means at least one of three roots was read,
  and nothing downstream can tell that from all three. Read on 2026-12-03 and recorded then as
  deliberate and right for its caller, on the reasoning that a receipt must not fail an
  installation that already happened, with the trap placed in some future use by detection.
  The first half of that is right. The second half is wrong, measured on 2026-12-05 by
  following the value rather than the intention.

  The receipt takes two sweeps, before and after an installation, and `find_registration`
  treats anything present in the second and absent from the first as created by that
  installation. A root that failed to open during the first sweep therefore makes every
  record it held look new, so `diffed` becomes true. `diffed` is what widens the pool the match
  is chosen from, to every record the failed root held. Corrected on 2026-12-07: this paragraph
  used to say that `diffed` also disarms the guard against ambiguity, so that the code returned
  the first of several equally good matches under a comment calling the first as good as any.
  That ceased to be true on 2026-12-05, when the matcher began refusing to choose at all as soon
  as a second candidate shares the best tier, narrowed scan or not. What remains is the widened
  pool, which is still wrong for the same reason: the scan was not narrowed.

  What decides the harm is the registration's uninstall method; its published command is only
  displayed, never run. So the failure is not that the receipt records nothing. It is that a
  user who asks to remove one application can have a different one removed, silently, because
  removal runs an unattended method without asking again: a Windows Installer product code
  goes straight to `msiexec /x <code> /qn /norestart`. Two conditions narrow it and neither is
  rare enough to be comfortable. It needs exactly one record in the widened pool to reach the
  best tier, since two at the same tier now yield no match at all. And it needs a source of
  `Direct`, because a package-manager source builds its method from the source identifier and
  has only its two display fields poisoned, and a feature source is refused a method outright
  since 2026-12-05. Both conditions were written wider here until 2026-12-07: the first said a
  single best match is returned with or without narrowing, which the refusal of 2026-12-05 undid,
  and the second named `WindowsFeature` as a second qualifying source. No total failure is needed: one
  unreadable root out of three is enough and the sweep still answers `Ok`. Counted here on
  2026-12-05 and then corrected the same night, because the first count used the wrong
  population. What reaches this comparison is what `build_package` returns, and it drops every
  record with `SystemComponent` set to 1, which is the item further down this file that had
  already measured the effect and that two later counts did not read. On the population that
  actually reaches the match: 163 registrations in the 64-bit machine root, 150 in the 32-bit
  one and 44 in the user's, 357 in all, against 325, 315, 44 and 684 counted by display name
  alone. So losing the 32-bit root alone makes 150 records look created, not 315. The shape of
  the defect is unchanged and every figure describing its size was about 1.9 times too large.

  A first sweep that fails completely is the same mechanism at its limit. A second sweep that
  fails is the opposite and milder: nothing matches and no record is written, so
  `entry.uninstall` is `None` and the user is later told that no way of removing it was
  recorded. That sentence is honest: it is a passive statement about this program's own
  records, and it does not claim that the application publishes nothing.

  What this leaves open was read again on 2026-12-05 and the earlier note on it was wrong.
  It said the sound condition is that both sweeps covered the same roots. That condition is
  beside the point: the dangerous construct is not a mistrusted difference, it is that when
  nothing looks created the pool becomes the whole machine and a name that merely contains
  another is accepted from it. That happens on a healthy computer with two complete sweeps,
  every time an installer registers nothing or reuses a registration that already existed.
  No registry failure is needed. The match over an unnarrowed pool is now restricted to an
  exact name; the reasoning, and why a coverage flag was rejected, is in `docs/decisions.md`.

  Narrowed again on 2026-12-05, and what is left is named below rather than implied.
  With a partial sweep BEFORE, the entries of the lost root all look created, and a single
  stale one whose name matches used to be accepted with confidence. `find_registration` now
  vetoes a match made by containment alone when the version detection read after the run and
  the candidate's `DisplayVersion` both parse and their first numbers differ. The veto is
  applied after selection and never narrows the candidate list, so it can only turn an
  acceptance into a refusal. Evicting a candidate before selection would have done the
  opposite twice over: a vetoed containment match would have handed the decision to a weaker
  one, and two candidates that the ambiguity guard refuses would have collapsed into a single
  one that it accepts. An exact name is exempt, because the same name at another major version
  is almost always a stale registration of the same product and removing it is correct. The
  single-new-registration fallback is exempt too: it is a different evidence channel rather
  than a weaker one, and it is unmeasured.

  What the veto is worth, measured rather than estimated. Its cost is nil: comparing the first
  number alone wrongly refuses 0 of 24 correct matches here, against 6 of 24 for strict
  equality, and that 0 was read with a proxy rather than the engine's own version reader. Its
  benefit was obtained by enumerating the collisions instead of modelling them as a uniform
  draw: of the 3 containment collisions on this machine where both versions are readable, the
  veto refuses 2, Git against Gitleaks and Git against Logitech G HUB, the second because
  `logitechghub` contains `git` at `lo-git-echghub`. The one it accepts is GitHub CLI against
  Git, both at major 2, and that is the shape of its blind spot rather than bad luck. A name
  that contains another is usually the same vendor, and one vendor's entries share a major by
  construction. Two figures were withdrawn on the way to these three cases. The first put the
  protection at 93 percent, derived from the chance that two entries picked anywhere on the
  machine share a major, and that draw does not happen. The second said 5 of 6, and was
  enumerated over records that carry a display name rather than records that reach the match;
  the three it added were `SystemComponent` entries that `build_package` drops, so they could
  never have been chosen. Three cases on one machine are a demonstration, not a rate.

  Worth seeing while reading that measurement: tier 1 has no minimum name length at all,
  `MIN_PARTIAL_NAME` guards only tier 2. So the catalog's `Git` is a tier-1 substring of
  `logitechghub`, at `lo-git-echghub`, which is a real registration on this machine and one of
  the two the veto refuses.

  So this is a weak guard, kept because it costs nothing and cannot misfire, and it does not
  close this item. Two further limits. The veto sees nothing when either version is missing,
  which was 13 of the 37 exposed matches here. And it runs before the package-manager branch,
  so a winget, Store or chocolatey install also loses `registered_as` and the displayed
  uninstall string when it fires; that is cosmetic, because `remove_with_manager` builds its
  method from the source identifier and not from the registration.

  Narrowed once more the same night, and this is the part that addresses the lost root rather
  than working around it. The loss turned out to be visible in the data after all: every
  `InstalledPackage` records the root it came from, and the three rows of `UNINSTALL_ROOTS`
  carry distinct `scope` and `view` pairs, so a root that contributed nothing to the before
  sweep while contributing something to the after sweep was not read. `find_registration` now
  requires an exact name in that case, through the condition that already required one for a
  pool the installation did not narrow, because it is the same situation. That also covers the
  total failure where `snapshot` turns an unreadable registry into an empty list, which is the
  worst state this item describes. The reasoning, and the three designs refused on the way
  there, are in `docs/decisions.md`.

  **This item stays open.** Two things are left, and the first is the larger. Nothing above
  touches the construct named at the top of this item: the pool becomes the whole machine when
  nothing looks created, which happens with three roots read perfectly, on a repair run, on an
  installer that registers nothing, and on a per-user application detected at machine scope.
  Only an exact name is accepted there, which is a mitigation and not a repair. Second, a loss
  below the level of a whole root leaves a created set small enough to look ordinary, and
  nothing that reasons about roots can see it. That second one was described here as individual
  entries failing to open, and that description was wrong in a way worth correcting: the
  dominant reason a single key will not open is an access control entry denying this user,
  which is deterministic, so it fails in both sweeps alike and the entry never reaches the
  created set at all. Its own items below give the shape that is actually reachable, the signal
  that was refused for it, and the one that should replace it.

  Two holes neither guard touches, named here because nothing else names them. A registration
  created between the two sweeps by somebody else, Windows Update or a vendor's auto-updater or
  a prerequisite the installer itself registers, is a genuine stranger in the created set and no
  veto based on how recent it is can refuse it, because it really was created in that window.
  And the single-new-registration fallback still accepts a lone candidate on no name evidence
  at all, which makes it the branch most worth strengthening once a trustworthy recency signal
  exists.
- **Ten catalog rules already name the exact registration that `find_registration` is left to <!-- figure: registry-rules-under-uninstall = 10 -->
  guess at.** Of the 17 registry detection rules in the shipped catalog, ten point at a key <!-- figure: detection-registry-rules = 17 --> <!-- figure: registry-rules-under-uninstall = 10 -->
  under `SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall`: `proton-vpn.toml` detects
  `...\Uninstall\Proton VPN_is1` and reads its `DisplayVersion`, and `adobe-acrobat-reader`,
  `cutepdf`, `glary-utilities`, `ollama`, `proton-pass`, `remote-desktop-manager`, `steam`,
  `treesize-free` and `windows-firewall-control` do the same. For those ten the receipt is <!-- figure: registry-rules-under-uninstall = 10 -->
  matching a display name by containment while the catalog holds the registration's key
  itself. Matching on the key is certainty rather than a guess, and it needs no new input and
  no new serialised field. Found on 2026-12-05 while measuring the version veto, and
  deliberately not built alongside it: it is a second evidence channel rather than a
  correction to the first, so it belongs in its own change with its own tests. Nothing is
  wrong today, this is an unused certainty.
- **All 17 registry rules do carry a `version_key`, so a missing version there is the <!-- figure: detection-registry-rules = 17 -->
  machine's doing and not the catalog's.** Checked on 2026-12-05 against an earlier reading of
  mine that had counted six rules as publishing no version at all. They all declare one;
  `registry::evaluate` answers `Present { version: None }` when the value is simply absent
  from the key on that computer. So the six were a property of this machine, and the repair
  for any of them is a catalog entry rather than a change to the detector. Written down
  because the wrong reading was about to be used to size how much of the catalog a version
  check could protect.
- **The key enumeration can stop early and say nothing, and this is the reachable shape of a
  loss below root level.** `windows-registry` 0.100.0 builds a `KeyIterator` that captures the
  subkey count and the longest name once, then in `next` returns `None` for any non-zero result
  from `RegEnumKeyExW`, with only a `debug_assert_eq!` separating end-of-keys from a real error.
  A release build compiles that assertion out, so any error ends the iteration silently at that
  index. `read_children` consumes it with a bare `for name in names` and so cannot tell a
  complete root from a truncated one. The loss is a contiguous tail of one root by enumeration
  index, it can be large, and the root still contributes entries to the before sweep, so
  `before_missed_a_root` cannot see it either. Read in the dependency's own source on
  2026-12-05, not inferred.

  Measured the same day, and this is why it is a guard rather than a repair: `RegQueryInfoKey`
  reports 364, 370 and 44 subkeys for the three roots and enumeration yields 364, 370 and 44, so
  nothing is truncated on this machine right now. The longest subkey names are 63, 53 and 69
  characters against a buffer sized once from the initial maximum, which is one plausible way in:
  a longer name created by another process during the sweep returns `ERROR_MORE_DATA`, which is
  not zero.

  **Repaired the same day, at the source rather than around it.** A first attempt compared each
  root's subkey count against the number of names walked and warned on a shortfall, which could
  only ever guess, because a walk and a later count are two operations at two moments. It was
  replaced within hours: the listing now goes through `winsafe::HKEY::RegEnumKeyEx`, whose items
  are `SysResult<String>` and whose `grab` maps every non-success code to `YieldLast(Err(e))`, so
  an error is a value. The loss is reported where it happens. `winsafe` was already a dependency
  of this crate, so nothing was added to the graph.

  It recovers as well as reports. A fresh iterator re-queries the longest subkey name, so the
  whole listing is walked again, at most three times and without waiting, and only a persistent
  error is logged. Names alone are collected before any child is opened, so a retry cannot
  duplicate a package. That matters because the predicted cause, a name longer than a buffer
  sized once at walk start, is exactly the kind of failure a second walk does not repeat.

  Two facts the repair established that are worth keeping. The access mask needs `QUERY_VALUE` as
  well as `ENUMERATE_SUB_KEYS`, because the iterator sizes its buffer with `RegQueryInfoKey`, and
  `ENUMERATE_SUB_KEYS` alone gives `ERROR_ACCESS_DENIED` on a machine root; the real-registry
  test caught that on its first run. And a winsafe walk ends by index exhaustion rather than by an
  error code (`winsafe-0.0.29/src/kernel/privs.rs:196`), so an error item is a real failure, which
  also means a subkey deleted mid-walk shrinks the real count below the frozen one and yields
  `ERROR_NO_MORE_ITEMS` like any other failure. The retry is what makes a concurrent deletion
  harmless, so the error warning can mean a deletion as well as a truncation.

  The error path is now tested without the registry, because the walk and the retry are separated
  into functions taking an iterator and a producer. Against the real registry the collector yields
  as many names as `RegQueryInfoKey` reports for every root, and a 200-character subkey name
  survives whole, which is the buffer path the predicted failure runs through. Every test was
  checked against a mutation.

  **Decided on 2026-12-05: the shortfall comparison is kept.** It is in place with its comment
  and warning corrected: a short walk is no longer evidence of a lost tail, only of a key added
  between the walk and the later count, which is harmless. So it reports nothing anybody needs
  today, and it costs one extra key open per root. The case for removing it was that cost;
  the case against was that removing it deletes `subkey_count` and the three tests that name
  it, and leaves the two tests of the walked count without a purpose. The owner chose to keep
  all of it. One extra key open per root is not a cost worth paying tests for, and a disagreement
  between a walk and a count is the kind of thing that is cheap to keep watching and expensive
  to re-derive once the code that produced it is gone. This is no longer an open arbitration.
- **The window and the command line write a diagnostics file (built 2026-12-07).** Each
  process writes its own file, `<data_local_dir>/logs/<front>-<UTC stamp>-<pid>.log`, with
  front `winforge` or `winforge-gui`. The file is created on the first record that passes the
  level, so a process that logs nothing leaves none. The level is `warn`, or the most verbose
  level named anywhere in `WINFORGE_LOG` (`winforge_engine=debug,warn` gives `debug`). The file
  keeps a record only when its target starts with `winforge` or its level is `error`. At most
  20 files of a front end are kept, the new one included, and only files matching that name
  pattern are ever deleted. Every record is one line written
  with one `write_all`, and any I/O error in the sink is swallowed. The command line keeps its
  error stream, still only when `WINFORGE_LOG` is set. The code is
  `crates/winforge-engine/src/diagnostics.rs`. Still open: the bound is on the number of files
  (20 per front end), not on their size, so a very verbose `WINFORGE_LOG` can make one file
  large; no gesture in the window opens the folder;
  installer logs and receipts have no retention; and an
  elevated copy run under another account writes into that account's profile, which is not
  measured. The `env_logger` dependency was removed on 2026-12-08; the command line's error stream is our own sink.
- **`InstallDate` was proposed as a per-candidate corroboration on 2026-12-05 and refused.**
  Recorded so it is not proposed again. The argument that settles it is not about cost: a
  containment match is only ever attempted over the created set, and when both sweeps are
  complete nothing in that set can be stale, because everything in it genuinely appeared between
  the two sweeps. So such a veto can only fire on a candidate that reached the created set
  through a sweep loss; a root-level loss already removes both containment tiers, so its entire
  remaining reach is the sub-root loss of the item above, which is better detected at its source.

  The measured limits, in case the idea returns in another form. 176 of the 357 exposed
  registrations publish a trimmed, calendar-valid `YYYYMMDD`, so 49 percent. 14 more publish
  `12/5/2024`, which is locale-ambiguous and all from one vendor family, and one publishes
  `2026-01-25`. Discord publishes `20252701`, month 27, so parsing has to mean validating a
  calendar date rather than counting eight digits, or the veto fires on vendor nonsense and
  refuses a correct match. The window would have to be three days rather than two, since a run
  across midnight would otherwise refuse the application's own fresh registration.

  Cost was not the objection and should not be re-raised as one. `jiff` is already a workspace
  dependency and already in the engine, so local time and calendar validation need nothing new.
  And `InstalledPackage` is serialised nowhere: its `Serialize` and `Deserialize` derives are
  unused, the only consumer of `installed_packages` is `snapshot`, and what reaches a file is
  `UninstallRecord`. Adding a field to it is not a format change and does not belong in the
  pre-freeze list below.
- **The signal that should replace it: the uninstall key's own last-write time.** Measured on
  2026-12-05 before any code, because the design rests on a property of Windows rather than of
  this program. Calling `RegQueryInfoKey` on every subkey of the three roots: all **357** exposed
  registrations return a non-zero, plausible last-write time, none was unqueryable with
  `KEY_QUERY_VALUE` and `KEY_ENUMERATE_SUB_KEYS`, and exactly one had been written that day. By
  year: 106 in 2024, 81 in 2025, 170 in 2026. So a rule of the shape "refuse a candidate whose
  key was last written before the before sweep was taken" is never applied to those 357. It is
  applied to `pool`, which is the created set whenever anything looks created
  (`crates/winforge-engine/src/receipts.rs:715`), and over a created set taken from two complete <!-- cite: crates/winforge-engine/src/receipts.rs = let diffed -->
  sweeps it refuses nothing at all, because everything in that set genuinely appeared between the
  sweeps. The figure 356 of 357 described a population the rule never sees. Corrected on
  2026-12-05 after a challenge, and it is the third figure in one night that was computed over
  the wrong population.

  Against the refused date: 357 of 357 rather than 176, minutes rather than a day, a 64-bit
  integer written by the kernel rather than vendor text in three shapes, and no locale surface at
  all. It would be strong enough to guard the single-new-registration fallback, which a
  day-granular date is not. It is **not** strong enough to guard an exact name, and the earlier
  claim here that it was is wrong. When nothing looks created the pool is the whole of `after`
  (`receipts.rs:560`) and only an exact name survives there; a registration chosen from an
  unnarrowed pool is pre-existing by construction, so its key always predates the before sweep
  and a recency test would refuse every one of those matches. That would delete the behaviour
  asserted by `an_exact_name_match_is_still_accepted_when_nothing_looks_created`
  (`receipts.rs:1006`). Any recency rule has to be scoped to candidates from a narrowed pool.

  Two things the measurement showed that any proposal has to carry. The ten oldest keys share one
  identical stamp, `2024-10-18 20:29`, including Office LTSC 2021 and a set of driver packages:
  that is an operating-system install or migration, so last-write is a modification time and must
  never be presented as an install date. And the one key written that day was an auto-updater's,
  which is the concurrent-writer case: an unrelated process touching a stale key makes it look
  recent. The veto's window would be the seconds between the two sweeps rather than a day, so the
  exposure is small, but it is real and unmeasured.

  One constraint on how it can be built. The workspace forbids unsafe code, so borrowing the
  `windows-registry` handle through `as_raw` and `winsafe::HKEY::from_ptr` is not available
  however convenient. The safe route is to open each key through `winsafe` itself, which the
  measurement showed costs nothing noticeable across 357 keys, and `winsafe::HKEY::RegQueryInfoKey`
  then serves both this and the truncation guard above through one call.
- **Both the recency veto and a truncation flag were refused on 2026-12-05, and the repair
  belonged in the enumerator instead, where it was then built.** The decisive finding, read in the
  dependency's own source
  and verified again before this was written: `winsafe::HKEY::RegEnumKeyEx` returns
  `SysResult<impl DoubleEndedIterator<Item = SysResult<String>>>`, and its `grab` maps
  `co::ERROR::SUCCESS` to `Yield(Ok(name))` and every other code to `YieldLast(Err(e))`
  (`winsafe-0.0.29/src/advapi/iterators.rs:49-66`). The error is an item rather than the end of
  the stream. `winsafe` is already a dependency of this crate with `advapi` enabled, so swapping
  `parent.keys()` for that iterator turns the loss from something inferred into something
  reported, and the comparison the guard above performs stops being needed.

  It is also a repair rather than a guard. The predicted way in is `ERROR_MORE_DATA` from a
  subkey name longer than a buffer sized once at walk start, and a fresh iterator re-queries the
  longest name, so a bounded retry of the whole walk recovers the lost tail instead of refusing a
  match because of it. One cost to carry honestly: child values still come from
  `windows_registry::Key`, so each root is opened three times inside the loop over
  `UNINSTALL_ROOTS`, through two libraries (measured 2026-12-06). `registry::open`
  (`crates/winforge-detect/src/windows.rs:142`, the `windows_registry` crate) serves the <!-- cite: crates/winforge-detect/src/windows.rs = match registry::open(hive, UNINSTALL_KEY, bitness) -->
  children's values; `collect_subkey_names` (`windows.rs:236`, opening at `:246`, winsafe) is the
  name walk; and `subkey_count` (`windows.rs:151`, opening at `:322`, winsafe) is the count
  cross-check deliberately kept on 2026-12-05, as the comment at `windows.rs:146-150` records.
  Every line number in this paragraph was three too low until 2026-12-07, and the marker beside
  the first was anchored on the text that had drifted into the cited line rather than on the call
  the sentence names, so the citation guard certified it. The anchor now names the call.
  The third is the one extra key open per root priced elsewhere in this file, so the two
  statements no longer disagree.

  Corrected on 2026-12-06: the previous wording of this paragraph said that forcing an error in
  a test is as hard as forcing a short walk, so the retry branch stays uncovered, and reasoned
  from an uncovered branch. That claimed a hole that was not there. `retry_listing` takes its
  walk as a closure (`windows.rs:269`), and two tests drive it with a predicted error:
  `a_walk_that_fails_once_is_retried_and_the_second_attempt_is_returned` (`windows.rs:670`) and
  `a_walk_that_always_fails_is_attempted_exactly_the_configured_number_of_times`
  (`windows.rs:692`). The item directly above this one already recorded the separation into
  functions taking an iterator and a producer, which is what made that coverage possible.

  Why the recency veto dies. On the containment tiers its reach is exactly the sub-root loss,
  which is the conclusion the `InstallDate` refusal had already reached, so it lands on that
  refusal rather than escaping it. Its one unique win is the fallback below, and that win is
  dominated by a case it cannot see.

  Why a truncation flag dies. It would promote a signal the shipped comment calls unprovable into
  a refusal, its true-positive branch cannot be reached from any test because the roots are
  opened by a free function with no seam, and it does not even cover the worst case: the fallback
  below sits after the tier block, so removing tiers leaves it reachable. One smaller thing it
  got right, worth knowing if the guard above is ever kept: the count is taken after the walk
  (`crates/winforge-detect/src/windows.rs:156`), which maximises the concurrent-writer window; <!-- cite: crates/winforge-detect/src/windows.rs = if let Some(expected) = subkey_count(hive, UNINSTALL_KEY, bitness) -->
  taking it immediately before the walk would shrink that window to one query at no cost.

- **The single-new-registration fallback is the weakest line in the matcher, and its dominant
  failure needs no sweep loss at all.** `receipts.rs:621` accepts a lone created registration on
  zero name evidence, deliberately outside the version veto and deliberately still reachable when
  a root was missed. Nothing requires that registration to be the application's. One path reaches
  it with a genuinely new stranger: a direct install whose installer registers nothing while a
  background updater registers something. The stranger's key is freshly created, so no recency
  rule can see it. Corrected on 2026-12-07: this item said two paths and named a `WindowsFeature`
  source as the first. That path closed on 2026-12-05, when `capture_uninstall` began returning
  no method at all for a feature source before any registration is looked for, so the feature
  case cannot reach the fallback. Since the fresh case needs no sweep loss and the stale case needs an invisible truncation,
  the fallback's expected failure is the one no timestamp touches. The cheap fix is to stop
  accepting zero name evidence, by requiring a shared normalised token or publisher, or by
  restricting the fallback to sources known to create a registration. Unmeasured and worth
  measuring before anything is built: how often a lone unrelated registration appears in a two to
  sixty second window on a machine that is installing software.

  The danger is not a property of feature sources, which is how it was first framed. It is a
  property of an install that registers nothing, and that is reachable from a `Direct` source
  today. The shipped near miss is `catalog/apps/windows-app-sdk21.toml`: a direct source with a
  `static` resolver, so supported and selected since the entry has no winget source, installing a
  runtime that creates no uninstall registration ever. It is spared only by its detection kind,
  `store_app`. Until 2026-12-08 the inventory answered that kind `Unsupported`, so the
  application was never seen as present afterwards and the capture was skipped. It is now read
  from the package API (`crates/winforge-detect/src/windows.rs:127`), so that protection no longer comes from the kind: what spares the entry <!-- cite: crates/winforge-detect/src/windows.rs = DetectionRule::StoreApp { family_name } => self.packages.evaluate(family_name) -->
  today is that its declared name matches no installed package (see the decision of 2026-12-04),
  which is a property of the value and not of the design. Change that entry's detection to a file rule and the
  fallback would adopt whatever single registration happened to appear. A test added on
  2026-12-05, `a_direct_source_adopts_a_lone_new_registration_whatever_its_name`, pins that
  behaviour so it is visible rather than assumed, and its name says it is not an endorsement.

- **The destructive exposure is two applications, not twenty-two, and the earlier figure here was
  loose.** `DEFAULT_SOURCE_ORDER` puts `Winget` before `Direct`
  (`crates/winforge-core/src/source.rs:66`), so declaring a direct source does not mean taking <!-- cite: crates/winforge-core/src/source.rs = DEFAULT_SOURCE_ORDER: [SourceKind; 5] -->
  it. Measured on the shipped catalog on 2026-12-05 and re-counted on 2026-12-06: 209 application files (210 until 2026-12-09, then 208), 21 declare a direct <!-- figure: catalog-applications = 209 --> <!-- figure: direct-sources = 21 -->
  source, and 18 of those also declare winget. Of the three that do not, `windows-app-sdk21`
  detects by `store_app`, which the inventory answered `Unsupported` until 2026-12-08 and now
  reads from the package API (`crates/winforge-detect/src/windows.rs:127`), so the capture does not run only because the declared name <!-- cite: crates/winforge-detect/src/windows.rs = DetectionRule::StoreApp { family_name } => self.packages.evaluate(family_name) -->
  matches no installed package, and
  `fluent-cleaner` points its direct source at a `.zip`, which is refused as an installer
  (`crates/winforge-engine/src/verify.rs:154`), so no install succeeds to be recorded. That <!-- cite: crates/winforge-engine/src/verify.rs = ContentKind::Archive => f.write_str( -->
  leaves `battle-net` alone. For the other 208 a wrong match costs a wrong name in a listing and
  a stranger's command printed for a human to run: dishonest, not destructive.

  Windows Sandbox was named here too, through the `WindowsFeature` arm, and that was wrong.
  `SourceSpec::is_supported` answers false for a feature source
  (`crates/winforge-core/src/source.rs:146`), `Application::is_installable` is <!-- cite: crates/winforge-core/src/source.rs = Self::WindowsFeature { .. } => false -->
  `any(SourceSpec::is_supported)` (`crates/winforge-core/src/app.rs:114`), and `choose_source` <!-- cite: crates/winforge-core/src/app.rs = self.sources.iter().any(SourceSpec::is_supported) -->
  skips with `NoSupportedSource` when that is false
  (`crates/winforge-engine/src/planner.rs:420`). `catalog/apps/windows-sandbox.toml` declares <!-- cite: crates/winforge-engine/src/planner.rs = if !application.is_installable() -->
  exactly one source, the feature one, so no operation is ever built for it, the executor never
  settles one, and no uninstall record can exist to be acted on. Corrected after a challenge on
  2026-12-05. It is the second wrong figure in this one area in a day, and the reason is worth
  more than the figure: this one was not measured with a command, it was accepted from a report
  because it fitted. The figures in this entry that did hold, the catalog total, 21, 18 and 3,
  were each read out of the catalog by a command and re-read.

- **Closed on 2026-12-22: on an unattended run the removal listing was a log line, not a gate.** With
  `--yes`, a removal that rests on a registration nobody saw appear during the installation is now
  handed back with the reason and what to do: run the command without `--yes`, which names the
  Windows entry and asks. The listing (`crates/winforge-cli/src/receipts.rs:361`) and the removal <!-- cite: crates/winforge-cli/src/receipts.rs = self.say_uninstall_list(&entries, !args.yes) -->
  are decided by one function (`crates/winforge-engine/src/removal.rs:111`), so the listing no <!-- cite: crates/winforge-engine/src/removal.rs = pub fn assess_removal -->
  longer promises what the next step refuses. The reasons are in `docs/decisions.md`, entry of
  2026-12-22 on what a removal may run. What follows is the item as it stood. The command printed the
  entries before the prompt and also on a `--yes` run, and skipped the prompt entirely when `--yes`
  was passed. So for exactly the
  runs where a wrong match is destructive, nothing stopped it. The mitigation recorded elsewhere, that
  the user is shown which registration will be acted on, held for an interactive run only. What this
  argued for was recording how strong the evidence for a recorded method was and refusing to run it
  unattended on weak evidence.

- **`DetectionRule::is_supported()` listed its supported kinds instead of matching them all.**
  It was a `matches!` naming `Registry` and `File`, so a rule kind added later would have
  answered "unsupported" while `obstacle()` answered `None`, breaking the documented invariant
  that the two agree. Verified 2026-12-03: nothing outside test code calls it, so nothing was
  wrong then. Repaired on 2026-12-07, with two corrections to this item. It said "a sixth rule
  kind", and the enum already has six variants counting `Unknown`, so the kind at issue is a
  seventh. And the fix this item proposed, defining the function as `self.obstacle().is_none()`,
  was refused: a test in `detection.rs` asserts that those two expressions agree, and
  delegating one to the other would have turned that assertion into a tautology that can never
  fail. `is_supported` is now its own exhaustive match instead, so the two stay independently
  derived, the assertion keeps its meaning, and a seventh kind fails to compile in both places.
  One of its test callers lives outside the function's own module, in the core format fixtures,
  which the earlier wording did not allow for. One consequence to keep in mind when that test
  is next read: its own expected-support table is now written the same way as the function, so
  the line comparing the two compares two copies of one list and proves little, and the line
  asserting that `is_supported` and `obstacle` agree is the one carrying the invariant.
- **The command line's test inventory labelled every unimplemented rule "command", and this
  item described code that had already been repaired the day before.** Its `evaluate` had a
  catch-all arm returning that obstacle
  for anything that was not a registry or file rule, read on 2026-12-03. Repaired on 2026-12-06
  by the commit that made three test doubles stop lying by omission: the double now lists the
  remaining kinds one by one, with a comment saying a new rule kind must fail to compile there
  until somebody decides what the double answers for it. That commit rewrote 54 lines of this
  file and left this item untouched, which is the sweep-every-sentence rule of 2026-12-05
  applied to items rather than to figures. Found on 2026-12-07 while looking for the catch-all
  the item described. The shipped detector in `winforge-detect` was never affected: it is
  exhaustive over all six rule kinds.
- **Seven predicates answered a question about an enum by naming a few variants and letting a
  catch-all absorb the rest. They are exhaustive now.** Measured on 2026-12-07 over the 86
  files of `crates/*/src` and `xtask/src`, before the repair: 49 `_ =>` arms and 89 `matches!`
  occurrences, of which the ones over this project's own enums were read against the enum's
  definition, and ten would have
  told a variant added later something wrong rather than something conservative. Seven were
  repaired the same day, each preserving every answer that exists today, variant by variant:
  `is_success`, `is_failure` and `restart_pending` over the twelve operation outcomes,
  `plan_may_continue` over the nine exit classes, `is_supported` over the six rule kinds, the
  installer extension over the five content kinds, and the version cells of the update table
  over the eight update outcomes. The worst was `is_success`: the executor writes
  `!is_success()` into the resume state, so a new success-shaped outcome would have been
  re-queued and the install run a second time after the restart, which is what the comment
  above it already warned against. Proved by mutation: a variant added to each of the five
  enums makes the workspace refuse to compile at each repaired site, except one: the update
  table lives in the command line and its enum in the engine, where `into_offer_or_gap` already
  matches that enum exhaustively, so the engine fails first and cargo never reaches the command
  line. That site is proved from the other side instead: dropping one variant from its new match
  makes the compiler refuse the match as incomplete, in that file.
  Three of the ten were left alone on purpose, and two of them were closed on 2026-12-07
  once the question they waited on was answered. A fourth site, `manual_removal_command`, was
  never one of the ten, because it looked live and is not; it was closed the same day and is
  described below for that reason. The removal classifier in the engine is the one of the three
  that stays: it absorbs the remaining exit classes into a failure, and its comment
  argues that policy rather than defaulting into it, since a removal that did not succeed is a
  failure whatever the class.
  The two that were closed were answered together, which is what they needed. `is_unattended` and the
  listing that decides whether to name the registration before an unattended removal defaulted
  in opposite directions for the same new variant, so neither could be settled alone; both are
  now exhaustive matches with no catch-all, and a method variant added later makes the
  workspace refuse to compile at each of them instead of being silently classified. The
  listing's two early guards were folded into the same match, so one place decides. The
  behaviour of every variant that exists today is unchanged: this removed the wildcards and
  nothing else.
  `manual_removal_command` in the command line was the fourth site, and it too lost its
  catch-all on 2026-12-07. The reasoning that had kept it stands as a description of why it was
  safe rather than of why it was left: its only caller keeps exactly the entries `is_removable`
  rejects, which are the ones whose method cannot run unattended, so a package-manager entry
  never reaches it, and the only method that reached the catch-all was
  `None`, which `uninstall_method` chooses only when no uninstall string of any kind was found,
  so the clone it returned was always empty. A receipt pairing that method with a non-empty
  string would print it, and this program never writes one.
- **Closed on 2026-12-22: an update could be taken for the application that was installed.** The
  sweep dropped a record with `SystemComponent` set to 1, which was 327 of the 684 named records
  here, but read neither `ParentKeyName` nor `ReleaseType`, by which a record says that it is an
  update of something else. This item asked for them so that a list would match what a person sees;
  the consequence that mattered is another one. The sweep is read before and after an installation
  to find the registration that belongs to the application, and a registration that appears alone is
  taken for it: an update of Windows that landed at that moment could be recorded as the
  application, with the command that removes it. A record with a `ParentKeyName`, or with a
  `ReleaseType` of "Security Update", "Update Rollup", "Hotfix" or "Update", is now left out. No
  documentation of Windows was found for either value, so the rule rests on what the record says of
  itself and not on what Windows shows. Measured again on 2026-12-22: of the 686 named records here
  one carries either value, and it is an update. What stays: an unrelated program that registers
  itself alone at the same moment is still taken for the application.
- **Closed on 2026-12-22: the applications page did not have the room it needs in the smallest
  window from 130 % of zoom.** Seen in the real window at 760 by 520: the list of places and the
  categories kept their widths, the list of applications got what was left, and its names were cut.
  This item counted widths only. Measured on the drawn page, the height failed first: at 140 % the
  list was 12 pixels tall, and from 150 % it had none. Under 700 by 480 logical pixels the page now
  takes another form, in which everything but the search and the footer scrolls together. At 200 %
  in that window a name has 161 pixels and the list 117, where 200 of the 208 applications measured
  in French are whole. The reasoning, the measurements and the limits are in `docs/decisions.md`,
  entry of 2026-12-22 on the narrow page.
- **At the largest zooms the narrow page opens on the profiles, and no application shows before
  scrolling.** In the smallest window at 200 %, 333 pixels of profiles and of the category
  button come before the first row in English and 375 in French, and the list shows 117 at a
  time. Typing in the search goes straight to the results. Folding the profiles too was refused
  on 2026-12-22, because a profile changed by hand, or ticks made with no profile, would need
  sentences and states of their own. Worth another look only if somebody works at that zoom.

- **A chocolatey install of `autoruns` is detected by neither candidate.** The entry
  declares a chocolatey source, and the two file candidates name the manual Sysinternals
  layout and the winget portable directory. Chocolatey's own layout for this package has
  not been measured, so no third candidate was guessed. Stated unverified on 2026-12-03.
- **Detection reads the running user's hive, which elevation can change.** The per-user
  uninstall root is `HKEY_CURRENT_USER`, so if the process is relaunched elevated under a
  different administrator account, per-user records belong to that account and a per-user
  install reads as absent. Reasoned from the code on 2026-12-03 and not measured; which
  elevation path the command line actually takes was not established.
- **A run resumed after a restart loses its resume identity across the elevation handoff.**
  `ask_for_elevation` writes only the selection, so the elevated copy builds in catalog order,
  never marks the resume taken up, and the next unelevated launch offers it again. Since
  2026-12-22 the person can set it aside ("Do not offer this again", `winforge resume --forget`),
  which repairs the consequence and not the cause. Existed
  before the elevated copy started the run by itself; found while building that, 2026-12-07.
  The visible consequence now: the resumed plan is built in saved order but the elevated copy
  rebuilds in catalog order, so when the two differ the digest differs and the elevated copy
  shows "the plan changed" although nobody changed anything.
- **The elevated copy starts the run while its own detection pass may still be running.** The
  Applications page can then show presence read before the installs. Found while building the
  automatic start, 2026-12-07.

- **Three rules are blind to a per-user install, and the hive is the wrong tool for them.**
  `mozilla-firefox`, `thunderbird` and `vlc` name a vendor path, which the same vendors also
  write under `HKEY_CURRENT_USER` for settings and which can survive an uninstall, so
  searching both scopes would risk answering "installed" from leftover configuration. The
  per-user blindness is real all the same: Firefox and VLC both support a per-user install.
  Since 2026-12-08 `vlc` is a file rule on `vlc.exe` under Program Files, still blind to a per-user
  install; the other two still read the registry.
  The fix is a file candidate beside the registry rule, the way `autoruns`, `onedrive`,
  `proton-drive` and `signal-desktop` were repaired. Not done on 2026-12-03 because all
  three are installed per-machine here, so the per-user layout could not be measured, and
  guessing a path would claim knowledge this project does not have.
- **A per-user install reads as absent when the process was elevated with another account's
  credentials.** `HKEY_CURRENT_USER` is the calling token's hive. An administrator with a
  filtered token who accepts the consent prompt stays the same user, so the ordinary case is
  safe; a standard user who elevates by entering an administrator's credentials gets that
  administrator's hive. The engine documents that it never changes the identity a process
  runs under and that relaunching elevated is the caller's decision. Reasoned from
  `elevation.rs` and the GUI's `ShellExecuteEx` relaunch on 2026-12-03, not measured.
  `proton-pass` has read the user hive since before that date, so this is not new, but it
  now reaches the nine rules that search both scopes. <!-- figure: registry-rules-both-scopes = 9 -->
- **The registry reader and the file reader disagree about which version wins, on purpose.**
  A registry rule reports the first hive that holds the key, machine before user, because the
  machine install is the one every user sees. The wildcard file branch reports the greatest
  version among its candidates. Both choices are defensible and they are not the same choice,
  so a reader who knows one will guess wrong about the other. Written down on 2026-12-03
  rather than reconciled, because reconciling them would change answers for no measured
  reason.

- **An update verdict can only be as honest as the entries it reads, and four are known in advance
  not to answer.** The verdict itself was built on 2026-12-04 and compares two of this program's
  own readings with `Version::is_newer_than`, which is sound: both sides are the same rule on the
  same machine, so it does not compare our scheme with winget's. What no verdict can repair is the
  entry underneath it. `sysinternals` detects Process Explorer while its winget source is the
  whole Suite, so any other tool in the Suite moving leaves the read version identical and the run
  reports that nothing moved. `office365` is updated by a background service, so an update through
  winget is not how it moves. `directx` is effectively frozen. And the 1 entry whose <!-- figure: detection-unimplemented-entries = 1 -->
  detection kind is unimplemented, `openai-codex` (a command rule), carries a winget source and
  never answers `Present` at all, so it is refused at the plan rather than mis-verdicted, which
  is the right failure but still a hole in the catalog. That was 11 of 15 until 2026-12-08, when
  Store packages began to be read from the package API: the Store entries (17 that day, 18 since
  2026-12-09) are no longer unimplemented, though an unelevated run can still answer
  "cannot tell" for one whose package is
  not registered for the user, which is the same refusal decided per run instead of per entry.
  Before that it was 27 of 32 before 2026-12-04, when 15 command rules became file and
  registry rules and then the 2 Windows feature rules did too. Each of these needs its own
  entry-level answer, not a
  change to the verdict.
- **The Store package entries were blocked by a dependency, and the dependency is now taken.**
  Measured 2026-12-04, resolved 2026-12-08 (decision record of that date). The only authority
  is the package API, which this workspace cannot call without either unsafe code, which it
  forbids, or a dependency. The dependency is `windows` 0.58.0, the version `wgpu-hal` already
  compiles for the GUI, so the lock gains no package. Its real cost: built alone, the CLI
  compiles 8 crates of that family it did not before, and the release `winforge.exe` grew from
  7,273,984 to 7,306,240 bytes (+32,256, measured against the build of the previous main, not
  of the current one). Store detection answers present, absent or "cannot tell" from the user
  and provisioned package lists, read afresh on every evaluation. What it leaves open: the
  provisioned list needs elevation (measured unelevated: access denied, not an empty list; the
  elevated case is measured with the packages installed only (2026-12-09)), so an unelevated run answers
  "cannot tell" for a package that is not registered for the user, and the detection of
  `bitwarden`, `notion` and `slack` was measured on the probe machine on 2026-12-09 (see decisions.md). The registry
  routes measured wrong on 2026-12-04 (322 keys, 172 matching no installed package) are still
  wrong and are recorded in the decision of that date so they are not tried again.
  For the 2 Windows optional features there turned out to be no obstacle at all. The claim first
  written here, that the feature's own state cannot be read without elevation, was wrong: it was
  drawn from one API failing rather than from the platform, and the CIM class that answers the
  same question needs no elevation. The machine already held the negative case too, in two
  features that are disabled on it. Both entries now detect by file, and the reasoning is in the
  decision record. What that leaves is one real question, which is whether to spend a dependency
  to read a feature's state directly instead of through a file that tracks it.
- **Measuring those entries found four declared values that could never have matched, and they
  are corrected.** The field holding a Store rule's target is named for a package family name but
  must hold a package name, a point the legacy importer already records and the field's own
  documentation contradicted until 2026-12-04. Under that rule `cuesplitter`,
  `whatsapp-desktop` and `wifi-analyzer` each omitted the publisher-ID prefix that is part of
  the package name, and `microsoft-teams` carried the publisher hash that makes a name a family
  name instead. All four are now the measured name, which is right whether the detector compares
  strictly or strips a trailing hash first. Two more are measured and unresolved rather than
  corrected: `windows-app-sdk21` names a package that does not exist, the installed runtime being
  the major-version package carrying six side-by-side versions with no field in the rule to
  choose one, and `nanazip` carries a publisher segment with a repeating fragment that has been
  there since the first commit and cannot be measured because the package is not installed here.
  These were found only because the rule kind's refusal was being justified, which is the case
  for keeping a refusal legible rather than silent.
- **The settle window's bound is an assurance and not a measurement.** the settle
  timeout is 10 s because nothing in the repository says how long after winget returns the new
  version is written: the 21.5 s measured elsewhere is the listing call and has nothing to do
  with it. The window polls only when winget reported a plain success and the before reading is
  comparable, so it cannot add its bound to every operation of a run, but the number itself is
  chosen rather than observed. One real update yields the sample, and until it does the constant
  says so in its own doc comment.
- **An interrupted update run cannot be picked up, and says so rather than pretending.** Carried
  out on 2026-12-04: both readers of a saved run, the command line and the window, refuse a
  saved update state, name what remains and say how to update it, and neither consumes the state by
  itself. That closes the defect where the program did worse than refuse, rebuilding an empty plan,
  announcing that nothing was left and marking the state taken up. Since 2026-12-22 the person can
  set the state aside: the banner and `winforge resume --forget` end an offer that used to come back
  at every launch, and let an older saved installation behind it be offered again. What is left is
  the feature: resuming an update run needs the planner to branch on the kind, winget to be asked
  again for the offers of what remains, a rule for what a failed re-check means, and the window's
  own resume path. Deliberately deferred, because the refusal is honest and the feature is not
  needed to make an update run correct.

- **A pinned package can never appear in an update plan, and the gap is in the listing rather
  than in the run.** Measured 2026-12-04: `winget pin list` reports no pin on this machine, so
  no catalog entry is affected today, and `winget upgrade --help` on v1.29.380 says
  `--include-pinned` upgrades packages "even if they have a non-blocking pin", so a blocking
  pin yields only to `winget pin remove` and no flag at all. The listing this program runs does
  not pass `--include-pinned` either, so a pinned package never reaches the table, never becomes
  an operation, and the per-package "it is pinned" exit code is reachable only if a pin appears
  between the check and the run. Refusing `--include-pinned` on the run is deliberate, because a
  pin is the user's own act and silently overriding it would be wrong. What is missing is the
  other half: the honest place to tell somebody their package is pinned is the **plan**, which
  needs `--include-pinned` on the listing and a reason of its own. Until then a pin, if one
  appears, falls into a plain failure carrying winget's exit code. The exit code for a pin is
  also the one constant here that cannot be measured without creating a pin, which would change
  the machine, so it is deliberately not named in the code.
- **Closed on 2026-12-07: the receipt format number could not say "readable but older", and
  new outcomes are only compatible one way.** Closed by `MIN_RECEIPT_FORMAT` in
  `crates/winforge-core/src/receipt.rs`: the reader now refuses a number outside
  `MIN_RECEIPT_FORMAT..=RECEIPT_FORMAT`, and the minimum is 2 because no receipt in format 1
  exists anywhere (measured on 2026-12-07: the receipts folder was never created on the
  development machine, and the repository has no remote, no tag and no release). The text below
  is kept as the record of why, and describes the code as it stood on 2026-12-06.
  `RECEIPT_FORMAT` was checked with `!=`, so raising it to 3 would make
  every receipt already on disk read as "not a receipt", which is the exact failure the number
  was added to prevent. It therefore stays at 2 while the update outcomes are added, and the
  asymmetry is written down rather than papered over: a new field such as the operation kind,
  carrying `#[serde(default)]`, is safe in both directions, while a new `OperationOutcome`
  variant is safe only forwards. An older build reading a receipt that holds one passes the
  format check and then fails to parse, and the person is told their history is unreadable. The
  repair is a format field that expresses a minimum rather than an equality, and it is worth
  doing before the first release that people upgrade across.
- **The format refusal names one number where the new constant creates two.**
  `EngineError::ReceiptFormat` is worded "{path} was written in receipt format {found}, and this
  build reads {expected}", and `expected` carries `RECEIPT_FORMAT` alone. That is accurate only
  while `MIN_RECEIPT_FORMAT` equals `RECEIPT_FORMAT`, which is the state of 2026-12-07 and the
  one state the constant exists to leave. The day the minimum drops below the maximum, the
  message will claim this build reads a single number when it reads a range, and the sentence
  elsewhere on this list about a refusal naming "both numbers" will mean the found number and
  the maximum rather than the bounds. The repair is to carry both bounds into the message, and
  it belongs with the first change that raises `RECEIPT_FORMAT`, because that is the change
  that makes the wording wrong rather than merely narrow.
- **A top-level JSON array is now refused as a format rather than as "not a receipt", for one
  array in three.** serde reads a struct from a sequence positionally, so the one-field probe
  that reads the format number on its own accepts an array of one number. Measured on
  2026-12-07 outside the repository, with the same serde and serde_json and a stand-in carrying
  the receipt's five fields: `[1]` is reported as "was written in receipt format 1, and this
  build reads 2", where the single-parse reader said "invalid length 1, expected struct Receipt
  with 5 elements"; `[2]` passes the probe's range check and then fails the body parse, so it
  keeps the old message; `[]` keeps it too, with the element count now 1 rather than 5; and
  `[1,2,3,4,5]` degrades from "invalid type: integer `2`, expected a string" to "trailing
  characters". Only a hand-written or truncated file reaches any of these and no message is
  wrong about the file being unreadable, so this is written down rather than repaired. The
  repair is for the probe to refuse a sequence, which costs a hand-written `Deserialize` for a
  single field, and it is worth doing only if a person is ever seen to hit it.
- **Closed on 2026-12-07: a run stopped by a started restart or by Ctrl+C exited 0 while
  applications remained and a resume state waited.** There is an eighth exit code,
  `Exit::Unfinished`, code 7, meaning the run did not attempt everything it was asked to.
  `run_exit` reads the run's end as well as its receipt, which is the repair this item asked
  for, and the order is failure, then unfinished, then manual step, then success: a failure
  must never be masked, and an unfinished run is more informative than a manual step, because
  carrying on presents that manual step again. The same rule reaches the removal verb, so the
  two no longer disagree, and the second Ctrl+C leaves by this code rather than by the failure
  code.
  **The test is "work was left behind", not "a resume state exists".** Those differ in one
  reachable case, and the first draft of this repair had it wrong in both the receipt and the
  exit code: a plan whose last operation starts a restart leaves a state whose remaining list
  is empty, so every operation ran and succeeded, and the run would have reported itself
  unfinished with nothing left to pick up. The executor had already said so in a comment above
  the line that was changed, that a plan whose last operation has just finished is complete and
  not stopped, and neither the brief nor the implementer read it. Two tests pin the distinction
  now, one for a restart mid-plan and one for a restart at the end. Caught by review before the
  exit code shipped and after the receipt's half had been committed, which is why the repair
  spans two commits.
  The text below is kept as the record of why, and describes the code as it stood on
  2026-12-06. The exit code was read from the receipt alone, and a receipt of the
  applications that were done holds no failure, so a script sees success for a run that did not
  finish. The command line does print that the run stopped and that the state was saved, so
  nothing is hidden from a person, but a script cannot tell the two apart. Inherited from the
  install path, not introduced by the update work: both verbs end through the same function.
  The repair is for the exit code to consider the run's end as well as its receipt, which is a
  decision about what a stopped run is, so it is written down here rather than made in passing.
- **Closed on 2026-12-07: `Receipt::format` had a serde default of the current constant, so a
  receipt file with no `format` field at all read as the current format rather than as
  unknown.** Closed by removing the default: a receipt with no `format` is refused and the
  message names the field. The text below is kept as the record of why, and describes the code
  as it stood on 2026-12-06. The default was
  added so that a hand-written receipt would load, and it means the one check that exists to
  refuse a receipt of another format cannot refuse a file that never said which format it is.
  A file that omits the field is not known to be of this format, and reading it as such is the
  program stating a conclusion it did not reach. The repair is to give the field no default and
  to say plainly that the file does not declare a format.
- **Closed on 2026-12-08: the window had no update path, so its plan, progress and state
  vocabulary was still written for an installation only.** The window now has a fifth place,
  "Updates", and its plan, progress, state, log and banner texts are chosen by the kind of plan,
  in both languages, by an exhaustive match, so that a state added later has to choose its words
  for an update. The keys the earlier list named were swept: `plan-summary`, `plan-nothing`,
  `plan-word-install`, `plan-op-per-user`, `progress-stages-note`, `progress-cancel`,
  `progress-stopping`, `state-installing`, `state-installing-note`, `state-checking`,
  `state-not-attempted` and `state-downloaded`, and with them the eight the list had missed:
  `plan-install`, `plan-building`, `state-retrying`, `state-checking-note`, `log-installing`,
  `log-retrying`, `log-checking` and `log-ended-restart`. The same sweep also reached
  `progress-heading`, `progress-stopping-left`, the three sentences of a run that did not get
  through its plan and the four banners that say what did not happen. The guard grew as the item
  asked: `tests/update_after_page.rs` draws the plan page, the progress page with its log open
  and the afterwards page of a run that was cancelled, restarted or aborted, in both languages,
  against the installation words and the stem every one of them starts with. Left as it was: the
  sentence of a failed operation that names its class (`failure-class-error` says "The installer
  reported an error"), which `outcome_detail` words without knowing the kind of the run.

- **The engine starts `winget` by a name the unelevated user can redirect, inside the elevated
  process.** Measured 2026-12-04, and found while refusing detection by command rather than by
  looking for it. The winget driver passes the bare name `winget.exe`, which the runner resolves
  on PATH. On this machine that resolves to `%LOCALAPPDATA%\Microsoft\WindowsApps\winget.exe`, a
  zero-length app execution link in the user's own profile, and `icacls` on that directory reports
  the interactive user with full control. The same holds for
  `%LOCALAPPDATA%\Microsoft\WinGet\Links`. Detection and the drivers run in the elevated process
  whenever a plan needs elevation, so the elevated run starts a program whose path is chosen
  through a PATH whose user half is a single value in `HKEY_CURRENT_USER`, needing no elevation to
  change. Not exploitability measured end to end: what is measured is the resolution, the zero
  length and the directory's permissions. The repair first written here, to resolve the tool once
  to an absolute path, was measured on 2026-12-04 and is not available for free, so it is an open
  arbitration rather than a task. What was measured: the real executable is `C:\Program
  Files\WindowsApps\Microsoft.DesktopAppInstaller_<version>_x64__8wekyb3d8bbwe\winget.exe`, it
  runs correctly when invoked directly by that absolute path, and its own directory can be listed
  by an unelevated process. Finding that path is the problem. Enumerating the parent directory
  fails without elevation. The path is in the registry, but only under `HKEY_CURRENT_USER`, which
  the unelevated user owns, so reading it there trusts the same attacker as trusting PATH. There
  is no `App Paths` entry. Resolving the app execution link to its target needs a Windows API
  call, and this workspace forbids unsafe code, so it needs a dependency. What is achievable in
  safe code today is narrower and worth stating as its own option: check the shape of what PATH
  handed over, since the OS alias is a zero-length reparse point in a known directory while a
  planted executable is a real file, so a substitution can be refused without the real path ever
  being resolved. The options and their costs are in the working notes; the choice is the owner's
  because one option spends a dependency and the other accepts a partial mitigation. Written down
  here because the decision of 2026-12-04 that refused detection by command rests on this
  distinction, and it would be dishonest to refuse 16 new names while leaving this one unrecorded.
- **Closed on 2026-12-22: an uninstall command string taken from the registry was executed as a
  program, whatever it named.** The program must now be the full path of an `.exe` on a drive, or
  `msiexec`, which is always taken from the system directory. In an elevated process, the command must
  be published under `HKEY_LOCAL_MACHINE` at that moment, and its program must be under Program Files
  or in the package cache of ProgramData. What is left is below. As it stood: the receipt
  code split a `QuietUninstallString` and ran the program it named, and for a per-user record
  that string lives in the user's own hive. Same class as the entry above, also found on
  2026-12-04, also not exploitability measured end to end.
- **Closed on 2026-12-22: an elevated removal through winget rested on what winget matched.** Measured on
  a virtual machine the same day: with winget 1.11.510, the version Windows 11 25H2 ships, an elevated
  `winget uninstall --id` with no scope matched an entry of `HKEY_CURRENT_USER` written by a limited
  process and ran its command with administrator permission. An elevated removal now passes
  `--scope machine`, whatever the receipt says. The table, the reason and what it costs are in
  `docs/decisions.md`. The way `winget.exe` itself is found, above, stays open, and so do the four items
  below, all found by that work.
- **An elevated installation or update through winget may have the same hole.** Neither is given a scope that
  limits what winget matches among the installed packages, and `winget install` turns into an update when it
  matches one. Read in winget's source and not reproduced: winget may then run the uninstall command of the
  entry it matched. A recent winget refuses most of these cases, the version Windows 11 25H2 ships does not.
  To measure in a virtual machine before anything is changed: on `upgrade` the scope decides which installed
  package is matched, so it could also hide updates.
- **winget runs what `HKEY_LOCAL_MACHINE` publishes without looking at where the program is.** The rule on
  Program Files applies to a quiet command that this program runs, not to one that winget runs. Measured
  on 2026-12-22: an application installed for the computer over a copy installed for the account can stay
  registered for the computer with its program in a folder that the account can write.
- **An MSIX package that winget installed for the whole computer cannot be fully removed through winget.**
  Measured on 2026-12-22, elevated, with `--scope machine`: 1.11.510 answers 0x8A150113 and 1.30.320
  answers 0x80070005 (access denied), and nothing is removed. Without the option, on 1.30.320, it leaves
  the account that asks and stays provisioned, so a new account gets it again. The latest manifests of 13
  catalog entries hold such an installer, `powershell7`, `slack` and `windows-terminal` among them (12 more
  entries could not be read that day). Windows Settings was not measured.
- **Three entries give winget a Store identifier and are asked for at machine scope.** `cuesplitter`,
  `quick-assist` and `whatsapp-desktop` have a Store identifier in their winget source, so an elevated run
  installs them with `--scope machine`. Measured on 2026-12-22 for CUE Splitter with `--source msstore`:
  1.11.510 refuses (0x8A150113) and 1.30.320 fails (0x80246010), while the same command without the scope
  installs it. Their Store source passes no scope and would work. Not measured through this program.
- **Closed on 2026-12-22 for Windows Installer packages: an application that was updated could no
  longer be removed by its receipt.** Such a package takes a new product code with a major version, so
  the registration the receipt names is gone. The installation now records the code that the versions
  of one product share, and `winforge uninstall` offers the one other product that has it, by name and
  version, to somebody who has to agree. Whoever made the update does not matter, so an application
  that updates itself is covered too. It is refused as before with `--yes`, for a receipt written
  before that day, and when the family holds more than one product. An update still writes no removal
  method. The way first planned here, an update that records which registration replaced which, was
  drawn up and dropped: see `docs/decisions.md`.
- **A bundle that was updated is still not removable by its receipt.** A bundle (one .exe that installs
  several packages) takes a new key with each version, and publishes the code its versions share in
  that key (`BundleUpgradeCode`). It is left out because Windows keeps no list of the members of such a
  family, so a missed or hidden one could not be counted, and because the one entry of the catalog
  known to need it, `dotnet-sdk`, has not been measured: whether its code stays the same from one
  version to the next takes a virtual machine to see. Of the 49 bundles on the development machine on
  2026-12-22, 48 publish one code and 1 publishes two.
- **A file rule answers absent for a toolchain manager, and the engine then installs a second
  copy.** `git` and `nodejs` became file rules on 2026-12-04 naming the vendors' standard paths,
  which is what the refused command rule would have read anyway. What a command rule was supposed
  to cover, and does not, is a binary placed somewhere else by nvm, fnm, Scoop, Volta or a
  portable unzip. nvm for Windows is reached today by accident rather than by design, since it
  replaces the standard nodejs directory with a symlink and the candidate check follows symlinks;
  the others are not reached at all. Candidates for them are not written because none of those
  managers is installed on the development machine, and a candidate written without a measurement
  is the hypothesis this project has already had to correct nineteen times. Named here so that the
  sweep starts from a list: nvm, fnm, Scoop, Volta, and a portable unzip for both entries.

- **The catalog's detection rules have never been swept, entry by entry, against real
  installations.** On
  2026-12-04, `winforge install 7-zip` was run for the first time on a machine where 7-Zip was
  not already present. winget installed it and exited 0, the files landed, and winforge reported
  that the application was not found afterwards and counted the run as failed. The rule looked
  for the uninstall key the 7-Zip **.exe** installer creates, and that install had left the
  Windows Installer product registration instead. A third run on the same image, after a revert,
  left the `.exe` key and was detected correctly, so the rule was right some of the time, which is
  how it survived. Which installer winget picks is not something this project knows. The entry is
  the flagship of the catalog, and nothing caught this because every test stubs the detector. The
  entry is fixed; the others were in the same position, and only some have been measured since,
  among them those named in the entries of 2026-12-08 and 2026-12-09 of `docs/decisions.md`.
  17 of the 209 rules detect by <!-- figure: detection-registry-rules = 17 -->
  registry, and that is where the same class hides. Of the rest, 173 detect by a file path, which
  is wrong in a more visible way when it is wrong, 18 by a Store package, and 1 names a kind this
  program cannot evaluate at all, so it is never checked against anything. Corrected on 2026-12-07: the
  sentence used to divide the catalog in two and call every non-registry rule a file rule, which
  was never true at any catalog size. What is needed is a sweep that installs an entry
  on a clean machine and asks the shipped detector, one entry at a time. That is the only check
  that would have caught this one.
- **A machine whose winget is registered but unusable is never offered the bootstrap.** The probe
  fails closed on purpose: only a clean "program not found" from the spawn counts as absent, so a
  timeout or a non-zero exit means present. That decision predates the bootstrap and its reason is
  good, since a winget that exits 1 spuriously under concurrency must not trigger a 328 MB
  download. The consequence the decision did not have to consider before is that the bootstrap,
  whose whole purpose is to repair a machine that cannot install anything, is withheld from a
  machine whose winget is present but broken. The specific case to look at is the app execution
  alias: `winget.exe` exists under the user's `WindowsApps` folder as a stub even when the package
  is not registered for that user, so spawning it may well fail with something other than "not
  found". **This is reasoned, not measured.** It was not measured because the state could not be
  recreated: once the probe VM has been online a few minutes, App Installer is a system app that
  `Remove-AppxPackage` refuses to remove.
- **A registry rule cannot name an alternative key.** `DetectionRule::Registry` carries a single
  `path`. An application that registers under a version-dependent product GUID in one install
  variant and a stable name in another therefore cannot be detected by registry at all, which is
  why 7-zip became a file rule. `DetectionRule::File` already takes a list of candidates; the
  registry rule does not, and the asymmetry is the defect. Found on 2026-12-04.
- ~~**There is no `ProgramFilesX86` path root.**~~ Withdrawn on 2026-12-05: the root exists
  (`winforge-core/src/detection.rs:148`) and 23 catalog candidates name it (22 until 2026-12-09), 7-zip's second <!-- figure: program-files-x86-candidates = 23 -->
  candidate among them. This line was written on 2026-12-04 alongside the registry-alternative
  defect above, which is real, and was never checked against the enum. It is kept struck
  through rather than deleted because it is the clearest case in this file of a gap asserted
  from the shape of a neighbouring gap instead of from a command.
- **A machine without winget is hard to keep, and harder to recognise.** Three things were
  measured on the probe VM on 2026-12-04, and together they mean the bootstrap has not yet been
  exercised end to end by the program itself.
  - The snapshot named "clean, no winget" has the in-box App Installer 1.26.509.0 registered for
    the account, and `winget.exe` resolves in that account's session. Within about twenty minutes
    of boot the Microsoft Store had raised it to 1.30.309.0 with no gesture from anybody.
  - A run launched through the guest tools, which execute outside that account's session, found
    winget absent and offered the bootstrap. That answer was about the launching context, not
    about the machine: the user's `WindowsApps` folder is not on that context's path. Everything
    downstream of the probe then worked for real, against the real hosts: all three artifacts
    fetched and checked, 328 MB, the failure named its step and its file, the work folder was
    kept, and the run exited 6 without touching the plan.
  - The deployment steps could not be reached in that context, because `Add-AppxPackage` needs a
    loaded user profile and answers `0x80073D19` without one.
  So what is proven is the download half and the failure half. **The deployment half, including
  the pinned `PSModulePath`, has not been run by the program on a machine that genuinely lacked
  winget.** Doing so needs an image whose App Installer is absent before first boot, since by the
  time a booted machine can be inspected the package is a system app that `Remove-AppxPackage`
  refuses to remove. Until that measurement exists the feature should be described as untested at
  its last step, and the earlier claim in `docs/decisions.md` that the chain was measured working
  rests on the chain being run by hand, not by this program.

- **Eight of the 15 resolvable vendor URLs name an installer this program will not run, <!-- figure: direct-resolvable = 15 -->
  because nobody has watched it.** `InstallSpec::can_run_unattended` treats arguments written
  in the catalog as the author saying they verified them, so an entry whose family is `unknown`
  can still be installed silently once it states its own switches; `dotnet-sdk`, `roboform` and
  `steam` do exactly that. This heading said "eight catalog entries carry a vendor URL this
  program will not run" until 2026-12-05, and on that plain reading it was false: 21 entries <!-- figure: direct-sources = 21 -->
  carry a vendor URL and 12 of them fail the predicate. The four this line never named, `aimp`, <!-- figure: direct-not-unattended = 12 -->
  `directx`, `fluent-cleaner` and `hwinfo64`, are refused one step earlier and for a different
  reason, because their resolver is `unsupported` and nothing can download them at all. Eight
  do not: `ab-download-manager`, `balena-etcher`,
  `free-download-manager`, `insomnia`, `signal-desktop`, `tabby`, `ultimaker-cura` and
  `windows-app-sdk21` each resolve a static vendor URL, record no arguments and keep
  `family = "unknown"`, so the plan refuses them with `UnattendedObstacle::FamilyNotRecorded`.
  Seven of the eight also carry a winget source, which the default order tries first, so the
  gap costs nothing today; it costs the whole direct fallback on a machine where winget is not
  the answer. The two families that were filled in on 2026-12-04 were filled in by watching:
  `parsec` installed with `/S` in 18 seconds with no window, `git` with
  `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART` in 29 seconds, both confirmed by the file that
  appeared and the version it reported. The negative result from the same session is the reason
  the other eight are still blank: `ab-download-manager` carries the NSIS marker, and `/S`
  installed nothing at all, the process ending in seconds with no file under `Program Files` nor
  under the per-user programs folder. **A family marker is evidence about the packer, not proof
  that its silent switch works**, so each of the eight needs its own run on a real machine, and
  guessing the family from the marker would write exactly the kind of unverified line this
  catalog has already been burned by.

- **English still reaches a reader who chose French, and the field they meet it through most
  often is the one that looked hardest to type.** Both interfaces now translate every variant
  of the two typed causes, so an error that travels as a cause is French end to end. What is
  left are the fields that carry a sentence instead. Corrected on 2026-12-22: since 2026-12-06
  both interfaces word the typed cause and neither shows `OperationOutcome::Failed.detail` in a
  sentence; it stays in the receipt and in the `--json` document of a run. What a
  reader still meets in English are the other fields counted below:
  `RemovalOutcome::Failed.message`, `RunReport.warnings` and `ProgressEvent::Notice.message`.
  What this item says of the first field describes the state before that.
  `OperationOutcome::Failed.detail` is the
  one a reader meets most: it is shown on every failed installation, in both interfaces, and it
  is the only one of these fields that a receipt keeps, so a French label is followed by an
  English sentence for as long as the receipt exists. Counted by construction site, since
  nobody has counted real occurrences and no receipts exist here to count: eleven call sites
  carrying thirteen textual shapes for this field (ten when first counted; a commit of
  2026-12-06 split one site in two without adding a shape), eight for `RemovalOutcome::Failed.message`,
  three sites carrying two sentences for
  `RunReport.warnings`, two sites carrying three shapes for `ProgressEvent::Notice.message`,
  and nothing for `DownloadEvent::Failed`, which this line counted once and which carries a
  typed `EngineCause`, not a message. `OperationOutcome::UpdateUnverified.blocker`
  was on this list and came off it on 2026-12-05: it now carries a `DetectionBlocker`, which
  both interfaces already translated. The five reasons came off the same day, for a reason
  worth keeping: that field is the only member of this family that could be closed
  completely, with no free-text escape hatch, because every one of its five values is a fact
  the program already holds. A French reader was shown them inside a French sentence ("X n'a
  pas ete retiree : this uninstaller opens a window, so it is not run unattended"), and an
  English reader was shown the application's name twice, because the sentence frame names it
  and two of the clauses named it again.

  Two of those sites are not reachable from any caller, which the count above did not
  say. The count itself moved on 2026-12-07: `RemovalBlocker::NeedsElevation` made it six
  sites and four that a reader meets, and unlike the two below it is reachable on a real
  machine, since an unelevated run of the removal verb on a machine-scoped entry reaches it. `remove_entry` screens the operation kind and the outcome, and its only production
  caller already keeps exactly the successful install entries before asking, so that guard
  can only fire from a test; the window has no removal path at all. And the unsupported
  package manager needs a receipt naming a third manager, which no version writes yet: the
  capture only ever records winget or chocolatey. Both were typed anyway, because an
  unreachable guard that stays correct costs nothing and a forward-compatibility path is
  worth having, but nobody should read the count as six clauses a reader meets. It is four.
  Reach rather than frequency is what orders them: a removal is a rarer act than running a plan,
  and only `OperationOutcome::Failed.detail` is persisted. That field's doc comment used to
  defend the free text by saying it carries what an installer, a package manager or the
  system said. That is not what it carries, and the comment was corrected on 2026-12-06,
  along with three others in other files that repeated the same defence.
  The engine never reads a child process's output into memory: `runner.rs` sends a program's
  stdout and stderr to `Stdio::null()` or to a file, never to `Stdio::piped()`, and
  `ProcessResult` holds nothing but an exit code. Every value in that field is this program's
  own English. The typed cause landed beside it on 2026-12-06, so the field is no longer the
  only thing a receipt keeps about a failure; both interfaces have worded that cause since the
  same day, and the English detail is no longer shown.

- **The name heuristic cannot simply be removed: it carries most of the real matches.** Counted
  on 2026-12-05 against this machine's three uninstall roots and the 195 catalog entries. 34
  catalog applications have a registration whose normalised name matches exactly. 43 match only
  by containment. 118 are not installed here. So of the 77 catalog applications actually
  present, 43 are reached only by the containment tiers, and they are not obscure: 7-Zip,
  Mozilla Firefox, Visual Studio Code, Notepad++, WinRAR, Wireshark, Zoom, Python 3. Accepting
  only an exact name would take the unattended removal away from more than half of what is
  installed. That option is measured and closed.

  Of those 43, six are already refused as ambiguous today (`.NET Framework 4.8.1`, `.NET SDK`,
  `GIMP`, `Malwarebytes`, `MediaMonkey`, `Python 3`), so 37 are accepted on a containment guess.
  That is the population any corroboration has to protect, and it is the right denominator; the
  357 registrations on the machine are not.

  Both corroboration channels were then measured against those 37. A registry `InstallDate` is
  present on 19 of them, 51 percent, and the 18 without one are the common cases: 7-Zip,
  Firefox, Notepad++, WinRAR, Wireshark, Opera, PowerShell 7. A date veto would be blind exactly
  where it is needed, and nothing in this program reads `InstallDate` today, so it would also
  cost a new field on a serialised struct. A `DisplayVersion` is present on 36 of the 37, 97
  percent, which is the only channel with the coverage to matter. That channel was then built, on
  2026-12-05, and this item went on pricing it as unbuilt until 2026-12-07: `capture_uninstall`
  takes the detected version, passes it down to the matcher, and vetoes a loosely named
  registration whose version belongs to a different release line, comparing only the first
  version part so that it refuses on a confident mismatch and never on mere difference. So the
  arbitration below is narrower than it was written: what is still open is whether to add a date
  veto on top, which would be blind exactly where it is needed and would cost a new field on a
  serialised struct, and how far to let the name heuristic reach now that the version veto backs
  it.

  Two shapes from the data are worth keeping for whoever writes it. `Windows Firewall Control`
  matches `Malwarebytes Windows Firewall Control`, which is the same application under a vendor
  prefix, so containment is the only route to it and the heuristic is earning its place. And
  `Google Drive for Desktop` matches `Google Drive` through the looser tier, where the catalog
  name contains the registered one. Many registered names carry their version inside the name
  (`7-Zip 26.01 (x64)`, `WinRAR 6.23 (64-bit)`, `Opera Stable 125.0.5729.21`), which is a third
  channel nobody has costed.

- **Of the eight English shapes in `RemovalOutcome::Failed.message`, six are reachable, and
  the exit code is not the duplication it looks like.** Measured on 2026-12-05, the same
  scepticism that cut the removal blockers from five clauses to three. Two of the eight cannot
  be produced by a run of this program. The malformed product code at `receipts.rs:763` is
  refused by a guard weaker than the one the detector already applied: `is_braced_guid`
  (`winforge-detect/src/uninstall.rs:57`) demands an exact length, five groups of exact lengths
  and hex only, so a code that fails the engine's looser check cannot have come out of the
  detector, and only a hand-edited receipt reaches it. The missing driver at `receipts.rs:844`
  is unreachable because `DriverSet::system()` always carries winget and chocolatey and the arm
  is only reached after the manager mapped to one of those two. Both are correct guards worth
  keeping; neither is a clause a reader meets. The window reaches none of the eight: it has no
  removal path at all. Of the six that remain, two are the engine's own error type and wait on
  that arbitration, so typing this field today would close four clauses and leave the field
  open behind a free-text variant. Those two numbers read five and three until a challenge on
  2026-12-05. The heading of this very item was corrected from five reachable to six, and the
  arithmetic thirteen lines below it was left running on the figure the heading had just
  abandoned, which handed a reader a job a third smaller than it is.

  And the duplication is only internal. `RemovalOutcome::Failed` carries `exit_code`, but
  `RemovalReport` (`winforge-cli/src/receipts.rs:70`), the struct `--json` prints, has five
  fields and none of them is the exit code; the command line discards it with `..` at
  `receipts.rs:389`. So the sentences "the uninstaller returned 1603" and the "(1618)" inside
  the busy message are the only route by which a removal's exit code reaches a `--json`
  consumer. Removing them is not a cleanup but a schema change, and it raises why a removal
  report has no exit code when the install path does. Recorded so that it is answered once,
  with the typing, rather than half-answered by a drive-by commit: no test asserts any of
  these strings, so nothing would stop it being done wrong.

- **`DetectionFailure::Other` was documented as carrying the words of whoever reported the
  failure, and one of the two things that reached it was this program's own sentence. Both halves
  were repaired on 2026-12-05, and this item went on claiming otherwise until 2026-12-07.** The
  doc comments no longer claim a third party's words: they say the variant carries the `Display`
  of an error this workspace produced, which is this program's own English. And
  `DetectError::UnsupportedPlatform` is now a typed variant with a key in both interfaces and
  both languages, exactly the one variant and one key per interface this item priced, so one
  thing reaches `Other` today rather than two. What remains open is the second half of the
  pricing, which is the harder one. `NoUninstallRegistry` is not the single
  frame around a system detail it looks like: `winforge-detect/src/windows.rs:121-164` joins, at line 160, one
  entry per registry root with "; ", and each entry is already the `Display` of a
  `DetectError::Registry`, so there are two layers of this program's English around each system
  message, and a list rather than one detail. Typing it honestly means carrying the roots and
  their system messages apart, which reaches `DetectError` too, so it is a separate job from the
  variant above and not the same size. A fourth instance sits in `winforge-engine/src/receipts.rs`
  at lines 880-884, where a comment says a removal that did not succeed is a failure whatever
  the class: the value assigned at line 887 is `DriverReport::exit_sentence()`, built from a
  typed record of which program ran and that program's exit code, so it is this program's
  English. This citation read "around line 660" until 2026-12-05, which is
  `run_published_command` and has nothing to do with winget or with any comment, and it
  presented as a finding that the comment claimed winget's own message, which the comment's own
  last two lines already refute. And winget never spoke at all: the
  removal request is built with no log path, so the runner sends the child's stdout and
  stderr to a null sink. The pattern has not varied once: a field is declared
  free text because it carries a third party's words, and nobody checked whose words they are.

- **Closed on 2026-12-21: a file that could not be read was declared not to be a Windows Installer
  package, and was then run as a program.** `is_windows_installer_package` in
  `winforge-engine/src/drivers/artifact.rs` answered by extension first, and otherwise by reading
  the OLE signature with `File::open(path).and_then(read_exact).is_ok_and(..)`, so a file it could
  not open answered false, which is indistinguishable from a file it read and found not to be a
  package, and the caller took the executable branch. The consequence was a worse message rather
  than a wrong action, because starting a Windows Installer package as a program fails anyway. It
  now answers with a result: a failure to open or to read is `EngineError::Io` with
  `IoAction::Read`, nothing is started, the run log says it, and the receipt carries the refusal
  the engine already had for a program that did not start, `StartRefusal::CouldNotStart`, with its
  class of failure. No refusal had to be added to the vocabulary, which is what this item was
  waiting for. A file that is read and is shorter than the signature is still not a package, and
  the `.msi` extension still answers without a read. This is the last look at the file and not the
  first: one that is already unreadable when it is hashed again, just before, is refused there,
  which is the next item. A hold that begins between the two looks and ends before the start could
  have gone unnoticed and is now a refusal, with no second try.

- **Closed on 2026-12-21: an installer that can no longer be read was said to have not been
  saved.** The hash taken again just before the start, and before each retry after exit code 1618
  (`DownloadedArtifact::verify_unchanged`), failed as `InstallerNotObtained` with
  `AcquisitionRefusal::NotSaved` when the file could not be opened or read, so both interfaces said
  that the downloaded file could not be saved, when it had been saved and something else held it or
  had removed it since. It now reads as `StartRefusal::CouldNotStart`, like the item above, with no
  change of format. The class had been decided on purpose: see the entry of 2026-12-21 in
  `docs/decisions.md`, which amends the two that said so.

- **A bootstrap package that can no longer be read is said to have changed.** The deployment of
  winget hashes each package again right before its step, and `winforge-engine/src/deploy.rs` turns
  any failure of that check into `DeployCause::FileChanged`, which the command line words "the file
  changed after it was downloaded". A package that is held by another program, or gone, has not
  changed. The comment on that cause groups the three cases on purpose; the sentence does not say
  so. The step does not start and nothing runs after it, so only the words are wrong, and the log
  line written just before has the true reason. Read in the code on 2026-12-21, not seen happen.

- **A plan of per-user applications only is a dead end in the elevated copy.** The copy started by
  the relaunch leaves out what installs for one account. When nothing else is in the plan, the
  button is disabled with a count of zero, and the sentence above it gives the way out, starting
  WinForge again normally, only for "when this run is over", although no run is possible there. It
  takes somebody to choose other applications in that copy, which its Result page offers and which
  a copy whose selection could not be used opens on. Read in the code on 2026-12-21, not seen
  happen.

- **One error variant means two opposite things, and one of them tells the reader the program
  never started.** `EngineError::Spawn` is built at three places in `winforge-engine/src/runner.rs`:
  where the program is not found and where `Command::spawn` fails, which mean the program never
  ran, and where `child.try_wait` fails, which happens only after it did. All three render as a
  sentence saying the program cannot be started. `run_tool` then turns any of them into
  `ToolMissing` whenever the underlying kind is
  `NotFound`, without distinguishing them, so a reader could be told a tool is not installed
  because a wait on a running process failed. Measured as reachable in principle rather than
  observed: a failing `try_wait` is rare and this has not been seen. Noted also because
  `run_tool` is called by the winget and chocolatey drivers, by the removal path
  (`winforge-engine/src/receipts.rs:852`) and by the update check
  (`winforge-engine/src/updates.rs:271`), while the artifact driver calls `run_process`
  directly, so a downloaded installer that has vanished between the download and the run
  now surfaces as `DriverCouldNotStart` (`CouldNotStart`) from the re-hash made just before the
  spawn, and never as a missing tool. This line said the winget and
  chocolatey drivers were the only callers until 2026-12-05, which hid the removal path, the
  one path a whole entry of `docs/decisions.md` is about.

- **Nothing compiles the file that exists so this workspace compiles elsewhere.**
  `winforge-detect/src/unsupported.rs` is behind `#[cfg(not(windows))]`, and so are its tests.
  Measured on 2026-12-05: `rustup target list --installed` gives only `x86_64-pc-windows-msvc`,
  `rust-toolchain.toml` pins a channel and two components and names no target, and
  `.github/workflows/ci.yml` runs one job on `windows-latest`. Neither this machine nor the
  pipeline has ever built that file. The code is not what stops it:
  `cargo check --target x86_64-unknown-linux-gnu -p winforge-detect` resolves the whole
  dependency graph and compiles the host build scripts, then fails only on the missing standard
  library, because the two Windows-only crates are already declared under
  `[target.'cfg(windows)'.dependencies]`. One installed target and a `targets` key would close
  it, with `--all-targets` so the `#[cfg(test)]` code is compiled as well. Written down now
  because that file is the only producer of `DetectionFailure::UnsupportedPlatform`, and the
  only place where the work of 2026-12-05 changes anything a reader sees: the one path that
  work exists to fix is the one path nothing builds. Left open here because closing it adds a
  toolchain download and changes both a versioned file and what the pipeline runs.

- **All five places that ask an inventory to type its own failure are covered, and each cover
  was proved by reverting the site.** The gap was that four of the five, the planner's
  `detection_blocker` on the update path, the executor's detect step, the command line's detect
  and the window's `detect_all`, could each be changed back to the untyped call without a single
  test failing, because every shared fake inventory in the suites answers `Ok` and so never
  reaches the error arm. Closed on 2026-12-05 with a failing double in three more harnesses,
  each typing its failure as a variant that `DetectionFailure::lookup_failed` cannot produce.
  What is worth recording is the verification rather than the tests: for each of the four the
  production line was replaced by the untyped call and the new test was watched to fail, then
  restored. The number to watch is zero.

  One of the four asserts on a string rather than on a type. The executor carries its failure
  detail as a `String`, so that test asserts the typed sentence appears and the untyped one does
  not. It is the weakest of the four, and it is weak for the reason held open elsewhere in this
  file: the engine error type is still waiting on an arbitration.

- ~~**A typed detection cause can only be produced inside `winforge-detect`, so typing one of
  its error variants does not by itself reach a reader.**~~ Closed, and this line outlived the
  fix it asked for. The fix was the trait method with a default, and it is in the code:
  `Inventory::failure` (`winforge-core/src/detection.rs:733`) defaults to
  `DetectionFailure::lookup_failed` and the Windows inventory overrides it. All five consumers
  call `I::failure`: `winforge-cli/src/session.rs:254`,
  `winforge-engine/src/executor.rs:1156`, `winforge-engine/src/planner.rs:313` and `:399`,
  `winforge-gui/src/machine.rs:302`. No consumer calls `lookup_failed`. Measured 2026-12-05 by
  grep: the only occurrences outside the trait default are the constructor itself and one
  mapping inside `winforge-detect`. The item above, which records the five sites as covered and
  the number to watch as zero, is the current state; this one contradicted it in the same file.

  Held on 2026-12-06, not decided: the two present facts in the first paragraph, that 18 of the
  21 entries declaring a direct source also declare winget, and that three do not (`battle-net`,
  `fluent-cleaner` and `windows-app-sdk21`), carry no figure marker. Both were re-measured on
  2026-12-06 and hold. They are candidates for the same lock the marked figures in that sentence
  carry. The lock was not added, because both sit inside a sentence that states when it was
  measured, which is the open question about the scheme recorded later in this file, in the item
  about the figure lock and its limits (its third limit).

- ~~**The reason an application was left out is tested for presence, not for being French.**~~
  Struck on 2026-12-06: both of its claims were measured false in the body below, and the one
  case that was blind to both instruments, `plan-skipped-excluded`, was closed the same day. The
  body is kept whole, because the lesson in its last sentence is the reason the entry stays.
  An earlier version of this entry said a missing French key falls back to English in silence and
  the gate still passes. Measured on 2026-12-05, that is false. Both interfaces refuse a key
  left untranslated, over the whole file rather than variant by variant:
  `winforge-cli/tests/cli.rs:4787` and `winforge-gui/tests/i18n.rs:40` each read
  `find_gaps(...).untranslated()` and assert the list is empty. Deleting the six French
  `plan-skipped-` keys named below failed the suite with all six reported by name. The i18n
  crate's own `a_key_missing_from_a_translation_is_allowed` says only that such a key is not a
  defect; the same report carries it under `untranslated`, which is the channel both interfaces
  check. The claim was drawn from a filtered test run that never built the integration target
  holding the guard.

  The narrower claim this entry then made is also false, and that is the part worth recording.
  It said that nothing asserts these sentences are translated rather than merely present, that
  six `SkipReason` variants appear in no language test, that no test under
  `crates/winforge-gui/tests` mentions `skip_reason`, and that `SkipReason` has no exhaustive
  constructor. Measured 2026-12-05: `SkipReason::all` exists (`winforge-core/src/plan.rs:304`);
  `every_skip_reason_reads_in_french` (`winforge-cli/src/render.rs:3611`) walks it and asserts
  the French differs from the English through `assert_rendered` and carries no phrase from the
  word list; `every_skip_reason_has_a_sentence_in_both_languages`
  (`crates/winforge-gui/tests/skip_reasons.rs:73`) walks it in both languages and asserts the <!-- cite: crates/winforge-gui/tests/skip_reasons.rs = fn every_skip_reason_has_a_sentence_in_both_languages -->
  same. Both interfaces assert exactly what this entry said nothing asserted. The entry was
  written once, corrected once for a different reason, and never re-measured: a retraction that
  only narrows the claim is still a claim, and it needed its own command.

- **The two word lists are built on different principles, and the weaker one guards the larger
  surface.** The command line's `ENGLISH_WORDS` (`winforge-cli/src/render.rs:3462`, 27 entries)
  holds domain phrases, each tied to one clause, matched as substrings; a clause sharing no
  vocabulary with any of them is unguarded, which is how three of the five removal clauses were
  blind. The window's list (`winforge-gui/tests/engine_causes.rs:301`, 33 entries) is matched as
  whole tokens and holds function words such as the, is, not, does, was, with and from, which
  appear in nearly every English sentence and in none of the French ones, so its hit rate per
  sentence is far higher. Re-deriving the command line's list in that style is the single
  largest improvement available to this predicate.

  Deferred on 2026-12-05 rather than done, for a reason the window's list does not advertise:
  several English function words are also French words. a, on, en, or, as and son all occur in
  French, so the list cannot be copied across, and a careless entry turns the guard into a test
  that fails on correct French. It needs its own lot, with the candidate list swept against both
  French files before it is adopted.

  The collision is not hypothetical: the list already contains one. `installer` is in it as an
  English noun, and `plan-skipped-no-source` ends in the French infinitive `l'installer`, so the
  phrase matches a correct French sentence. It stayed latent because the existing sweep builds
  its cases from the obstacle and blocker lists and so never rendered that key; the new test
  that walks every skip reason reached it on its first run. Measured on 2026-12-05. That one
  phrase is excluded for that one reason, in the test and with the reason written next to it,
  and the differential assertion covers the sentence meanwhile. It is also the proof that this
  predicate cannot be re-derived by eye: the candidate list has to be swept against the French
  files, because a word can be English vocabulary and French vocabulary at once.

- **The window says less about a skipped application than the command line, and two of those
  losses matter.** `skip_reason` (`winforge-gui/src/texts.rs:357`) discards the payload of five
  variants, matching them as `{ .. }`. For `CannotRunUnattended`, `DetectionUnsupported` and
  `NoUpdateOffered` that is a defensible simplification: the window states the kind of obstacle
  and leaves the detail out. Two are not. `PresenceDisputed` exists to report a disagreement the
  reader is asked to judge, and the two versions winget gave are the whole content of it; the
  command line prints both and the window names neither. `ExcludedInEnvironment` drops which
  kind of computer excludes it, which is the only actionable part of that sentence. Measured on
  2026-12-05 while reading the renderer for another reason, and left alone, because how much a
  window should say is a product choice and not a defect to fix in passing.

- **Closed on 2026-12-22: one sentence stated a conclusion this program did not reach.**
  `UpdateCheckError::Run` rendered as "winget could not be run, so no update was checked", and it
  also covers a temporary file that could not be created, a name that could not be found for it, an
  answer that could not be read, and a winget that started and was stopped after its three minutes.
  The window said "winget could not be asked", which is false of the last two. Both interfaces now
  say that winget gave no answer that could be read, which is true of all of them, and the command
  line still gives the detail. Two more sentences of the command line, on the plan and on an
  application left out of it, said that the check could not run, whatever had made it fail: they now
  say that it gave no answer. A variant per origin was considered and left out: the reader does the
  same thing in every case, and the detail already tells them apart.

  This item named a second sentence until 2026-12-07, and that one was repaired on 2026-12-05.
  It said `EngineError::HostNotAllowed` writes "through a redirect to" into a field documented as
  holding one URL, so that a refused redirect read as a French sentence with an English clause
  inside it. The refusal now carries the address it was redirected from as its own typed field,
  and the redirect case has its own key in both interfaces and both languages. The English clause
  survives only inside the error's own `Display`, which goes to the logs and reaches no reader.

- **The run log a receipt points at stays English on purpose, and not for the reason it looks
  like.** It is not an engineering log: it is written per run on the reader's machine, and the
  receipt names it to them in their own language through `receipt-entry-log`. It stays English
  because it is overwhelmingly verbatim third-party output, and two translated annotations
  interleaved with pages of vendor English would read worse, not better. The `# ` prefix
  already marks this program's own lines there, so the choice can be revisited for nothing.
  Written down because the obvious justification, that the file is for maintainers, is false
  and would mislead the next person.

- **One serialised field in the core carries English prose, and its doc comment says who it is
  for.** `UrlResolver::Unsupported` records a discovery mechanism this engine does not
  implement, so the catalog can keep it and the validator can report it, and its `detail` is
  documented as what would have to be done for whoever implements it. Neither interface
  mentions `UrlResolver` at all, so nothing shows it to a reader today. Written down because it
  is a serialised English field that the sweep of what still reaches a reader did not list, and
  because the next person to find it should find this line rather than assume it is the same
  defect as the three above. It is not: those were addressed to a user and claimed to hold a
  third party's words.
- **This file's own figures were audited on 2026-12-05, and the ones produced by a command held.**
  Every quantitative or checkable claim in this file and in `docs/decisions.md` was extracted and
  settled by command where a command could settle it. Eighteen figures were wrong, six assertions
  about the code were false, and eleven file-and-line citations pointed at the wrong line; the
  commit that landed the audit says seventeen in its title and undercounts its own table by one.
  The audit was then challenged the same day by two read-only passes with their own commands, and
  three of its figures and two of its sentences did not hold either, which the following item
  records. The entry of 2026-12-05 in `docs/decisions.md` lists all of them with the measured
  value. What the corrections share is that not one wrong figure came from misreading a command:
  each was derived, carried forward from a day when the thing counted changed, or written from the
  shape of a neighbouring fact. **The standing rule from it: a count of anything the catalog or
  the code holds carries the date it was taken, and a retraction that only narrows an earlier
  claim is a new claim that needs its own command.** Two figures could not be settled here and are
  left unsettled rather than chosen: the App Installer bundle size, which needs the virtual
  machine, and the number of catalog rules corrected for being plausible and wrong, which lives in
  a git history with no tag to measure between.
- **The audit was challenged on 2026-12-05 and five of its own claims fell.** Fifteen catalog
  figures, all four code counts, all six closures and eleven of eleven repointed citations
  held. What fell: the Fluent install-key count, 68 rather than 76, counted under two
  incompatible narrowings and added; the wildcard split, 17 rather than 15, taken from the
  neighbouring count of entries that look under the winget package directory; the vendor-URL
  gap, eight rather than twelve, missing the qualifier that makes eight true; a paragraph still
  doing arithmetic on five reachable removal messages thirteen lines below a heading corrected
  to six; and a citation ninety lines off that described a comment as claiming the opposite of
  what it says. **The standing rule this adds: a corrected figure is not corrected until every
  sentence that does arithmetic on it is swept in the same edit.** The entry of 2026-12-05 in
  `docs/decisions.md` records all five with the command that settled each.
- **The catalog counts in these two files are now locked by a test, and the lock has limits.**
  `crates/winforge-cli/tests/documented_figures.rs` recomputes each marked count from the typed
  catalog and from the real Fluent parser, never from a grep, and fails naming the file, the
  line, the documented value and the measured one. A count is tied to its sentence by an HTML
  comment after the digits, and the test also fails when a marker is deleted or misnamed. It
  does not catch a newly written sentence that cites a locked figure without a marker, nor any
  figure outside the locked set. Whether a documentation figure deserves a test was answered
  yes on 2026-12-05, after five of the previous day's eighteen corrections were themselves
  found wrong.
  **A third limit, found on 2026-12-06 by walking into it.** A lock on a figure inside a
  dated measurement turns that measurement into a live count, because the guard makes the
  number track the code rather than the day it was taken. The locked count of Fluent keys
  whose name contains "install" sits in a sentence that says when it was counted. Lot 4b-3
  added 78 keys, and rather than move a number inside a dated sentence, the keys were named
  to keep the word out, which is the lock shaping the product instead of describing it. The
  names chosen are accurate and were kept, but the next figure of this kind will present the
  same choice. Which way that is settled is a question about the scheme, not about a key.
- **The window renders a raw detail as if it were a sentence.** A blocker that carries free
  text reaches the window as `cause-detection-other`, which is the detail and nothing else, so
  the unverified sentence now ends "so it is not known whether it worked. the registry could
  not be read": lowercase, no full stop, and English in the French window. Accepted knowingly
  rather than introduced blindly, because the window already does exactly this in
  `failure-with-code`, which ends `. { $detail }` in both languages. The repair is the same
  one in both places and belongs with the lot that types the failure detail. The command line
  is unaffected: it keeps the parenthetical, and its causes are lowercase clauses. Written
  down here on 2026-12-06, after sitting on the pre-freeze list: it changes nothing that is
  written to a file, so it costs the same before and after the freeze.
- **The guard against English in the French unverified sentence was measured twice on
  2026-12-06, and the first reading was wrong.** The first reading said that `ENGLISH_WORDS`
  held fourteen phrases, that six of the twelve blockers the guard walks contained none of
  them, and that pasting the English value of one of those into the French file would pass.
  That last consequence is false and is retracted here. `assert_rendered` in the test module
  of `crates/winforge-cli/src/render.rs` ends with `assert_ne!(english, french, "{variant} is
  not translated")` at `render.rs:2930`, and all twelve blockers reach it through three
  tests: the obstacles at `render.rs:3190` (which walks `DetectionObstacle::ALL` and then
  checks `DetectionObstacle::Unknown` on its own at `:3201`), the failures at `:3220` (every
  typed failure but `Other`, whose untranslated detail gets its own equality assertion), and
  `DetectionBlocker::Unknown` at `:3263`. An English value pasted into the French file makes
  the two sides equal, so those tests go red.
  What the word list is for is a narrower case, and the comment above
  `every_skip_reason_reads_in_french` says so: four keys interpolate a clause that is itself
  translated, so the French rendering of the wrapper differs from the English one even when
  English prose is left in the wrapper, and the differential assertion cannot see it. Those
  four are `plan-skipped-cannot-run-unattended`, `plan-skipped-detection-unsupported`,
  `plan-skipped-excluded` and `plan-skipped-no-update-offered`, and for them only the word
  list can see it. Its subject is half-translated French, not a wholesale paste.
  One case was blind to both instruments until today: `plan-skipped-excluded`, English "not
  installed on this kind of computer: { $environment }" at
  `crates/winforge-cli/i18n/en/winforge-cli.ftl:246`. It is one of the four wrapper keys, and <!-- cite: crates/winforge-cli/i18n/en/winforge-cli.ftl = plan-skipped-excluded -->
  none of the fourteen phrases matched it.
  What changed today: a new test, `every_swept_english_case_holds_a_listed_phrase`, is the
  converse of the certification that each entry occurs in the English messages. For every
  case the five sweeps walk, it renders that case in English and requires at least one listed
  phrase to occur in it. Measured with the list still at fourteen entries, it named 14 case
  renderings out of 68 that no phrase could catch. The 68 counts renderings rather than
  distinct cases, because two of the five sweeps walk the same skip reasons and each blocker
  is walked once per "before" version; the 14 it named are distinct. The list is now 27
  entries: the fourteen unchanged and in place, plus `does not`, `the path`, `no way of`,
  `already installed`, `not checked`, `is not`, `was not`, `no place`, `only works on`,
  `not compared`, `no source`, `not installed on` and `offers`. Every one of the thirteen
  occurs in the English message text, which the existing certification requires, and none
  occurs in the value side of either French file, `crates/winforge-cli/i18n/fr/winforge-cli.ftl`
  or `crates/winforge-gui/i18n/fr/winforge-gui.ftl`. `wildcard` is worth a half sentence: it
  does occur in both French files, but only inside the key name
  `detection-failure-too-many-wildcards`, and the guard asserts on rendered values, where the
  French term is a different one.
  One sweep was widened by one case. `DetectionObstacle::Unknown` is deliberately absent from
  `ALL` (`crates/winforge-core/src/detection.rs:358-365`), so
  `DetectionBlocker::Unsupported { obstacle: DetectionObstacle::Unknown }` is a reachable
  rendering that the blocker sweep never walked, although the sweep through both languages at
  `render.rs:3190` did check it. It is now in the sweep. A fragility is also halved: the
  three obstacle messages at `en/winforge-cli.ftl:179-181` all read "is not implemented
  yet", so all three rested on the single phrase `not implemented`; `is not` now matches
  them too, so rewording one English sentence no longer silently empties a quarter of that
  sweep.
  A next lot, measured and recorded here without a decision attached. The instrument that
  would reach what neither the word list nor the per-case differential reaches is a
  comparison of each key's French value against its English twin across the whole file.
  Measured on 2026-12-06 and re-measured on 2026-12-07: `winforge-cli` has 474 keys on each side with nothing missing or
  extra, and 24 values are byte-identical across the two languages (`cli-heading-options`,
  `cli-heading-arguments`, `cli-value-destination`, the four `table-header-*`, `list-count`,
  `detection-failure-other`, `environment-windows-sandbox`, `plan-title`, `plan-operation`,
  `receipt-moment`, `validate-entry`, `source-kind-winget`, `source-kind-chocolatey`, the
  three `receipt-source-*`, `resume-row-left`, `io-failure-other` and the three `what-ran-*`);
  `winforge-gui` has 332 on each side with 26 identical. The two key counts were 472 and 331
  when first measured; a commit of 2026-12-06 added two keys to the command line and one to the
  window, and the identical-value counts did not move. So such a test needs an allowlist of
  those, and the allowlist is the open question, not the test. A list of whole English
  tokens, which the window uses, cannot simply be copied to the command line: the French
  command-line text carries a literal flag name inside French prose, and
  `crates/winforge-cli/i18n/fr/winforge-cli.ftl:588` reads "Passez --catalog avec un dossier <!-- cite: crates/winforge-cli/i18n/fr/winforge-cli.ftl = import-not-written -->
  pour y écrire le catalogue converti", so a token list holding `catalog` would go red on
  correct French. Written down here on 2026-12-06, for the same reason as the item above: it
  is test coverage, and no format depends on it.

- **Closed on 2026-12-22: a saved profile could carry an empty description.** `Profile::description`
  had a default and no `skip_serializing_if`, so a profile saved without `--description`, and every
  profile an offline archive carries, was written with `description = ""`. The key is now left out
  when there is nothing to say, a committed fixture without it is read, and a file that has the empty
  key is still read as before. The first pre-release reads a profile without the key, so no format
  number moved.

- **A citation that resolves from the repository root is now checked; the other shapes are
  not.** The gap as recorded on 2026-12-06: a citation goes stale whenever a line is inserted
  above it, which is every edit, and nothing failed when it did. Eleven citation values were
  corrected out of these two documents that day; two of them stood in both documents, so
  correcting one document left the other wrong, and one was corrected in one lot of the session
  and moved again by the next. Four more rotted overnight, three of them written hours earlier.
  Repaired on 2026-12-07 by `crates/winforge-cli/tests/documented_citations.rs`, which refuses a
  document whose citation no longer names the text it points at.
  How it works: each in-scope citation carries, at the end of its line, an HTML comment of the
  figure marker's family with `cite:` in place of `figure:`, holding the path and an anchor, and
  the anchor is a literal substring of the cited line that occurs exactly once in that file. The
  marker carries no line number, on purpose: a marker holding a path and a line would contain a
  complete citation of its own, a scan of the raw line would find that citation inside the
  marker, and every marker would vouch for itself whatever the prose said. Without a number the
  guard computes the line the anchor is on and compares it with the number the prose states. The
  first design did carry the number and was refused on 2026-12-07 for exactly that, before
  anything was written. One citation of the 65 is anchorable only by keeping the twelve leading
  spaces of its line: the statement it names appears three times in its file and the other two
  are indented by eight.
  What the guard does not do, and this is the part to read before trusting it: it pins the line,
  not the claim. The item on byte shapes above cites `write_json_durably` in
  `crates/winforge-engine/src/durable.rs` at the line that names its temporary file and then
  states what the body does with it. Rewriting that body so the sentence becomes false, without moving a
  line, leaves all five tests green. Measured by mutation on 2026-12-07. The first attempt at
  that measurement inserted a line instead of rewriting one, went red, and proved nothing: the
  insertion also shifted another citation lower in the same file. That accident is the guard's
  real reach, and it is wider than one citation at a time, since an insertion anywhere above a
  cited line reddens every citation below it in that file. Six bare offsets that share a line
  with an in-scope citation are dragged along by it for free.
  The 2026-12-06 figures in this item could not be reproduced and are withdrawn. They said 113
  citations, 56 resolving as written, 40 short forms and 17 into vendored crates. Measured again
  on 2026-12-07: 64 occurrences resolve from the repository root as a single line, 63 here and
  one in the decisions document, 61 of them distinct; 139 citation shapes in all, plus 28 bare
  offsets that name a line and no file. Two causes, both worth remembering: the earlier count
  mixed lines with occurrences, which understates every family that shares a line, and the
  families are not disjoint, since a vendored path can also be a line range.
  What stays undecided is the same question as before: resolving a short form needs a rule about
  how these documents are written, such as reading the nearest preceding full path. That rule is
  not chosen here, and the guard declares the shapes it ignores rather than pretending to cover
  them. No count of prose citations is pinned either, deliberately: such a count fails with a
  number and no location, it moves on most documentation edits, and raising it while lowering
  the other is indistinguishable from the escape it would exist to block. Only the marker count
  per document is pinned, which is what the figure guard already does.

- **No gesture runs what the elevated copy left out.** The elevated copy started by the
  relaunch does not run an operation that does not need elevation and says so on the plan and
  afterwards. Nothing yet offers to run those operations in an unelevated window once the run
  ends: the person starts the program again without administrator permission and selects them.
  Decided 2026-12-07 in `docs/decisions.md`; the follow-up is a button on the afterwards page
  that relaunches without elevation with that selection.

- **One of four entries still needs a detection measured under machine scope (Sysinternals). Dated 2026-12-08, updated 2026-12-09.** Discord,
  Signal, Proton Drive and Sysinternals declare `per_user = false` while their detection looks
  only under the user profile. The rule of 2026-12-08 in `docs/decisions.md` installs software
  for every user of the computer, so each one has to be measured on a real machine, installed
  at machine scope, before its detection or its scope changes.
  Update 2026-12-08: Discord and Signal have no machine installer (measured), so they are now
  `per_user = true`; Proton Drive and Sysinternals remain to be measured.
  Update 2026-12-09: Proton Drive has no machine installer (measured), so it is now
  `per_user = true`. Sysinternals gained a machine candidate by analogy and is still not measured,
  because winget refused its installer on the virtual machine (hash mismatch).

- **balenaEtcher is per-user but its detection only looks in Program Files. Dated 2026-12-08.**
  Measure its per-user install path on the probe virtual machine, then add the candidate.

- **Office 365 is not falsely present on a clean Windows 11, but its version cannot be read.
  Measured 2026-12-08.** On the clean snapshot of the probe virtual machine (Windows 11, no
  Office, new Outlook preinstalled), `HKLM\SOFTWARE\Microsoft\Office` is absent in both the
  64-bit and the 32-bit views, so the detection of `office365` answers absent there, as it
  should. Not measured: a computer sold with Office preinstalled as a trial. The version is a
  separate defect: the rule reads `VersionToReport` from that key, while Click-to-Run writes it
  under `ClickToRun\Configuration`, so a present Office reports no version. Repointing the path
  needs a computer with Office installed to confirm it.

- **A settings record is now more durable than a receipt, and the receipt is the older file.
  Found on 2026-12-15 while building the record.** The settings record writer flushes the
  temporary file with `sync_all` before renaming it into place, because the whole point of
  writing the previous value ahead of the registry write is defeated if a power cut can leave a
  renamed but empty file. `write_json` in `crates/winforge-engine/src/receipts.rs`, which wrote
  every receipt and every resume state, did not flush: it wrote the temporary file, dropped it,
  and renamed. That function no longer exists, and the paragraph below says what replaced it. The hazard is the same for both files and it predates the settings work by
  months; building a file whose reason for existing is to survive an interruption is what made it
  visible.
  Not fixed on 2026-12-15 on purpose. Changing how an already shipped file reaches the disk is its
  own change, with its own tests, and it touches every receipt this program has ever written.
  **Repaired on 2026-12-17, and the reason it stopped waiting is the format promise.** A release
  that promises a file written by this build stays readable by the next one cannot be made while
  one of those writers can leave the file empty: the promise would be about bytes that may not be
  there. The two writers are now one, `write_json_durably` in
  `crates/winforge-engine/src/durable.rs:44`, so the flush cannot be lost from one of them again, and <!-- cite: crates/winforge-engine/src/durable.rs = pub(crate) fn write_json_durably -->
  a guard asserts that neither module writes a file any other way. No serialised shape, file name
  or format number moved.
  Still not measured, and the helper's own doc comment says so: whether a flush before the rename
  is sufficient on Windows. The directory entry cannot be flushed from the standard library, so a
  power cut can still lose the rename itself; closing that window would need a write-through move,
  and neither `std` nor the crates already pinned here offer one. What the helper promises is that
  the file it renames into place is not empty, and nothing more.

- **A shared ancestor reached down two branches overwrites a nearer declaration. Found on
  2026-12-16 by the review of the profile settings work.** `collect`
  (`crates/winforge-core/src/profile.rs:262`) recurses into every parent and keeps no record of <!-- cite: crates/winforge-core/src/profile.rs = fn collect( -->
  the profiles it has already collected: `lineage` is deduped, collection is not, and `visiting`
  is popped on the way out, so a cycle is still refused while a diamond is walked twice. With
  `top` inheriting `left` and `right`, both inheriting `base`, `base` ticking an entry and `left`
  unticking it, the second visit to `base` overwrites what `left` said and the entry comes out
  ticked. The nearer declaration loses to the further one, which is the opposite of the rule this
  program documents and of what every linear chain does.
  It is a resolution defect, not a format one: it predates the settings work, applies to
  applications first, and the settings resolution mirrors it faithfully because it reuses the same
  walk. Both diamond tests were blind to it, each declaring the entry in `base` only, so the
  assertion held under any walk order. Two tests now pin the wrong answer on a fixture where the
  two branches disagree, named so that repairing the walk fails them loudly. Fixing it is its own
  lot: a visited set changes which applications a diamond selects, which is a behaviour change for
  anybody whose profiles inherit two parents, and it wants its own design and its own challenge.
  **Repaired on 2026-12-16, and this item prescribed the wrong repair.** A visited set keyed by
  profile name is not the fix and would have been a second defect: a shared ancestor marked
  collected at distance four down a long branch is then never seen at distance two down a short
  one, so a declaration between them still wins. What went in instead is a distance beside each
  recorded value, written unless a strictly nearer declaration is already there. The same lot also
  repaired a second defect this item did not see: between two branches of unequal depth, with no
  shared ancestor and no duplication at all, it was walk order and not distance that decided.
  **Closed on 2026-12-17 by a statement rather than by more code.** The third case that lot left
  open, where a later branch reaching the same profile again settles a tie, turned out not to be a
  defect: the rule is stated in the entry of 2026-12-17 in `docs/decisions.md`, and the attempt to
  close that case was broken by a graph where both parents agree and the proposed rule invents a
  third answer. So the line in this item about a behaviour change for anybody whose profiles
  inherit two parents described what the December repair would cost, and that cost was paid by the
  repair itself: the walk has not moved since.

- **The sentence that says what was saved counts applications only. Found on 2026-12-16 by the
  same review.** `profiles save --from` and `save-profile --profile` both report through a
  structure carrying one number, the count of applications, so saving a profile that ticks only
  settings says it holds no applications and says nothing about the settings it did write. Both
  languages say it alike, so this is not a translation gap. The repair is one field, and it is
  held by the arbitration recorded in `docs/decisions.md` on 2026-12-15: adding a count to that
  structure adds a key to a machine-readable shape, and whether such an addition raises the
  shape's number is the question that is deliberately not settled. This is now the second thing
  waiting on that one sentence of policy, after the counts of `catalog validate`.
  **Repaired on 2026-12-16**, once that question was answered: the structure carries the count,
  both sentences name both numbers in both languages, and no format number moved. One
  correction to this item as it was first written: the human half never needed the shape change
  at all. Both sentences are rendered from values in scope at the call rather than from the
  structure, so the sentence a person reads could have been repaired at any point while the
  question was open. Filing it behind the arbitration was the mistake, not the arbitration.

- **Closed on 2026-12-22: the store judged what a profile declares, the three other refusals judge
  what it resolves to. Found on 2026-12-16 by the same review.** The store now refuses only what is
  empty whatever the catalog says: a profile with a parent is accepted, and `profiles save --update`,
  which has the catalog, judges and counts what it resolves to. What follows is the item as it stood.
  `check_not_empty` in the profile store reads the
  profile's own entries; the window, `winforge profiles` and `profiles save --update` all read
  the resolved result. A profile that declares nothing itself but inherits a parent that ticks
  something is therefore listed without a problem, loads in the window and is accepted on the
  command line, while the store refuses to write it as empty. The hole predates the settings work
  and is reproduced symmetrically by it rather than widened. Not fixed here because the fix is a
  choice between two rules, not a repair: either the store resolves before judging, which gives it
  a reason to know about catalogs, or the other three stop resolving, which makes a profile that
  only inherits look broken to a person who can see that it is not.

- **Closed on 2026-12-22: the format refusal said "format", singular, for a shape that reads two
  numbers. Found on 2026-12-16 by the same review.** The refusal is a cause of its own, with one
  sentence for a file that has one number and one for a range, in both languages. What follows is the
  item as it stood. The TOML refusal reads "the file is in X format N, and this
  build reads format M". With the profile's number at 2 and its reader accepting 1 and 2, the
  sentence is imprecise where it used to be exact for every shape that borrows it. One message
  pair in two languages, shared by four shapes, so correcting it for the profile means saying
  "reads format M and below" for all of them. Left because it is the message of a refusal nobody
  can reach until a build that writes format 3 exists.

- **The window resolves every saved profile twice to decide whether it is usable. Found on
  2026-12-16 by the same review.** `usable_choice` calls the resolver a second time to read the
  settings, after the flattening has already resolved and discarded them, and each call clones
  every catalog profile into a fresh map. The cost doubles, once per profile in the chooser. Left
  because it is a cost, not a defect, and because threading the resolved value out of the
  flattening touches the window's central data path; it is the kind of change that belongs on its
  own, not in the last hour before a merge.

- **A file with no format number may carry settings, and nothing refuses it. Found on 2026-12-16
  by the same review.** A missing number is format 1 for the TOML files, so a hand-written profile
  that names settings and stamps nothing parses and resolves. That is the forgiving half of the
  decision of 2026-12-07 working as intended, and the number is there to stop an older build from
  misreading a newer file rather than to police a person's own file. It is recorded because it
  means the reader never checks a declared number against the contents it finds, so the two can
  disagree in that one direction without a word.

- **A line reference in prose that carries no citation marker rots in silence. Twelve were found
  stale on 2026-12-16 and repaired.** The citation guard checks the line a marker names and
  nothing else, so a sentence naming three lines has at most one of them guarded and a sentence
  naming none has none at all. Counted the same day: this document holds 134 references of the
  shape `file:line` and 64 citation markers, so most of them are read by a person and by nothing
  else. Of the twelve repaired, two stood beside a guarded reference in the same sentence, three
  were the window assertions of one measurement paragraph, six were a single cluster in the
  renderer's test module that had drifted together by about 260 lines, and one credited one line
  with two assertions that are in fact separate. Every one of the twelve was already stale before
  that day's work, and not one of them failed anything.
  Not closed, and the reason is a cost nobody has measured: marking all 134 means a marker on
  every such sentence, each of which has to be kept unique in its own file and is itself a thing
  that can go wrong. What is cheap instead is the sweep that found these: it reads every
  reference in the document and compares it with the file it names, and it was written for this
  repair rather than committed. Writing it as a seventh step of the gate is the obvious move
  and is not taken yet, because the sweep cannot tell a reference that drifted from one that
  was always approximate, and this document holds both.

- **Two declarations at the same distance looked like an unsettled tie, and were the rule all
  along. Filed on 2026-12-16 as a gap, stated as a rule on 2026-12-17, and no code changed
  either day.** The item used to read: with `shared` ticking an application, `x` unticking it, `a`
  inheriting `["shared", "x"]`, `b` inheriting `["shared"]` and `top` inheriting `["a", "b"]`,
  resolving `a` gives the unticked answer and resolving `top` gives the ticked one, so a second
  branch that merely also inherits `shared` undoes `x`'s override. The answer is that `b` does not
  merely inherit `shared`: `b`'s whole opinion about that application is `shared`'s, and `b` is the
  parent declared last. The entry of 2026-12-17 in `docs/decisions.md` states the rule, shows the
  five-profile graph that breaks every rule which would close this case, and records why what is
  wanted here is not an order at all. What is left of the item, and why it is still listed among
  the gaps, is that the shape surprises a reader even though the answer is right; the warning is in
  the doc comments now: the distance is the shortest path, so a branch can bring a profile
  nearer than it looks, and the branch written last wins at equal distance. The shipped catalog
  cannot produce the shape: no shipped profile inherits more than one parent, and `base` inherits
  none, so it takes a
  hand-written or saved profile inheriting two parents, one of which inherits two.

- **Closed on 2026-12-22: a profile could name the same application twice, and the last line silently
  won. Found on 2026-12-17 while stating the resolution rule.** A profile that names an application,
  a setting or a parent twice is refused, naming it. What follows is the item as it stood. `parse_profile` is a bare deserialization behind
  a format check, and `CoreError::DuplicateApplication` concerns two catalog files rather than two
  lines of one profile, so nothing refuses a file whose `applications` array names an identifier
  twice. Both lines are recorded at the same distance, equal distance writes, so the last one wins
  and carries its own `priority`. The same holds for `settings`, and for a parent named twice in
  `inherits`, where it changes no value. What the rule defines does not reach the case, since two
  lines of one profile share every path and there is no step at which they differ, so the module
  doc states the duplicate on its own, in a sentence addressed to the person writing the file. Refusing the duplicate at read time is the repair and is not taken here:
  it would reject a file that loads today, which needs its own decision about what a reader of an
  older file should see.

- **A profile's own record of which entries it overrides names seven applications and measures
  one. Found on 2026-12-16 while establishing what the diamond repair changes, and the first
  measurement of it was wrong twice over.** `docs/decisions.md` records that `personnel` ticks the
  power-user tools of `base` (PowerToys, Everything, Notepad++, ShareX, WizTree, HWiNFO,
  CrystalDiskInfo) "by overriding the base entries". Measured against the two files: `everything`
  is the only real override, declared unticked in `base` and ticked in `personnel`. `powertoys`
  and `notepad-plus-plus` are already ticked in `base` and are not declared in `personnel` at all,
  so no override is involved. And `sharex`, `wiztree`, `hwinfo64` and `crystal-disk-info` are all
  declared `selected = false` in both files, so for four of the seven the document says ticked
  where the files say unticked. The paragraph matters more than a usual inaccuracy because it is
  this project's record of which entries a diamond can undo, which is exactly what the repair of
  that day changes. Not corrected in that lot, because a correction has to say what the profile
  does tick, and that is a reading of the catalog rather than a rewording.
  The first version of this item claimed three of the seven were declared in neither file. That
  was wrong, and wrong for a reason worth recording: the identifiers were typed from the
  document's prose (`notepadplusplus`, `hwinfo`, `crystaldiskinfo`) instead of read from the
  files, where they are `notepad-plus-plus`, `hwinfo64` and `crystal-disk-info`, so three greps
  matched nothing and the nothing was read as absence. A measurement that cannot tell "absent"
  from "I asked the wrong question" is not a measurement.

- **A machine reader of the receipts list sees no sign, inside the document, of a receipt it
  could not read. Found on 2026-12-17 while repairing the same defect in `uninstall`. Half closed
  on 2026-12-20 by the exit code, and closed the same day by the document.** The entry of 2026-12-20
  on the document saying what it could not read records what reaches a reader and at what price: an
  `unreadable` entry in the envelope, with the path and a typed cause, and no format number moved,
  because an added key does not raise a shape.
  The description below is kept as it was written, since it is what the repair was decided against. `receipts --json` serialises only the receipts that could be read, so until
  2026-12-20 the damage reached the human output and nothing else. Since that date the exit code
  is 1 for an answer that could not read part of its source, which is the second of the two signals
  this item names below, so what remains open is the damage inside the document. A script that lists the receipts to decide what a machine holds would conclude
  that a damaged file simply is not there, which is the mistake the reader's own doc comment in
  `crates/winforge-cli/src/data.rs` says it exists to prevent. The human path was repaired the
  same day, in the entry of 2026-12-17 in `docs/decisions.md`; this surface was left, and it is
  recorded rather than fixed because the shape of the answer is a decision: a count of damaged
  files, a list of their paths, or their causes as well. The cost is higher than it first looked:
  the payload of this shape is a bare JSON array, and an array has no keys, so the damage cannot be
  carried by adding one. It means retyping the value from a list to an object, which is what
  `removals` did when its number rose to 2. That raise is not a side cost but the point, since a
  reader written before the change is required by the contract to ignore a key it does not know,
  and would therefore go on reading a damaged file as a file that is not there; refusing the
  document is one of only two signals that reach such a reader, the exit code being the other,
  which is the one now delivered. Corrected on 2026-12-20: that applies to the paths and the causes, not to a count. The envelope
  is a map, so a third envelope entry holding how many files could not be read is an added key and
  raises nothing. A reader written before the change still ignores it, so the sentence about the two
  signals stands, but the claim that this surface cannot be repaired without a raise does not.
  `resume --list --json` carries the same defect on a bare array of its own, and `install --json`
  carries it on the run payload, so the three are one piece of work and not three.
  Corrected on 2026-12-20, when the work was done: the three surfaces are not these three.
  `install --json` was deliberately left out, because its exit and its document both report the run
  rather than the receipts folder, and the third surface repaired instead was
  `resume --dry-run --json`, which prints a plan and was silent about the damage beside it. The
  sentence above is kept because it is what the repair was decided against.

- **`receipts list` says a receipt could not be read and then says there is no receipt.
  Found on 2026-12-17, fifteen lines from the repair of the same fault in `uninstall`. Repaired on
  2026-12-20, and the same fault was found on `resume` while repairing it.** When every stored file
  was unreadable, the command printed the damage for each file and then printed the "no receipt yet"
  line, contradicting itself in the same run. `resume` and `resume --list` did the same on their own
  sentence, and `resume` was worse: the number of other waiting runs it printed was counted from the
  states it could read, so a damaged state left that number short or wrong with no way to tell which. All three
  now say what could not be read instead of saying there is nothing, and a counted line follows the
  table, the list and the waiting line when only some files are damaged. Fourteen tests pin the
  behaviour, where none did before. The exit codes did not move in that lot: all three still
  reported success, and whether they should was held for Julien, for the reason the item of
  2026-12-03 on a skipped plan's exit code gives. **Answered by him on 2026-12-20, and the exit
  codes moved**: an answer that could not read part of its source is no longer a success. The entry
  of 2026-12-20 on an incomplete answer records what reaches and what does not.

- **A state that becomes unreadable between `resume`'s two reads is reported as taken up by
  another run. Found on 2026-12-20 while repairing the sentences around it.** The branch that
  answers when the wanted state is gone from the second read cannot tell apart a state another
  process took and a state that stopped being readable in between, and it says the first. The
  window is the gap between the scan and the lock, so it is narrow, and the person is told on the
  other stream that a file could not be read, which is how they would notice. It is recorded rather
  than repaired because telling the two apart means the re-read reporting why the state left, and
  that is a change in the engine's scan for a race nobody has met.

- **Nothing removes a settings record.** Each `winforge settings apply` that goes past its question
  leaves one file in `settings-records`, even when no value had to change, so the folder grows for
  as long as the program is used. Moved here on 2026-12-22 from the list of the format freeze.

## Before the first release freezes the on-disk format

The receipt format number was checked with `!=` until 2026-12-07, and is now checked against a
readable range. From the first release that people upgrade across, every serialised shape is
fixed: changing one would tell a reader their history is
unreadable. Until that release the shapes cost nothing to change, and the number has already
been raised once, on 2026-12-03, for exactly that kind of change. So this is not a list of
wishes, it is a list of things that stop being possible on a date. The reasoning is in
`docs/decisions.md`.

Amended on 2026-12-09, after this section was written: GitHub pre-releases numbered
`0.x.y-pre.N` may ship before the freeze, and `v0.1.0-pre.1` was published that day, followed by
`v0.1.0-pre.2` on 2026-12-23. The freeze
itself is untouched, and the decision of that date says so: it still governs the first release
that people upgrade across. What is no longer quite true is "the shapes cost nothing to change".
A build is in the world, and the first shape this project changed after publishing it, the plan
identifier on 2026-12-09, cost a check of what that published binary does with the new form. The
check passed and is recorded beside the decision. The next one may not.

The release this freezes at is v1.0, named above on 2026-12-06. That milestone is this list
and nothing else, which is also the test for whether something belongs here: an item that
changes no serialised shape, no file name and no parsing rule is a gap like any other and
goes to a later release, where it costs the same as it costs today.

The list below was checked for completeness on 2026-12-06, by enumerating the types that
reach a file or a machine-readable output from the code rather than from this document. It
found the list right about what it named, wrong about one count, and short by nine items.
That is what the census found: a tenth item was found afterwards, on 2026-12-06, while
classifying the list rather than while counting it. The list held twenty-two then, and the hand
count below reached twenty-nine before it was replaced by a measurement that says thirty: of the
five added on 2026-12-07, four came from arbitrations rather than
from the census, which is why the census was not wrong to miss them, and the fifth is a
commitment this work itself created and has not answered. The twenty-eighth was added already
closed, because the work that closed a note inside another item created a defect and fixed it in
the same breath, and a defect this work made is worth a line of its own rather than a sentence
inside the entry that caused it. The twenty-ninth was added on 2026-12-08 and is open: it is the
manifest of the offline archive, a file written by this program for somebody else to read.
The thirty-first and the thirty-second were added on 2026-12-15, both open, and both are files the
settings work created: the setting a catalog declares, and the record a settings run writes. They
were added when the command line was given a way to write one, not when the writer landed, which
is one day late and is why the table in `docs/format.md` now has a guard of its own.
The list holds 32 items today <!-- figure: freeze-items = 32 -->: 32 closed <!-- figure: freeze-items-closed = 32 -->,
0 closed in part <!-- figure: freeze-items-partly-closed = 0 --> and 0 open <!-- figure: freeze-items-open = 0 -->.
The last thirteen were settled together on 2026-12-22, some by a repair and the others by writing
down as a property what the program already did. The reasons are in `docs/decisions.md`, entry of 2026-12-22 on what version 1.0 freezes.
The digits are deliberate where this document would otherwise spell a small number out: a figure
written in words cannot be checked against its own marker by anything mechanical, and these four
are the numbers that drifted. Two of the 32 close one part of their item and say so in their own
header, one for the misspellings and one for the JSON reader, so "closed" here means the header
says closed and nothing more. The census of byte shapes and durable files stayed open on its
counts after both of its halves were settled on 2026-12-06. Three files the program writes were in neither its enumeration nor the table in
`docs/format.md`: `receipts/run.lock`, the temporary a profile store writes when it overwrites a
profile, and the temporary of a settings record. The counts were corrected on 2026-12-21, and so
was this sentence, which said before that `run.lock` was missing from the table in
`docs/format.md`. That was true and misleading at once: the table carries only the shapes that
carry a format number, so `run.lock` cannot be in it, and the page names it in the prose above the
table that says what the table leaves out. A sentence in a document about counts going wrong
should not let a reader infer a silence that is not there.

Those four numbers are measured from this section, by
`crates/winforge-cli/tests/documented_figures.rs`, which counts the items by the words their
own headers begin with and fails if the three statuses do not add up to the total. They were
written by hand until 2026-12-14 and were wrong twice: stale by one on 2026-12-08, when the
entry closed by the machine-readable outputs was not counted here as it closed, and wrong again
on 2026-12-14, when the total and the closed count were each short by one. That is the failure
mode a count written by hand has and a measured figure does not. The paragraph above was written
against the hand count, so every total and every ordinal in it is one behind the list.
The corrections are marked where they land.

That guard reads the format page for constant names and never for their values, by design: a
number written in prose must not be able to pin a number in the code, or the page becomes a
second definition of it. The cost of that choice is that a row's number is prose like any
other: when the profile's number was raised to 2 on 2026-12-16, both profile rows of the page
were corrected by hand in the same change, and nothing would have failed had they been
forgotten. What would close
the gap is a guard that reads each row's number out of the constant that row names, which is
the one thing this family of guards has deliberately never done. It is recorded here rather
than opened as an item on the list, because it changes no serialised shape, no file name and
no parsing rule, which is this list's own test for what belongs on it.

- **Closed on 2026-12-07: the resume state declared no format number, and its verb could be
  absent.** It now carries one, required, with its own constant pair starting at 1 rather than
  at 2: the receipt's minimum is 2 because its number had already been raised once, and the
  resume state has no history. The reader copies the receipt's shape, reading the number alone
  before the body, so a state from a later build whose body this build cannot parse is refused
  as a format refusal naming both numbers rather than as a parse error. The duplication of
  those ten lines was chosen over a shared helper, because a generic one would have been longer
  and would have had to touch the receipt reader; a comment in the resume reader says so. The
  refusal is its own `EngineError::ResumeFormat` rather than the receipt's, because the
  receipt's message says "receipt format", which carried the coverage tables from 23 to 24 in
  three places and added one Fluent key to each of the four files.
  `ResumeState::kind` lost its default in the same pass. Three fixtures were rewritten with an
  explicit number, and two were added, one with no number and one with a number above the
  current one.
- **Closed on 2026-12-07: the application file and the profile declared no format number.**
  Both carry one now, and both accept its absence as format 1, which is the forgiving half of
  the decision of that day. The field is optional in the value rather than defaulted, so
  reading an unstamped file and writing it back does not inject a key a person never typed;
  the writers that produce files for people stamp it, which is the window, `save-profile` and
  the legacy importer. A number of 0, or above the current one, is refused. **The cost of this
  route, stated because it is real:** a writer added later that forgets to stamp will silently
  write no number, and nothing catches that. The alternative was to write the number always,
  which would have forced a key into seven goldens that are hand-built values, and which the
  decision of 2026-12-07 ruled out for exactly the reason those goldens exist.
- **Closed on 2026-12-22: `InstallScope` reaches a receipt with no fallback variant, and keeps
  none.** A third scope would be written under a higher receipt number, in the receipts that hold
  it only. The reasons are in `docs/decisions.md`, entry of 2026-12-22 on what version 1.0 freezes. What follows is the item as it stood. It arrived in the frozen shape on 2026-12-07, as the scope on
  `UninstallRecord`. The two options, with what each costs, measured the same day:
  **give it a fallback now**, which the measurement above says compiles on an externally
  tagged unit-only enum, at the cost of a variant that means nothing on a machine, plus the
  permanent promise that no variant of it can ever carry a payload; or **accept it with none**, at the cost that a build which ever
  added a third scope would write receipts that every older build refuses whole, since
  `read_receipt` parses the entry before anything can repair it. Corrected on 2026-12-20, by sending a challenger at this
  dossier rather than at a design: the first branch never cost "a third variant that every match
  on the type must handle", because no `match` on the type exists in production code. It has one
  reader, which gated an elevation refusal by an equality, so the fallback branch would have
  answered "no elevation needed" for an unrecognised scope and launched an uninstaller unelevated,
  with nothing in the suite going red. That reader now matches the scope exhaustively, which is
  recorded in the entry of 2026-12-20 in `docs/decisions.md`, so the branch is no longer the
  dangerous one and the choice is a preference about the permanent promise. What makes this cheaper than
  it looks: the domain is the Windows uninstall registrations, so a third value would mean
  Windows grew a third place to register one.
  **That premise was measured wrong, and corrected on 2026-12-17.** `UNINSTALL_ROOTS` in
  `crates/winforge-detect/src/windows.rs` holds **three** rows, not two, and they map
  **many to one**: two `LocalMachine` rows, one per bitness, both become `Machine`, and one
  `CurrentUser` row becomes `User`. `Hive` itself, declared in
  `crates/winforge-core/src/detection.rs` and not in the detect crate, has three variants
  including `ClassesRoot`, which the scope guard refuses outright. So there is no one-to-one
  mapping and the domain is not closed by Windows: a third scope would not need a new hive, only
  a registration this product decides to record differently, which the `msstore` route already
  shows by installing per account with no uninstall registration at all. What makes it not free: that is a prediction about Windows, and the freeze is the one
  place where a wrong prediction cannot be taken back. Two of the eleven went each way on
  2026-12-06, so there is no settled habit to follow. This is on the list rather than decided
  because the list is where a commitment that cannot be undone waits for an answer.
- **Closed on 2026-12-07: a removal reported less than the program had read.** `UninstallRecord`
  gains two raw-fact fields, the install scope and the folder the registration publishes as
  `InstallLocation`, both copied off the matched registration and never inferred. Both are
  optional, and their absence is a fact rather than a gap in the file: a package-manager
  removal matched to no registration has no scope to report, and many registrations publish no
  install location at all. That is the opposite of the three defaults closed above, which hid a
  missing value behind a plausible one; here the doc comments say what absence means, and the
  reader is not asked to guess. `InstalledPackage` gains the install location too, which the
  recency-rule item further up this document correctly says is not a format change: its serde
  derives are unused and the only consumer of `installed_packages` is `snapshot`.
- **Closed on 2026-12-07: a removal that needs an elevated process ran and failed instead of
  being refused.** The refusal is now decided before anything starts, from the scope recorded in
  the receipt, and `RemovalBlocker` gains `NeedsElevation` with its sentence in both languages.
  Two details are deliberate. The flag is **passed in**, from `Services::elevated`, rather
  than read by calling `is_elevated()` at the removal site: a refusal that asks the process
  token is a refusal no test can reach, and four tests now exercise the rule, two reaching the
  refusal and two proving it does not fire. `ExecutorOptions::elevated` carries the same fact
  but no removal path goes through the executor: the one production call of `remove_entry` is
  in the command line, and the window has no removal path at all, which is also why the new
  reason needed no key in the window's own Fluent files. And a record with no recorded scope is **not** refused: nothing proves it
  needs rights, so the removal runs and reports its own failure rather than being blocked on a
  guess. A machine-scoped Windows Installer removal, quiet command or package-manager removal
  is what needs elevation; `Manual` and `None` are never run.
- **Closed on 2026-12-07: the format check could not say "readable but older".** The repair is a
  field that expresses a minimum rather than an equality, and it is `MIN_RECEIPT_FORMAT`.
  Already written down above, with its reasoning.
- **Closed on 2026-12-07: `Receipt::format` had a serde default, so a file that never declared a
  format read as the current one.** The default is removed, and a receipt with no `format` is
  refused naming the field. Already written down above.
- **Closed on 2026-12-22: which fields a catalog file omits at their default value.** What is
  promised is the meaning of an absent key, its documented default, which never changes under one
  number, and a test reads a minimal file for it. Which keys the writer leaves out is not promised.
  What follows is the item as it stood. Only optional and list fields are left out when they are
  empty and, since 2026-12-22, the description of a profile; a boolean is written even when false
  and a priority is written even at its default of fifty. So a reader cannot take the absence of one of those fields as "this build did not
  know about it", and a later build that started omitting a default would change the bytes of
  every file without changing any value. Noticed on 2026-12-06 while pinning the goldens, which
  now record the rule as it stands.
- **Closed on 2026-12-22: four internally tagged enums reach a file with no fallback variant, and
  keep none.** Each drives an action, so an unknown value is refused, and a build that adds one
  raises the number of the files that hold it. `crates/winforge-core/tests/frozen_variants.rs` pins
  every such list with the numbers it depends on. Two more reach a receipt by type than this item
  counted: `UpdateGap`, through a skipped outcome, and `RegistryView`, since the same day, through
  the uninstall record. The reasons are in `docs/decisions.md`, entry of 2026-12-22 on what version 1.0 freezes. What follows is the item as it stood. Two through a file
  that records a run: `OperationOutcome` and `UninstallMethod` in a receipt entry. Two more
  through a catalog file, which this program reads and also writes: `EnvironmentRestriction`
  and `SourceSpec`. An older build reading a file that holds a variant added later passes
  whatever format check exists and then fails to parse, and the person is told their history
  is unreadable. Internally tagged means a fallback is free to add today and cannot be added
  usefully once the shapes are frozen. Corrected on 2026-12-06: this bullet said seven, three
  through a run file and four through a catalog file. The other three, `ResumeReason`,
  `DetectionRule` and `UrlResolver`, gained a fallback that day and are no longer in the
  count. The four that remain are held back on purpose, because the arm a fallback forces is
  a product choice rather than a mechanical one.
  Measured on 2026-12-05 by listing every `#[serde(tag = ...)]` in the workspace: sixteen, of
  which four carry a fallback (`DetectionObstacle`, `DetectionFailure`, `DetectionBlocker`,
  `SkipReason`) and twelve do not. Recounted on 2026-12-06, after the typed cause landed:
  twenty-one, of which nine carry a fallback and twelve do not. The five added that day
  (`FailureCause`, `AcquisitionRefusal`, `StartRefusal`, `PostRunDetection`, `IoFailureKind`)
  all carry one, so the twelve without a fallback are the same twelve. The workspace held a
  tenth `#[serde(other)]`, on `WhatRan`, which is externally tagged and therefore not one of
  the twenty-one. Measured again on 2026-12-06, after the five fallbacks of that day, by
  counting the enums outside test code that carry `#[serde(tag = ...)]`, internal or
  adjacent: still twenty-one, now twelve with a fallback and nine without, an exact swap of
  the earlier nine and twelve. The workspace now holds fifteen `#[serde(other)]`, counted with
  comments and string literals stripped: the twelve above plus three on externally tagged
  unit-only enums (`HiveScope`, `InstallerFamily` and `WhatRan`), so `WhatRan` is no longer
  the only one outside the twenty-one. The next sentence is the 2026-12-06 reading before
  those fallbacks. Of the twelve then without one, seven reached a file (the four the bullet
  above now names, plus `ResumeReason`, `DetectionRule` and `UrlResolver`, which gained a
  fallback the same day) and the other five reach `--json`: `OperationReason` and `UpdateGap` in a plan, `DetectionOutcome`
  in a list or status entry, `UpdateOutcome` in a status entry, `Problem` in the output of
  `catalog validate`. None of the twelve reaches neither. The 2026-12-05 wording claimed two
  reached `--json` and that the rest reached nothing, which was wrong about three of them:
  that census read the enum declarations and never the payload types the commands print.
  Corrected on 2026-12-06 by reading the `--json` payloads. The two counts in the first draft
  of this bullet did not add up either, which is how the catalog four were found.
- **Closed on 2026-12-22, and in part on 2026-12-07: the resume state is version checked, and its
  verb keeps no fallback.** A verb this build does not know is refused, and a build that adds one
  raises the number of the states that hold it. What follows is the item as it stood. What was true until that day, and is kept as the record: `read_resume`
  was a bare call to a shared `read_json` helper, which no longer exists,
  `ResumeState` declared no format field, and `ResumeReason` was internally tagged with no
  fallback variant. This is the file most likely of all of them to be read by a different
  build, because it exists precisely to be picked up after a restart, and a restart is when a
  build gets upgraded. Measured by reading the code on 2026-12-05. Partly repaired on
  2026-12-06: `ResumeReason` now has a fallback, so an older build picks up a resume state
  written by a newer build instead of calling it unreadable. What is not fixed is the part a
  later reader will need. A resume state carries two enums, and the other one,
  `OperationKind`, has no fallback and is held back because a receipt reaches it, so a state
  written by a build that added a third verb still refuses to parse. A test records this,
  `a_resume_state_with_an_unknown_verb_still_refuses_to_parse` in
  `crates/winforge-engine/src/receipts.rs`. The missing format field was closed on
  2026-12-07, in the closed item near the top of this list, not below this one.
- **Closed on 2026-12-22: eleven externally tagged enums reach a file, and each is frozen twice
  over.** The ones that drive an action keep no fallback, under the rule of the item above on the
  internally tagged ones. `ExitClass` gained one, `unknown`, because it explains a failure and
  drives nothing. What follows is the item as it stood. An externally
  tagged unit-only enum is written as a bare string, so it carries two constraints at once. A
  variant added later is an unknown string that an older build refuses, which a `#[serde(other)]`
  fallback does fix and, since 2026-12-06, two of the ten have it: `InstallerFamily` and
  `HiveScope` gained one that day, and the other nine still have none; and no variant can ever
  carry a payload, which a fallback does not fix. For these eleven the first constraint is the live one; the second only
  becomes visible once a fallback is added, and `WhatRan` is the single place in the product
  where it bites today, which its own doc comment states. That sentence is the reading
  before the two fallbacks of 2026-12-06; the second constraint is now a live commitment in
  three places rather than one, `WhatRan`, `InstallerFamily` and `HiveScope`, and a fallback
  does not lift it: no variant of any of the three can ever carry a payload. For a hive scope
  and an installer family the promise is cheap, since both are bare names, but it is
  permanent and is written down here as such. Measured on 2026-12-06 against
  `serde_derive`: `#[serde(other)]` does compile on an externally tagged unit-only enum and
  does catch a future unit variant, while a future variant carrying a payload arrives as a map
  and fails the generated `unit_variant` call whatever the fallback says.
  The eleven: `OperationKind` and `SourceKind` in a receipt entry,
  `OperationKind` again in a resume state, `ExitClass` inside a failed outcome,
  `UnattendedObstacle` inside a skipped one, and `PathRoot`, `InstallerFamily`, `HiveScope`,
  `RegistryView`, `DependencyKind` and `Environment` in a catalog file, and `InstallScope` in
  a receipt entry since 2026-12-07, which is the eleventh and the correction to this count.
  Two more are unit-only and reach only `--json` (`RemovalStatus`) or nothing at all (`Hive`,
  which carries a derive it does not need). `InstallScope` was in that second group until
  2026-12-07 and the claim that it reached nothing at all was true when it was written.
  **What the format freezes is what a reader accepts, not what a writer emits today.**
  `UnattendedObstacle` is the case that makes the difference visible: it reaches a receipt
  through `OperationOutcome::Skipped { reason: SkipReason }` and
  `SkipReason::CannotRunUnattended { obstacle }`, so any reader of the format must accept it,
  although no production code constructs a skipped outcome, so nothing writes one today. A
  census of writers would miss it, and after the freeze the reader is what cannot change.
  The 2026-12-05 wording named three of the ten. That came from a census run on
  `#[serde(tag = ...)]`, which by construction cannot see an externally tagged enum. The
  first correction, on 2026-12-06, replaced it with a field walk that stopped at the
  outcomes a writer builds, and so moved `UnattendedObstacle` out of the file format, where
  the 2026-12-05 wording had put it correctly. Corrected again the same day by walking every
  variant of every written type, writer or not. Two censuses in two days made the same kind
  of mistake: each used a filter narrower than the claim it supported.
  `DetectionObstacle` used to be named here and in
  `docs/decisions.md` as a fourth; it is internally tagged (`detection.rs:341`) and already
  carries a fallback, so it is not frozen that way, and that correction of 2026-12-05 stands.
  Measured the same day: `#[serde(other)]` does work on an externally tagged unit-only enum,
  so the fallback repair is the same one everywhere and the serde documentation's "internally
  or adjacently tagged" is narrower than what the derive accepts.
- **Closed on 2026-12-07: three fields on disk could not tell a missing value from a real
  one, and `ResumeState::kind` was the fourth, closed later the same day.**
  Closed by removing three serde defaults: a receipt with no `format`, an entry with no `kind`
  and an entry with no `digest_verified` are each refused, and the message names the field.
  Those are not the same three the body below counts. The body counted `ReceiptEntry::kind`,
  `ReceiptEntry::digest_verified` and `ResumeState::kind`, with `Receipt::format` as the item
  above it. `ResumeState::kind` was the fourth, and it belonged to the second pass of this work
  rather than to the first, where it was closed later the same day: its serde default in
  `crates/winforge-core/src/plan.rs` is gone, an absent verb is refused naming the field, and
  the test that asserted it read as an install now asserts the refusal. The comment there no
  longer claims a state predates the field; the reason written in its place is the one that
  holds, that guessing a verb would rebuild the plan with the wrong planner and run a different
  operation than the one that was stopped. This bullet was its only record on the list while it
  was open, which is why the head named it rather than reading as closed.

  The decision rests on a measurement of 2026-12-07: no receipt written by this program exists
  anywhere, so there is no file the defaults protected. `digest_verified` gets no third
  state: the field is simply required, and `artifact_sha256` present with `digest_verified`
  false still means a digest computed with nothing to check it against. The text below is kept
  as the record of why, and describes the code as it was on 2026-12-06.
  `Receipt::format` is the one above; two more are the same defect one level down. `ReceiptEntry::kind` defaults
  to an install, and the comment that justifies it (reading a receipt written before updates
  existed) describes a case the equality check then in `read_receipt` rejects only in part: the check
  rejects a file that declared an older number, and does not reject a file that declared no
  number, because `Receipt::format` carried a `default_format` serde default
  (line 46 of the core crate's receipt module before 2026-12-07), which read an absent field as the current format
  (the second item on this list). A file written before updates existed is exactly the file
  likeliest to have no format field, so for that file the entry default fires on precisely the
  case its comment describes. The default therefore fires on a file with no format field,
  which the serde default made indistinguishable from a current one, and it silently calls the
  entry an install, on the very field that decides whether removal runs an uninstaller. The
  mechanism was stated backwards until 2026-12-06: the parse of the whole receipt,
  `let receipt: Receipt = read_json(path)?;`, came first and the check ran after it, so the
  order was itself a new item on this list, near the end of it, closed on 2026-12-07.
  `ReceiptEntry::digest_verified` is a bool defaulting to false, and its own doc says false
  already means both "not pinned" and "written before this existed".
  `ResumeState::kind` is the third, with the same default as the receipt's. Found on
  2026-12-06.
- **Closed on 2026-12-07: the catalog and the profile files carried no version field at all.**
  Both declare one now and both accept its absence as format 1, which is written up with its
  cost in the closed item near the top of this list. The text below is kept as the record of
  why, and describes the code as it stood on 2026-12-06. Neither `Application`
  nor `Profile` declares one, and nothing checks one. This is the resume state's defect in a
  whole second family of files, and the argument the resume-state item makes is stronger
  here: the overlay catalog is a per-user folder that survives upgrades, `--catalog` points
  anywhere, and `profile.toml` is the portable artifact the product is sold on, written by
  two separate code paths and meant to be handed to somebody else. Adding the field later is
  free, because nothing refuses an unknown key; adding the check later is not, because the
  builds that would have to perform it are already on the user's machine. Found on
  2026-12-06.
- **Closed on 2026-12-07 for the misspellings: two of the five spellings `Environment`
  produced were misspelt product names. The `kebab-case` against `snake_case` inconsistency
  is kept on purpose and is not closed, because three of the five spellings that rule
  produces are right.**
  A catalog file says `environment = "windows-sandbox"` today, which reads well. The same rule
  turned `VMware` into `v-mware` and `VirtualBox` into `virtual-box`, and on 2026-12-06
  `v-mware` was in four shipped catalog files, out of the twenty-eight environment
  restrictions: eighteen `windows-sandbox`, five `hyper-v`, four `v-mware`, one `virtual-box`.
  Measured on the shipped catalog on 2026-12-06. So this is not only an inconsistency of
  style. It is a name no vendor spells that way, written into files the freeze would make
  permanent, and the files that hold it would have to be rewritten by whatever repair is
  chosen. Found on 2026-12-06.
  Closed on 2026-12-07 by two serde renames, `vmware` on `VMware` and `virtualbox` on
  `VirtualBox`, with `kebab-case` kept on the enum so `physical-machine`, `windows-sandbox` and
  `hyper-v` do not change, and by rewriting the seven data lines that carried the old
  spellings: five in `catalog/apps/` (`ldplayer`, `sandboxie-plus`, `wifi-analyzer`, and two
  in `windows-sandbox`) and two in the `application-registry.toml` test fixture. The figures
  above stay as the record of why.
  One behaviour does change, by design. The enum carries no `#[serde(alias = ...)]` and no
  unknown-value fallback, so a per-user overlay catalog a person already wrote with the old
  spelling is refused rather than migrated. That is the rule stated above the environment
  rows: the freeze binds what a reader accepts, not what a writer emits. Measured on
  2026-12-07, before the rename, so the cost is on the record: the per-user configuration
  folder `C:\Users\<user>\AppData\Roaming\WinForge` does not exist on the development
  machine, and the repository has no remote, no tag and no release, so no overlay catalog
  carrying an old spelling exists anywhere to be refused.
- **Closed on 2026-12-22: several string forms are the format, and `docs/format.md` says so.** They
  are accepted as they are, and widening one raises the number of the files that hold it. What
  follows is the item as it stood. The timestamp and date fields
  are `jiff` types, so that crate's output becomes the file format. `PlanId` is a
  `YYYYMMDDTHHMMSSmmmZ` string (since 2026-12-09, three digits of milliseconds and no dot, 19
  characters; it was `%Y%m%dT%H%M%SZ`, to the second, before) that is also the name of the receipt file, of the resume file and
  of the log folder, and the resume scan keys off that suffix, so it is a file-naming
  contract as well as a field. The run lock (`run.lock` in the receipts folder, one run at a
  time per account, see the entry of 2026-12-09 in `docs/decisions.md`) is a file of that
  folder that is not a plan identifier, and the resume scan skips it because it keys off the resume suffix. Since 2026-12-09 it is also validated when read, with the
  charset rule only (ASCII letters and digits, `-` and `_`, not empty), so that a later build
  that adds milliseconds as digits (no dot) or a `-N` suffix still reads; a wider rule would have to raise the
  receipt and resume formats. `AppId`, `Category` and `ProfileName` validate on the way in
  (64 bytes, lower-case ASCII, digits, `-` and `.`, no separator at an edge) and `Priority`
  is a hard range of 1 to 1000, so a file written by a build with looser rules is a parse
  error in an older one, which is the failure the fallback item exists to prevent.
  `artifact_sha256` names its algorithm in its own field name, so a different digest later
  means a second field beside it for good. Each of these is cheap to accept on purpose and
  impossible to revisit after the freeze. Found on 2026-12-06.
- **Closed on 2026-12-22: nothing pinned the serialised shape of anything, and now every numbered
  file has its fixtures.** The work was done on 2026-12-06 and with each file added since; what the
  item still held open were the carve-outs of the exit condition, answered the same day. Every
  round-trip test built a value in Rust and compared it against Rust, so renaming a field,
  changing a `rename_all` or changing a tag key changed both sides at once and every test still
  passed. Settled in large part on 2026-12-06: committed files now pin the receipt and the resume
  state, written through their real writers and compared as bytes; the catalog application file,
  the catalog profile and the portable profile, with our own header as bytes and the body as a
  parsed value; the file-name scheme; that an unknown field is ignored in every shape; that a
  receipt of a higher format is refused naming both numbers; what the reader makes of a whole
  receipt a later build could have written, for each of the ten types that carried a fallback on
  that day; and a tree left by the previous product, read through the importer. That fixture
  exercises ten unknown values, nine internally tagged `kind` tags and `WhatRan`'s bare string,
  counted in the file on 2026-12-06.
  The five fallbacks added later the same day are not in a receipt, so that fixture cannot cover
  them, and their cover was built in two pieces. Four of them reach a catalog file and are
  covered by two hand-written fixtures committed with them, `unknown-values-application.toml` for
  `InstallerFamily`, `HiveScope` and `UrlResolver` and `unknown-values-detection-application.toml`
  for `DetectionRule`, both read through `parse_application` and therefore through the `toml`
  deserialiser rather than `serde_json`, which no earlier fallback test exercised. `ResumeReason`
  reaches a resume state, which had no such file of its own when the five landed and was covered
  by tests in `plan.rs` and `receipts.rs` only. That gap was worth closing before the freeze,
  because the resume state is the file most likely of all of them to be read by a build other
  than the one that wrote it, and it was the one file of the three whose later-build shape was
  pinned by nothing on disk. It was closed the same day by `resume-from-a-later-build.json`,
  hand-written like the receipt's: an unknown `reason.kind` carrying payload fields this build
  has no field for, next to an unknown field at the top level and a verb this build does know.
  `a_resume_state_a_later_build_could_have_written_reads_with_its_reason_set_aside` pins that the
  file reads, that the reason comes back as the fallback, that the other five fields survive, and
  that `scan_resumes` puts it in `pending` and not in `unreadable`, where the program would tell
  the user an interrupted run is damaged when it is only newer. Measured on 2026-12-06 by listing
  `crates/winforge-engine/tests/fixtures/`.
  The directory names and the file extension of the catalog were already pinned by committed
  bytes before any of this, and finding that out cost a lot of work that then had to be
  narrowed. The shipped catalog is the repository's own `catalog/` directory, embedded as it is
  by `crates/winforge-core/src/catalog/embedded.rs:38` and walked with the same three constants, <!-- cite: crates/winforge-core/src/catalog/embedded.rs = #[folder = "../../catalog"] -->
  so changing one of them empties it: measured on 2026-12-06, fifteen tests red for the
  applications directory, five for the profiles directory and fourteen for the extension. A grep
  over the test fixtures had said the opposite, because the data a product ships is a committed
  fixture too and that search never looked at it. What was missing is narrower, and was closed
  the same day: `read_directory` calls `read_dir` and filters by extension, which is a different
  traversal from the embedded one, and the only committed tree that reached it carried
  applications alone. `catalog-tree/` carries both now, and
  `a_committed_profiles_directory_is_found_by_the_filesystem_reader` reads it from its root
  without naming any one of the three. With its profile file replaced by the word `garbage` the
  test turns red, so the bytes are read and not merely present.
  The two hand-written later-build fixtures carried their unknown fields for nothing until
  2026-12-06. Both tests said in a comment that an unknown field at the top level, and one
  inside an entry, are ignored, and neither asserted anything about them: deleting all three
  fields from the two committed files left the suite at nine passed and none failed, measured by
  hand. The fields are load-bearing now. Each test parses its committed file as plain JSON
  first and refuses to go on unless the unknown field is there, naming it in the message, and
  only then hands the file to the production reader. Deleting any one of the three turns a test
  red. What the tests still say nothing about is what becomes of an unknown field after
  parsing, because whether it should be dropped or carried through is on the list above and is
  not settled.
  One reader had never been handed a committed byte at all, and it is the one that reads the only
  file this product reads back without having serialised it: winget's captured upgrade output.
  `decode_output` (`crates/winforge-engine/src/updates.rs:357`) chooses between a UTF-8 byte order <!-- cite: crates/winforge-engine/src/updates.rs = pub fn decode_output -->
  mark, UTF-16 LE and UTF-16 BE, and the committed capture reached `parse_offers` through
  `include_str!`, which skips the decoding entirely; its three branches were exercised only
  against byte vectors built in Rust. Four captures of the same text are committed now, plain,
  with a UTF-8 mark, UTF-16 LE and UTF-16 BE, each read with `fs::read` and pushed through
  `decode_output` and then `parse_offers`, and the four must decode to one string and give the
  same three offers. Measured on 2026-12-06, and the measurement is worth keeping: breaking
  either decode branch leaves the offers green, because `clean_line` strips the control
  characters the mangling leaves behind and the same three rows still parse out. So a decoding
  regression is caught by the equality of the decoded text and by nothing else, and the offers
  are not sensitive to it. The `> ` line our own runner writes is pinned as something the parser
  steps over and not as a format: nothing compares it to what `ProcessSpec::display` prints,
  because that text is not a decided format. No single change to `parse_offers` was found that
  turns the header test red, because the header is refused twice over, by the wanted-identifier
  test and by the field count, and the test says so. This settles nothing that the byte order
  mark item below asks: that item is about the readers that hand bytes straight to a parser, and
  this one strips the mark on purpose.
  The last writer with no committed golden was the window's own save path.
  `crates/winforge-gui/src/app.rs:2523` hands the selection to the profile store, which builds and serialises it, and the test beside it <!-- cite: crates/winforge-gui/src/app.rs = fn save_profile( -->
  wrote a profile and read it back in one process, so a licence header added at that call site, or
  an extra key, or a different serialiser call, kept every test green while the file on disk
  changed shape. `crates/winforge-gui/tests/fixtures/saved-selection/profile.toml` holds the bytes
  that site writes for a known selection, and the test compares the two texts line by line,
  leaving out the `name` assignment because it carries a timestamp and the `description`
  assignment because it comes from a locale, both found by key and never by line number. Measured
  on 2026-12-06: prepending the licence header inside `write_profile` reddens that test and
  nothing else, thirty-five passed and one failed, and the round-trip test beside it stays green,
  which is the whole reason the golden exists. Two limits are written on the test itself: the
  comparison goes through `str::lines()`, so a missing final newline is not caught, and the
  golden's own licence footer is stripped before comparing, because the window writes none.
  What stays open is written in the carve-outs of the exit condition above, and one thing is worth
  naming here: a golden produced by the build it tests proves that the build reproduces itself,
  not that the shape is right. It catches drift from this day on, which is what the freeze needs,
  and it is the reason the fixtures of a later build and the higher-format file are hand-written
  instead. Found on 2026-12-06, settled the same day.
- **Closed on 2026-12-07: the machine-readable outputs carried no version, and exactly one of
  them carried the receipt's.** All twelve `--json` payload shapes now print an object whose
  first key is `format`, with the payload under one named key, and the number versions that
  payload shape alone. Eleven start at 1; the removal's starts at 2, because its shape changed
  from a bare array to an object after the number already existed, and a number that stays
  still through a shape change teaches a reader that the number means nothing. Six outputs
  printed a bare array, and a field cannot be added to an array, which is why the envelope
  covers all twelve rather than those six, and why the three of them that no test reads are
  right by construction instead of by review. `install --json` stopped sharing a shape with
  `receipts show --json` in the same pass: one is a stored receipt, the other is the outcome of
  a run, and the run nests the receipt and the resume state. That leaves three `format` keys at
  three levels, each versioning its own shape, which the nesting is what disambiguates. The
  resume state is embedded whole, so this output pins its content shape too; that costs nothing,
  because the resume file already pins the same shape on disk, and the file's *name* stays
  deliberately unpinned. The text below is kept as the record of what was true until that day.
  That one output did carry the receipt's own `format` field; the other machine-readable
  outputs, which print a plan, a query result or a profile, carried no version at all.
- **Closed on 2026-12-06: the failure detail in a receipt was untyped English, and the typed
  cause beside it was new.**
  Settled on 2026-12-06 rather than left open. `OperationOutcome::Failed` now carries a
  required `cause: FailureCause` next to its `detail: String`: the reason as data, internally
  tagged, with a fallback variant, built at every one of the engine's failure sites. The free
  text stays for the log and is no longer the only thing a reader has. This had to be settled
  before the date and not after, because `OperationOutcome` has no fallback variant of its
  own, so a typed `Failed` could not have been added beside the old one later without
  breaking every older reader. The rendering followed the same day: both interfaces now word
  every variant of the cause and of the four types it carries, in both languages, 39 keys per
  interface per language, and neither shows `detail` any more, so the free text reaches the
  log and nothing else. **Nothing on this item is open.** Moved onto this list on 2026-12-06,
  when the window's rendering of the raw detail was moved off it as a gap that costs the same
  after the freeze; that gap is still there, through `cause-detection-other`, and is written
  down with the others.

- **Closed on 2026-12-22: five byte shapes reach a disk, six durable files carry one, eight durable
  files are written, and four temporary names, a ninth through a twelfth, are written on one save or
  another.** Both halves were settled on 2026-12-06 and the counts corrected on 2026-12-21. The
  scope is the receipts folder and the catalog and profile folders. The counts in this header were
  corrected on 2026-12-21, and what they were before is in the paragraph at the end of this item,
  with how they came to be wrong. The five shapes: a receipt and a resume
  state are JSON
  through `write_json_durably`; a catalog application file and a catalog profile file are TOML with our
  header, both through the same `write_entry`, and both reachable in production only from the
  legacy importer; and a portable `profile.toml` is the same `Profile` type written *without*
  the header, from three call sites (`crates/winforge-cli/src/save.rs:234`, <!-- cite: crates/winforge-cli/src/save.rs = profile_to_toml(&profile).map_err(CliError::ProfileSerialize) -->
  `crates/winforge-engine/src/profile_store.rs:314`, which the window reaches through the profile store, <!-- cite: crates/winforge-engine/src/profile_store.rs = profile_to_toml(profile).map_err(|error| StoreError::Serialize { -->
  and `archive.rs:88` of the command line, which writes the profile of an offline archive). So `Profile` is the one type with two shapes, and that
  claim survives only while shapes are counted, not files. The sixth file carrying a serialised
  shape is `<plan_id>.resume.json.done`, and it is a file rather than a shape:
  `mark_resume_taken_up` (`crates/winforge-engine/src/receipts.rs:406`) *renames* the resume <!-- cite: crates/winforge-engine/src/receipts.rs = pub fn mark_resume_taken_up -->
  file instead of writing a new one, on purpose, so that the list stays readable for anybody who
  wants to see what was left. Its bytes are therefore the superseded resume state, shape two of
  the five, and a reader that went by contents could not tell the two apart. A plan that freezes
  four shapes leaves one free to move and the marker's name unpinned.
  The seventh file written is deliberately not on this list: the per-operation log, one text
  file per application under `logs/{plan_id}/{app_id}.log`
  (`crates/winforge-engine/src/receipts.rs:140`, used from <!-- cite: crates/winforge-engine/src/receipts.rs = pub fn log_relative_path -->
  `crates/winforge-engine/src/executor.rs:482`). It has no serialised shape, only an encoding <!-- cite: crates/winforge-engine/src/executor.rs = let log_relative = log_relative_path -->
  question, and that question is harder than any on this list. It is named here so that leaving
  it out stays a decision. Its contents are that encoding question, but its *path* is already
  part of the format: `crates/winforge-engine/tests/fixtures/receipt-golden.json:36` holds <!-- cite: crates/winforge-engine/tests/fixtures/receipt-golden.json = "log": "logs/20261203T100000Z/alpha.log" -->
  `"log": "logs/20261203T100000Z/alpha.log"`, a frozen receipt field. The earlier sentence that
  it has no serialised shape to freeze was wrong about the path. Both halves are pinned now.
  The receipt field is, byte for byte, and the writer that fills it is compared against that
  field: `the_golden_receipt_file_is_the_source_of_truth_for_the_log_path_layout`
  (`crates/winforge-engine/tests/format_fixtures.rs:843`) reads the golden, finds the one entry <!-- cite: crates/winforge-engine/tests/format_fixtures.rs = fn the_golden_receipt_file_is_the_source_of_truth_for_the_log_path_layout -->
  that carries a log, and asserts that `log_relative_path` still produces that string, so
  changing the layout in the writer turns it red. Two hard-coded copies of the layout survive in
  tests, at `crates/winforge-engine/tests/format_fixtures.rs:198` and <!-- cite: crates/winforge-engine/tests/format_fixtures.rs = installed.log = Some(format!("logs/{PLAN}/alpha.log")); -->
  `crates/winforge-engine/tests/receipts.rs:72`; both build a value rather than check one, so <!-- cite: crates/winforge-engine/tests/receipts.rs = log: Some(format!("logs/20261202T210000Z/{id}.log")) -->
  they would move with a rename and are not what holds the layout. Closed on 2026-12-06 in
  commit 2ba3b30. The sentence here before that said nothing called `log_relative_path` and
  asserted its output, and that it was the same shape of risk as the resume suffix two items
  below; the resume suffix turned out to be guarded too.
  The offline archive adds a third temporary name, written once per archive:
  `artifacts/manifest.json.tmp`, which `write_manifest` renames to `manifest.json` and which
  a failed pack removes with the rest of what it created.
  The eighth and ninth names are ones that nothing on this list enumerated. `write_json_durably`
  (`crates/winforge-engine/src/durable.rs:53`) writes `path.with_extension("json.tmp")` on <!-- cite: crates/winforge-engine/src/durable.rs = let temporary = path.with_extension("json.tmp") -->
  **every** successful save and then renames it into place, so bytes always reach the disk under
  `<plan_id>.json.tmp` or `<plan_id>.resume.json.tmp`. The name survives when the process dies
  and also when the rename itself fails, because the error path of the rename at
  `crates/winforge-engine/src/durable.rs:60` returns <!-- cite: crates/winforge-engine/src/durable.rs = std::fs::rename(&temporary, path).map_err(|error| EngineError::io(IoAction::Save, path, error)) -->
  without removing it, and nothing else ever does. That is what makes it notable: the download
  path cleans up its own `.part` file on every failure path
  (`crates/winforge-engine/src/download.rs:474`, `:482`, `:492`), so the product is inconsistent <!-- cite: crates/winforge-engine/src/download.rs =             let _ = fs::remove_file(&partial); -->
  with itself rather than simply careless. Both scanners ignore the temporaries today, the
  receipts listing because it filters on the `json` extension and the resume scan because it
  filters on the `.resume.json` suffix, so they are harmless; they are named here because the
  exit condition asks for the file names to be pinned and these were missed by two items at once.
  Six files carry a serialised shape, but the two temporaries carry a complete receipt and a
  complete resume state, shapes one and two, so counting the files that can hold a serialised
  shape gives eight.

  **Three more files were found on 2026-12-21, and the counts above are the corrected ones.**
  The eighth durable file is `receipts/run.lock`, which `acquire_run_lock`
  (`crates/winforge-engine/src/run_lock.rs:62`) creates in the receipts folder and which nothing <!-- cite: crates/winforge-engine/src/run_lock.rs = let path = receipts_dir.join(RUN_LOCK_FILE); -->
  ever removes: the lock is released by a `File`'s `Drop`, and releasing a lock is not deleting a
  file. It is counted here even though **no byte is ever written into it**: the handle is opened
  with `truncate(false)` on purpose and nothing writes through it, so the file is permanently
  empty. A zero byte file counts on this list for the same reason the taken-up marker counts: this
  list has been counting names that exist on disk, not calls that write bytes, since the marker was
  added to it. Its name is already held by tests rather than by this document, at
  `crates/winforge-cli/tests/cli.rs:3474`, which asserts the receipts folder holds nothing but it. <!-- cite: crates/winforge-cli/tests/cli.rs = "run.lock" -->
  The eleventh name is the temporary a profile store writes when it **overwrites** a profile,
  built at `crates/winforge-engine/src/profile_store.rs:484` as <!-- cite: crates/winforge-engine/src/profile_store.rs = let temp = stored.folder.join(format!( -->
  `profile.toml.<pid>-<millis>.tmp`. That is a pattern and not a name, so it cannot be pinned the
  way `run.lock` and `.resume.json.tmp` can, and the exit condition of this item is met for it the
  way it is met for the upgrade log this list puts out of scope: by saying what the pattern is
  rather than by freezing a string nobody can predict. It is written on an overwrite only, because
  the other write path of that same store, `write_new`, opens the final name directly with
  `create_new(true)` and syncs nothing, where the overwrite path writes a temporary, syncs it, and
  renames. **That is the better example of this product arguing with itself than the one above**:
  not two different subsystems treating a temporary differently, but one store writing the same
  file name in the same folder two ways, one atomic and durable and one neither. The temporary is
  also removed on every failure path of the overwrite, like the download's `.part` and unlike
  `.json.tmp`.
  The twelfth name is the temporary of a settings record. `write_json_durably` has **three**
  callers in production, not the two this item has been describing: the receipt, the resume state,
  and `write_record` at `crates/winforge-engine/src/settings.rs:424`, so a settings run also <!-- cite: crates/winforge-engine/src/settings.rs = write_json_durably(path, record)?; -->
  writes `<plan_id>.json.tmp`, in the settings records folder rather than beside a receipt, and
  writes it repeatedly: once before the registry is touched, once after each setting and once at
  the end. Whether that folder is inside this item's declared scope is genuinely arguable, since it
  is a sibling of the receipts folder and deliberately not inside it, so that the receipt lister
  cannot read a record as a corrupt receipt. It is counted here anyway, because the alternative is
  a sentence saying "the two temporaries" that is wrong about the program whatever the scope is
  held to be, and because `docs/format.md` has no scope to hide behind at all: it opens by saying
  what shape each file this program writes has.

  **How these counts went wrong is the same way twice.** Four of this item's references are written
  in a short form, a bare file name and a line, and the citation guard ignores a path without a
  `crates/` prefix by design, which is written in that guard's own documentation. So a short form
  rots in silence. Two of the four had rotted: the rename that leaves a temporary behind was given
  as `receipts.rs:392`, which is now a line of a doc comment, and the log path helper was given as
  `receipts.rs:81`, which is now 134. Both are repaired above and both are now written in full with
  an anchor, so the guard can see them. The other two, `archive.rs:88` and `download.rs:464`, were
  checked on 2026-12-21 and still name what they claim to. The lesson is not that a count was
  wrong, which this item already says of itself twice. It is that **this document has two classes
  of reference and only one of them is checked**, and the unchecked class looks exactly like the
  checked one to a reader.
  Disposed of on 2026-12-06, as a property accepted on purpose rather than by a fixture, which is
  what the condition above allows: no reader ever opens the two temporaries or the taken-up
  marker, because the receipts listing filters on the `json` extension and the resume scan on the
  `.resume.json` suffix before a byte is read, so a committed fixture for any of the three would
  pin nothing. The property is now asserted rather than assumed:
  `the_file_names_keep_receipts_resumes_and_taken_up_markers_apart` writes both temporaries into
  the folder and asserts the resume scan still reports exactly the one pending state, and it
  selects the marker by setting aside the files it created itself rather than by a prefix search,
  which a leftover temporary could satisfy while both of the marker's own checks passed on it
  without the marker ever being examined. The marker's contents stay unpinned on purpose: they
  are the superseded resume state, and freezing them would forbid the repair this item asks for,
  which is to make the marker distinguishable from a waiting resume state.
  **One more file is written since 2026-12-21, in a folder this item's scope does not name.** The
  window keeps its theme and its language in `config\preferences.toml`, a ninth durable file and a
  sixth shape, written through `write_text_durably` under a temporary whose name is a pattern,
  `preferences.toml.<pid>-<millis>.tmp`, a thirteenth name. The counts in the header stay those of
  the receipts, catalog and profile folders. It opens no question here: its shape was pinned the
  day it was written, by a golden, a file in a later format and a file a later build could have
  written, under `crates/winforge-core/tests/fixtures/`, and `docs/format.md` has its row.
  Two writes are outside the scope and deliberately not counted: `{file_name}.part` and its
  renamed destination under the download folder (`download.rs:464`, `:491`), and
  `winforge-upgrade-<pid>-<nanos>-<serial>.log` under the system temporary folder
  (`crates/winforge-engine/src/updates.rs:325`). <!-- cite: crates/winforge-engine/src/updates.rs = "winforge-upgrade-{}-{nanos}-{serial}.log" -->
  Found on 2026-12-06 by a reader census, after a writer census had answered four. Three
  wordings of this item were wrong before this one: the first said the marker file's content was
  its name, taken from a report and not checked; the second said seven and then listed six; the
  third said six and enumerated five, then called the taken-up marker "the seventh" while a
  later sentence called the log "a seventh", which is a third wrong count in the item whose
  subject is a count. The wording before this one, "seven files are written, and an eighth name
  is left behind by a crash", was the fourth: it was introduced by the sentence that corrected
  the third, and it undercounted the temporaries (two names, written on every save, not one
  name left by a crash). Corrected on 2026-12-06.
- **Closed on 2026-12-07: the file names are part of the format, and the suffix that marks a
  resume state was spelt four times.** The suffix is chosen so the taken-up marker does not
  end in `.json`, and two separate scanners depend on that choice for opposite purposes: one
  keeps the names that end in `.resume.json`, the other filters on the extension and then
  excludes them. Rename either and a
  run picks up the wrong files, with every file's contents still perfectly valid. The first
  wording said the constant was declared twice, which undercounts. Measured on 2026-12-06, the
  string `.resume.json` exists four times in production code, in four different roles:
  `crates/winforge-engine/src/receipts.rs:68`, a constant the resume scan filters on at `:313`; <!-- cite: crates/winforge-engine/src/receipts.rs = const RESUME_SUFFIX -->
  `receipts.rs:71`, inside `TAKEN_UP_SUFFIX = ".resume.json.done"`, which carries it as a prefix;
  `receipts.rs:76`, which was a bare literal inside `resume_path`, building the name without
  using the constant above it; and a second constant in the command line crate's `data.rs`,
  which the receipts listing used to *exclude* names. All four are the 2026-12-06 record; the
  closing note below says what became of each.
  That reads as more alarming than it is, because each of the four spellings is individually
  guarded by a test that hard-codes a literal, so changing any one of them alone turns a test
  red.
  `crates/winforge-engine/tests/resume.rs:123`, the test that writes a file literally named <!-- cite: crates/winforge-engine/tests/resume.rs = fn a_damaged_resume_state_is_reported_and_does_not_hide_the_good_one -->
  `20261203T080000Z.resume.json` and asserts the scan reports it as unreadable, which guards the
  engine's constant; `crates/winforge-engine/tests/format_fixtures.rs:774` asserts `resume_path`'s <!-- cite: crates/winforge-engine/tests/format_fixtures.rs = assert!(resume_name.ends_with(".resume.json") -->
  output ends with `.resume.json`, which guards the literal; the derived constant
  `TAKEN_UP_SUFFIX` is guarded by `crates/winforge-engine/tests/resume.rs:298`, which asserts the <!-- cite: crates/winforge-engine/tests/resume.rs = ["20261203T100000Z.resume.json.done"] -->
  kept file list equals `["20261203T100000Z.resume.json.done"]`, a hard-coded full marker name,
  and by the assertion whose message is at `crates/winforge-cli/tests/cli.rs:1448`, which hard-codes it too; and the test at <!-- cite: crates/winforge-cli/tests/cli.rs = "a dry run takes nothing up" -->
  `crates/winforge-cli/src/data.rs:239` writes such a file beside receipts and asserts it is not <!-- cite: crates/winforge-cli/src/data.rs = fn a_corrupt_receipt_is_returned_as_an_error -->
  listed as one, which guards the command line constant. `crates/winforge-engine/tests/format_fixtures.rs:831` <!-- cite: crates/winforge-engine/tests/format_fixtures.rs = "the taken-up marker must not end in .json: {marker}" -->
  and `crates/winforge-engine/tests/format_fixtures.rs:835` are <!-- cite: crates/winforge-engine/tests/format_fixtures.rs = "the taken-up marker must not look like a waiting resume state: {marker}" -->
  not among those guards: the first asserts the marker has no `json` extension and the second
  that it does not end in `.resume.json`. Both were written as a bare file name and a line until
  2026-12-21, which the citation guard ignores by design, so they had drifted by 37 lines unseen;
  they now name the assertion message rather than its `assert!`, because a dozen lines of this
  file read `assert!(` and an anchor that matches any of them is no anchor at all, so changing `TAKEN_UP_SUFFIX` to `".done"` or
  `".taken"` leaves both green. They check a property, that the marker does not end in the
  suffix and does not have the `json` extension, which is what the two scanners depend on,
  and not the literal. So what is left of this item is not an
  unguarded freeze risk but tidiness: one declaration instead of four. The drift that stays
  silent is changing an occurrence together with its guarding literal, which is a deliberate
  format change and exactly what this list exists to decide. Found on 2026-12-06.
  That deliberate change is no longer silent, which is what the exit condition asks of a name.
  `crates/winforge-engine/tests/fixtures/resume-tree/` holds one resume state under a name an
  earlier build chose, and
  `a_resume_state_committed_by_an_earlier_build_is_found_and_named_by_the_current_one` learns
  that name from the directory listing, writing neither the suffix nor either constant, then
  asserts that `scan_resumes` finds the file and puts it in `pending` and that `resume_path`
  builds exactly that name. Renaming the engine's constant and the bare literal beside it
  together, which the four literal guards let through, turns it red: measured on 2026-12-06 with
  both set to `.state.json`. The fixture's contents are read and not merely present, because
  replacing them with a word turns the same test red on its readable assertion. The tidiness was
  untouched on 2026-12-06: there were still four spellings.
  Closed on 2026-12-07: `RESUME_SUFFIX` and `TAKEN_UP_SUFFIX` are now `pub` in the engine,
  `resume_path` builds its name from `RESUME_SUFFIX`, the duplicate constant in the command line
  crate is deleted and that crate uses the engine's, and a test asserts that `TAKEN_UP_SUFFIX`
  starts with `RESUME_SUFFIX`. Nothing about the names on disk changed.
  The exit condition above asked for one declaration instead of four, and this close delivers
  two, on purpose: a `const` string cannot be built from another `const` string without a new
  dependency, which this project does not take for tidiness. So `TAKEN_UP_SUFFIX` still spells
  the suffix a second time, and the new test is what ties it to the first.
  Six line citations in this list were repaired on 2026-12-06, measured after this batch's own
  tests were written rather than before, which is what the repair needed: one pointed into
  unrelated code, three pointed at a neighbouring line of the right site, and two had moved under
  a test inserted earlier the same day, one of those two moving again while this batch was being
  written. The claim at every one of the six was still true where its line had moved to, so what
  rotted was the citation and not the finding. A line number into a test file is the least durable
  citation this document uses.
  Four more were repaired later the same day, and three of the four had been written only hours
  earlier in that same batch: the tests committed after them pushed the lines they named down by
  thirty-one, thirty-two and thirty-one. The fourth cited the call inside a function where its
  neighbour cited the function, and now both say the function. The lesson is the one above, except
  sharper: a citation written during a batch rots inside that batch, so the repair pass belongs
  after the last test of the batch is committed and not after the first.
  Measured on 2026-12-06, and covered by none of that: the window carries its own copies of the
  two directory names the command line declares. `crates/winforge-gui/src/app.rs:208` and `:210` <!-- cite: crates/winforge-gui/src/app.rs = ProjectDirs::from("", "", "WinForge") -->
  each spell `WinForge`, against `crates/winforge-cli/src/data.rs:34`, and `app.rs:219` and <!-- cite: crates/winforge-cli/src/data.rs = const APPLICATION_DIRECTORY -->
  `:231` each spell `receipts`, against `data.rs:38`. The window does not depend on the command
  line crate, so nothing compares the two sets, and each crate's copy is guarded only by its own
  tests: the two interfaces are free to drift apart, which would leave one writing receipts where
  the other cannot find them. One shared constant is the repair, and it changes no serialised
  shape, no file name and no parsing rule, so this list's own membership test puts it after the
  freeze rather than before it. It is written down here because a fixture that pins the command
  line's two names reads as coverage of both interfaces and is not.
- **Closed on 2026-12-06: `InstallerFamily` had a variant named `Unknown`, marked as the type's
  default, which serde did not treat as a fallback.** Anyone reading the variant list, or
  writing a fixture from it, would believe the type was protected against a future value. It
  was not: an installer family this build did not know was a hard parse error on an
  application file, with a variant called `Unknown` sitting in the same declaration. This was
  the one item on the list most likely to be mistaken for already settled. Found on
  2026-12-06. Repaired the same day: `Unknown` now also carries `#[serde(other)]`, so a family
  name this build does not know reads as `Unknown`, and the doc comment on the variant says
  that `#[default]` and `#[serde(other)]` are separate things. The paragraph above is the
  reading before the repair.
- **Closed on 2026-12-20: the bytes a TOML file gets are the serialiser's, and the serialiser stays unpinned on purpose.** Every
  dependency is declared as a caret range, and the lock has already moved inside those ranges
  for the crate that formats catalog and profile files. Between the declared version and the
  locked one, that crate's document serialiser was rewritten rather than adjusted. So a
  promise of byte stability for the TOML files is a promise about somebody else's output
  across a range this project does not control. Either the version is pinned exactly, which
  is a dependency policy decision, or the promise is weakened to the parsed value and the
  freeze says so. The JSON files are not in this position: their formatter is fixed in shape
  and no field in either tree is a float. Found on 2026-12-06.
  **Decided on 2026-12-20, and the choice above turns out to have been made already**: the
  promise was weakened to the parsed value on 2026-12-14, and `docs/format.md` has published
  since then that the bytes of a TOML file are not promised. Two things were measured before
  closing. Pinning the declared crate exactly would not reach the bytes at all, because they
  come out of a crate this repository does not declare, pulled transitively and itself declared
  as a caret range, so the named remedy never addressed the named cause. And nothing turns on it
  today: the lock file is tracked, the workspace does not publish, and the body of these files
  is compared by value rather than by bytes in the format fixtures. What is left is a line-level
  golden in the interface crate, which does compare the written profile line by line, so the
  exposure is not nil, only unmeasured. Raising the promise from a parsed body to bytes stays
  available as a format decision whenever there is a reason to want reproducible catalogue files;
  it is not a repair and nothing is waiting on it. The entry of 2026-12-20 in
  `docs/decisions.md` carries the reasoning.
- **Closed on 2026-12-07 for the JSON reader: a leading byte order mark is now accepted and
  stripped by `read_text`, for the receipt and the resume state alike.** The decision is that a
  mark is accepted everywhere: strictness about our own fields is one thing, and a mark is about
  the person's editor, which for Windows Notepad adds one without saying so. The fixture is
  `crates/winforge-engine/tests/fixtures/receipt-with-byte-order-mark.txt`, which takes the
  unscanned-extension route that `winget-upgrade-capture-utf8-bom.txt` took, so the typography
  guard is unchanged. Measured on 2026-12-07: `winget-upgrade.txt` itself carries no mark, it
  begins with the bytes of the word "Nom", so it was never the file that had to escape the
  guard. The measurement below is kept as the record of why; its description of the one
  refusing reader, and its count of three places that strip the mark, are the state of
  2026-12-06. Since 2026-12-07 `read_text` in the engine is a fourth explicit stripper, and it
  is written the same way as the importer's rather than differently. **A byte order mark is stripped in three places,
  tolerated by three readers that never decided to, and refused by one, and the format's promise
  about it is not ours.** Measured on 2026-12-06
  through the real public entry points, with temporary tests deleted afterwards. Three places
  strip it explicitly, and no two are written the same way: the importer of the previous
  product's tree strips it from a string (`crates/winforge-core/src/catalog/legacy.rs:1023`); the <!-- cite: crates/winforge-core/src/catalog/legacy.rs = strip_prefix('\u{feff}') -->
  reader of winget's output strips it from bytes, alongside both UTF-16 marks
  (`crates/winforge-engine/src/updates.rs:357`); and the sniffer that decides whether a download <!-- cite: crates/winforge-engine/src/updates.rs = pub fn decode_output -->
  is an HTML error page strips it from bytes before looking
  (`crates/winforge-engine/src/verify.rs:82`, inside `looks_like_html`). <!-- cite: crates/winforge-engine/src/verify.rs = head.strip_prefix(UTF8_BOM) -->
  Four readers tolerate a leading mark without a line of our code deciding so: the four TOML
  readers, `crates/winforge-core/src/catalog/hosts.rs:94`, <!-- cite: crates/winforge-core/src/catalog/hosts.rs = let file: HostsFile = toml::from_str(text) -->
  `crates/winforge-core/src/catalog/toml_io.rs:224` (the application), `:256` (the setting) and <!-- cite: crates/winforge-core/src/catalog/toml_io.rs = toml::from_str(text).map_err(|source| parse_error(path, source))?; -->
  `:281` (the profile, which the catalog profile reader also delegates to). The settings reader
  joined them on 2026-12-15 and shifted the other two down; the line numbers above were 201 and
  225 until that day, and the citation guard is what caught them, after the insertion had quietly
  left the profile citation pointing at the settings reader.
  In those three the format probe meets the bytes before the body line, at `:213`, `:237` and
  `:261`, and tolerates the mark as well, so a file that carries one still has its number read.
  The TOML 1.1 specification allows a leading mark and the parser applies it. Each of the four
  rejects a mark anywhere else outside a string, as a stray character: "invalid unquoted key" for
  the hosts file, "key with no value, expected `=`" for the application and the profile. The
  settings reader is the same parser reached the same way, so it is expected to say the same; that
  is reasoning from the shared parser, not a measurement, and it is the one claim in this
  paragraph that was not read off a run.
  One reader refuses it: on that date, the single `read_json` helper that then served both
  `read_receipt` and `read_resume`. That is the reader this item changed: since 2026-12-07 the
  bytes go through `read_text`, which strips the mark, and `read_receipt` calls it directly
  while `read_resume` reaches it through `read_json`. The measured error is identical for both: top-level `cannot
  process <path>: expected value at line 1 column 1`, and the source level says the same. Neither
  message names the mark; a person is told the file is not JSON.
  The decisive fact for the decision this item asks for is that of the five readers that hand
  bytes straight to a parser, only four can ever receive a file a person saved from an editor.
  `parse_download_hosts` has exactly one caller, `shipped_download_hosts` (`hosts.rs:125`), which
  reads the build's own embedded text; there is no user-supplied path to a download-hosts file
  anywhere in the product. So the readers the decision is really about are the application TOML
  reader, the settings TOML reader, the profile TOML reader and the one JSON reader. (The earlier wording called three of
  them "the catalog and profile readers"; measured, they are the application reader, the profile
  reader and the download-hosts reader, and the last is neither a catalog entry nor a profile.)
  That same measurement settles something the exit condition asks of every file, and settles it
  without a fixture. What the hosts reader does with a file a later build could have written is a
  question with no subject: `parse_download_hosts` refuses an unknown key, because both of its
  structs carry `deny_unknown_fields` (`hosts.rs:41`, `:51`), and no file from any other build can
  ever reach it. Re-measured on 2026-12-06: outside its own unit tests the function has exactly
  one caller, `shipped_download_hosts` (`hosts.rs:125`), which hands it `embedded_text` of the
  build's own catalog, and that function in turn has two callers,
  `crates/winforge-cli/src/data.rs:129` and, since 2026-12-08, the window's <!-- cite: crates/winforge-cli/src/data.rs = shipped_download_hosts() -->
  `run_download_options` (`crates/winforge-gui/src/app.rs:2664`). No path a person can name reaches either. So that cell is <!-- cite: crates/winforge-gui/src/app.rs = let hosts = shipped_download_hosts() -->
  a property accepted on purpose rather than a gap: a fixture written for it would record a
  refusal that nothing can provoke, and freeze it. If a user-supplied hosts file is ever added,
  the refusal becomes a real decision and belongs back on this list.
  What this means for the freeze: the format's promise about a leading mark is not ours. It is
  inherited from two crates' compliance with two different specifications, and both locks have
  already moved inside their declared ranges: `toml` is declared "1.1.6" and locked at 1.2.3,
  `serde_json` is declared "1.0.151" and locked at 1.0.154. A catalog file with a mark works and
  a receipt with a mark does not, and no line of our code chose that.
  One behaviour is what the frozen format should promise for a file a person saved from an editor
  that writes the mark, and the answer has to be decided before a fixture records it, because a
  fixture written first freezes whichever happens to be there. Two wordings of this item were
  wrong before this one. The first said one reader strips and one refuses, which undercounted
  both sides of the very surface the item exists to enumerate. The second said "refused in four"
  for the readers that hand bytes to a parser, inferred for the three TOML readers and not
  measured; measurement found one refusing, which is the second time this item undercounted the
  surface it exists to enumerate. Found on 2026-12-06.
  One more constraint on the decision, measured on 2026-12-06: this repository's own gate refuses
  the mark. The typography guard lists it among the characters it refuses
  (`xtask/src/typography.rs:69`) and scans seven extensions, `json` and `toml` among them <!-- cite: xtask/src/typography.rs = byte order mark -->
  (`xtask/src/typography.rs:77`), so a fixture carrying a leading mark under either name fails <!-- cite: xtask/src/typography.rs = SCANNED_EXTENSIONS: [&str; 7] -->
  `cargo xtask check` before any test reads it. Whichever behaviour is chosen, recording it with a
  fixture needs the guard to grant that file an exception, or an unscanned extension: the one
  committed fixture that already carries a character the guard refuses takes the second route
  (`crates/winforge-engine/tests/fixtures/winget-upgrade.txt` carries a one-character ellipsis on
  its seventh line).
- **Closed on 2026-12-22: the tree the previous product left behind is a frozen input, and a name
  outside ASCII in it is refused.** The importer names the key it refuses, for an application, a
  category, a profile and a parent, where it used to lose the letter or split the word. The reasons are in `docs/decisions.md`, entry of 2026-12-22 on what version 1.0 freezes. What
  follows is the item as it stood. The importer reads it weakly, as untyped JSON, from three shapes under three directories.
  That format will never change again, which is exactly why it can be pinned once and for
  good; and it is the only format in the product whose encoding has already bitten, with a
  file that is valid UTF-8 carrying a byte no Windows code page accepts.
  Partly settled on 2026-12-06: a small legacy tree is now committed as a fixture and read through
  the importer, which pins the identifiers, the categories, the sources, the detection rules, the
  argument precedence and the profile conversion. The first wording of this item called it the only
  format with no coverage whatsoever, which was wrong twice over: the importer already carried
  twenty-one tests of its own, and the fixture landed in the same change as the claim. What stays
  open is narrower than the encoding, and was measured on 2026-12-06.
  The reader itself is determined and not in question:
  `crates/winforge-core/src/catalog/legacy.rs:1015` does `fs::read` then `String::from_utf8`, so <!-- cite: crates/winforge-core/src/catalog/legacy.rs = let bytes = fs::read(path) -->
  a legacy file written in a Windows code page is
  refused as `ImportError::NotUtf8`, and a leading byte order mark is stripped at `:1023`.
  What is open is the identifier. `kebab_case` (`legacy.rs:758`) keeps a character only when
  `c.is_ascii_alphanumeric()`; every other character becomes a dash, runs of dashes are then
  collapsed and the ends trimmed. So an accented letter in a legacy key becomes a dash, and what
  happens next depends on where it sits. At an edge or beside a space the dash is trimmed or
  collapsed away, so the letter does vanish. In the interior of a word the dash survives,
  because it stands between two ASCII alphanumerics: a key whose second syllable starts after an
  accented letter imports as two words joined by a dash, so one word silently becomes two. The
  second is the worse for the argument, because an identifier that quietly gains a word boundary
  is harder to notice than one that lost a letter, and either way the identifier that reaches
  the catalog is not the one the person had (measured against `kebab_case` on 2026-12-06). A key
  made only of non-ASCII characters collapses to the
  empty string, which `AppId::new` refuses, so the whole import fails with a message naming an
  empty identifier and not the original key.
  That belongs on a pre-freeze list rather than a later one because the identifier is the
  catalog's primary key and the stem of the file written for it: whatever the importer produces
  becomes the frozen identifier for every file that follows, and the legacy tree is an input that
  will never change again. The answer chooses between refusing a key the rule cannot represent,
  transliterating it, and keeping today's silent rewriting and writing it down as accepted. The
  same rule as the byte order mark applies: the answer has to be decided before a fixture
  records it.
  What is pinned as of 2026-12-06 is the half no answer above can move: a non-ASCII character in
  a legacy text field, as opposed to an identifier, reaches the imported value unchanged,
  measured through the real importer entry point.
- **Closed on 2026-12-07: the format number was compared after the whole receipt had been
  deserialised, so it could not do the job it exists for.** `read_receipt` now reads the number
  alone first, through a one-field helper, refuses a number outside the readable range naming
  both numbers, and only then parses the body. A later-build file whose body does not parse is
  therefore a format refusal, not a parse error. The resume state was untouched by that pass
  and got the same treatment in a second pass the same day, which is the closed item near the
  top of this list.
  The text below is kept as the record of why and describes the order as it was on
  2026-12-06. **The format number is compared after the whole receipt has been deserialised, so
  it cannot do the job it exists for.** `read_receipt` (`crates/winforge-engine/src/receipts.rs:174`) <!-- cite: crates/winforge-engine/src/receipts.rs = pub fn read_receipt -->
  parsed the entire receipt in one statement, entries, outcomes, causes and all, and only
  then compared `receipt.format` on the line after it. So a receipt written by a later build whose body shape
  moved, by a renamed field, a changed tag key, a new required field or a new variant of any of
  the nineteen types with no fallback, fails at the parse with a JSON error naming the path,
  and the
  person is told their history is not JSON. That is the exact outcome the format number exists
  to prevent. The existing guard cannot catch it: the committed fixture
  `crates/winforge-engine/tests/fixtures/receipt-future-format.json` declares format 99 with a
  body that still parses against today's types, which is why the test that refuses it naming
  both numbers passes. The repair is to read the number before the body, which means parsing the
  file in two steps or reading the field from a permissive value first. This is not the item
  about expressing a minimum rather than an equality: that one is about what the number says,
  this one is about when it is looked at, and a minimum checked after the body has already
  failed to parse would be just as useless. Found on 2026-12-06 while classifying this list.
- **Closed on 2026-12-22: a receipt from a later build was rewritten poorer when one application was
  removed.** It keeps what this build does not know, and only the date of the removal changes. A
  saved profile still loses it when it is updated or renamed, which is accepted and written in
  `docs/format.md`. The reasons are in `docs/decisions.md`, entry of 2026-12-22 on what version 1.0 freezes. What follows is the item as it stood.
  `mark_removed` (`crates/winforge-engine/src/receipts.rs:440`) reads the whole receipt with <!-- cite: crates/winforge-engine/src/receipts.rs = pub fn mark_removed -->
  `read_receipt`, mutates one entry's `removed_at`, and writes the whole receipt back with
  `write_receipt` (`:143`), so it is a read-modify-write of the entire file. serde drops
  unknown fields on read, which the committed fixture
  `crates/winforge-engine/tests/fixtures/receipt-from-a-later-build.json` exists to pin, and
  the fifteen types that carry a `#[serde(other)]` fallback fold an unknown variant into that
  fallback. So removing one application from a receipt written by a later build writes the
  file back without the parts this build did not understand: the later build's history is
  destroyed by a successful, ordinary operation. `#[serde(other)]` must sit on a unit variant,
  so for an internally tagged enum the payload the fallback swallowed is discarded entirely.
  No test covered this write-back: `mark_removed` appeared in tests only at
  `crates/winforge-engine/tests/receipts.rs:769` and `:791`, and neither used the later-build <!-- cite: crates/winforge-engine/tests/receipts.rs = let marked = mark_removed( -->
  fixture. It is on this list and not among the gaps because it changes what the fallback
  repairs of the two fallback items above actually mean, and every fallback added widens it.
  The choice is between refusing to write back a receipt that holds something unknown, and
  accepting the loss and writing that down, and that choice has to be made in the same breath
  as the fallbacks. Measured by reading the code on 2026-12-06. **The claim that this hazard is live for receipts alone was falsified on 2026-12-17.**
  `ProfileStore::update`, reached by `winforge profiles save --update`, and `ProfileStore::rename`
  in `crates/winforge-engine/src/profile_store.rs` read a stored profile with the typed reader and
  write back a profile rebuilt from known fields only: `reticked_profile` constructs each
  `ProfileEntry` from three fields, so anything else an entry carried is gone. `Profile` declares
  no `deny_unknown_fields`, and its reader accepts formats 1 and 2, a wider window than the
  receipt's. The hazard is therefore live on two shapes, and a repair that mutates a JSON tree does
  not carry over to the TOML half. What stays true from the 2026-12-06 measurement is the catalog
  itself: the hazard is latent there, because the workspace has no TOML read-modify-write of a
  catalog file:
  `write_application` (`crates/winforge-core/src/catalog/toml_io.rs:499`) has exactly one <!-- cite: crates/winforge-core/src/catalog/toml_io.rs = pub fn write_application -->
  caller, `Imported::write_to` (`crates/winforge-core/src/catalog/legacy.rs:743`), which <!-- cite: crates/winforge-core/src/catalog/legacy.rs = write_application(root, application) -->
  builds from legacy JSON and never from a catalog TOML it parsed.
- **Closed on 2026-12-07: an unreadable resume state was reported as nothing to resume.**
  `scan_resumes` (`crates/winforge-engine/src/receipts.rs:297`) puts a resume file it cannot <!-- cite: crates/winforge-engine/src/receipts.rs = pub fn scan_resumes -->
  read into `ResumeScan.unreadable` instead of failing the scan, so that a damaged file is not
  mistaken for nothing to pick up. The free function `latest_resume` threw that list away, and
  it was what the window and `winforge install` used, so a resume state whose shape moved, or
  that was corrupt, made them say there was nothing to pick up. `winforge update` shared the
  install path and had the same blind spot. The function is gone: `ResumeScan::newest_pending`
  is now the only caller that answers the question, and every entry point goes through it, so
  nobody asks what is offered without holding the damaged list beside it. The rule is a
  convention rather than an invariant: `pending` stays public, so a future caller could still
  write `pending.last()` and lose the list again. Each entry point now says it in words a person sees, not in a log line, because
  the command line shows log lines on its error stream only when `WINFORGE_LOG` is set, and the
  diagnostics file both front ends have written since 2026-12-07 is not on the screen.
  `winforge resume` (`crates/winforge-cli/src/resume.rs:57`) reported it from the start. <!-- cite: crates/winforge-cli/src/resume.rs = let scan = scan_resumes(&directory) -->
  `winforge install` and `winforge update` (`crates/winforge-cli/src/install.rs:928`) say it on <!-- cite: crates/winforge-cli/src/install.rs = let scan = match scan_resumes -->
  the error stream and add that the state is not counted as waiting. The window
  (`crates/winforge-gui/src/app.rs:2091`) says it inside the offer when a good state is waiting <!-- cite: crates/winforge-gui/src/app.rs = match scan_resumes(&self.paths.receipts) -->
  beside it (or inside the notice of a saved update run), and in a banner of its own when
  nothing good is. No byte of a `.resume.json`
  changed, and `winforge resume --list --json` omitted the damaged files until 2026-12-20, when the
  document gained an `unreadable` entry. Still open on purpose: a receipts
  folder that cannot be listed at all is still reported as nothing waiting by the window and
  by `winforge install`, the same lie about a different cause, and closing it means deciding
  what a command does when it cannot tell whether work is waiting. Two more, measured on
  2026-12-07: the window called `offer_resume` only from its `Launch::Absent` arm until 2026-12-08,
  so a profile handed over on the command line hid the damage in every column of that matrix; a
  profile that opens on its plan looks too since then, except in the copy started by the
  elevation, while a profile that is refused still opens without looking, and no line
  is cited here because that arm moves; and `open_resume` reads the damaged count back out
  of `self.notice` with a fallback to zero instead of out of a scan, which no production
  control can reach today because `Message::OpenResume` is drawn only for the offer banner, but
  which is the same shape this entry removed and is covered by no test. What was open here and is
  not any more, closed on 2026-12-07 by the owner's decision: the offer and the update notice
  carry the same "Show the folder" button as the banner for damage alone, and they carry it only
  when something beside them could not be read, which is the one case the button has a referent
  in. Saying that a file is damaged while giving no way to reach it was the part that was not
  tenable, and that holds on both screens rather than only on the primary offer. The entry below
  is what that button cost.
- **Closed on 2026-12-08: a plan identifier that is not a plain file name could name a file
  outside the receipts folder.** `plan_file_name` (`crates/winforge-engine/src/receipts.rs:91`) <!-- cite: crates/winforge-engine/src/receipts.rs = fn plan_file_name( -->
  checks the identifier against `is_plain_plan_id` (ASCII letters, digits, `-` and `_`) before
  any receipt, resume or taken-up path is built, so a receipt edited to carry a parent reference
  is refused by `mark_removed` and by the writers instead of being written elsewhere, and
  `winforge uninstall` skips such a receipt. The identifier still deserializes from any string:
  the reader format is frozen.
- **Closed on 2026-12-07: a failed open took away the banner it was clicked from.** `App::open`
  replaced the notice with `Banner::OpenFailed`. That cost little while the only banners carrying
  a "Show the folder" button could lose at most something a person can find again, which is where
  the profile was saved. The resume offer is not one of those: the window scans for an interrupted run exactly once, when it starts, and the only
  control that picks one up is drawn by the offer itself, so one failed click on the button the
  entry above adds would have left the saved run pending, present and unreachable until the
  window was closed and opened again. On the saved update run it would have destroyed the
  `winforge update <ids>` command, which is that notice's whole payload. What the window holds
  above the page is now a banner and, beside it, the failure of the last attempt to open
  something from it, so a failure is said next to the offer rather than in its place. Writing a
  banner starts a fresh notice, which makes "no failure outlives the banner it was said beside"
  a fact of the type rather than a rule to remember at every assignment site. The two banners
  that already carried the button gained the same protection for nothing: a failed open from
  "the profile was saved" no longer loses the path that was just saved. A banner that already
  says a failed open is replaced rather than annotated, so the sentence is not said twice. Only a
  click on the banner annotates the banner: a control on the page below it, which is "Open the
  receipt", still replaces the notice, because that failure is the thing the person just asked
  about and attaching it to an unrelated banner would make its "it" point at the wrong file.
  Found by review before the button was written, not by a person losing a run. Still open, and
  the same class of loss, measured on 2026-12-08: an administrator prompt that is declined or
  cannot be shown replaces the notice outright, so a resume offer on screen is lost the same way
  by ticking an application and asking to install it. Closing that one means deciding whether
  every failure the window reports is said beside what is already there, which is a wider
  question than the one this entry answered.

- **Closed on 2026-12-22, opened on 2026-12-08: the offline archive writes a fifth file, and a
  published build already writes it.** Its fixtures exist, every field is required and promised,
  `catalog_pinned` and `winforge_version` among them, and it holds no closed list. What follows is
  the item as it stood. `artifacts/manifest.json` of an archive
  written by `winforge pack` is serialised JSON that another computer reads. This item was
  written as though nothing had written one yet. That was already false when it was written:
  `v0.1.0-pre.1`, published the next day, carries `archive.rs` with `MANIFEST_FORMAT` at 1 and
  the writer that stamps it, and the release notes advertise `winforge pack` by name. So the
  file name and the shape stopped being free to change on 2026-12-09, not at the first release.
  Repaired in part on 2026-12-14: the reader refused anything but exactly 1, by an equality,
  with no minimum beside the maximum. That is the defect `MIN_RECEIPT_FORMAT` was created to
  fix for the receipt on 2026-12-07, one day before this item was opened, and this item did not
  inherit it. Raising `MANIFEST_FORMAT` would have made every archive the published build wrote
  unreadable, with no moment where anyone had to decide that. The reader now accepts
  `MIN_MANIFEST_FORMAT..=MANIFEST_FORMAT`, both at 1, so the decision has to be made and written
  down the day the maximum moves. The refusal sentence and both translations name the whole
  range. What is still missing for the freeze, and is why this stays open: fixtures outside the
  code that pin what it writes from a fixed value and what its reader does with a file a later
  build could have written, a decision on whether `catalog_pinned` and `winforge_version` are
  part of the promise, and the fallback question for any enum it may later gain (it has none
  today). `winforge_version` could not carry a promise while the workspace version on `main`
  was `0.1.0-pre.1`, the string the published build writes, which made a manifest written from
  `main` indistinguishable from one that build wrote. Settled on 2026-12-20: `main` now carries
  `0.1.0-dev`, so the two can be told apart. That removes an obstacle to deciding whether the
  field is part of the promise; it does not close this item, which still wants the fixtures and
  the fallback question named above. The file name `profile.toml` beside it
  is the portable profile's, already pinned. The reasoning is in `docs/decisions.md`, entry of
  2026-12-08.

- **Closed on 2026-12-22, opened on 2026-12-15: a setting the catalog declares is a sixth shape
  this program reads.** Its fixtures exist, and `RegistryValue` and `SettingHive` keep no fallback,
  under the rule of the item above on the internally tagged enums. No production code writes such a
  file. What follows is the item as it stood. `<catalog root>/settings/<id>.toml` carries `SETTING_FORMAT`, at 1 and
  optional like the application and profile files beside it, through the same `check_format`.
  Three such files ship. What is missing for the freeze is what is missing for the other catalog
  files, and one thing of its own. The shared part: fixtures outside the code that pin what the
  writer produces from a fixed value and what the reader does with a file a later build could
  have written, and the omitted-default rule, which this file obeys without anything stating it.
  Its own part: `RegistryValue` is internally tagged with no fallback variant and reaches both
  this file and the settings record, so the fallback question is asked twice for one enum, and
  the answer cannot be `serde(other)` without discarding the value, which for a value type is the
  whole payload. `SettingHive` has one variant today and is closed on purpose; a second one is a
  format decision, not an addition.

- **Closed on 2026-12-22, opened on 2026-12-15: the settings record is a seventh shape, and the only
  file this program writes before the thing it records has happened.** Its fixtures exist,
  the record between its two writes among them, and its closed lists keep no fallback. That nothing
  removes a record is not a question for the freeze: it is a gap like any other. What follows is the
  item as it stood. `settings-records/<plan id>.json` carries
  `SETTINGS_RECORD_FORMAT`, read as `MIN_SETTINGS_RECORD_FORMAT..=SETTINGS_RECORD_FORMAT`, both
  1. Its line reaches the disk carrying the previous value and `OutcomeNotRecorded`, and is
  rewritten once the registry write has reported, which is the one property the file exists for
  and the one a fixture has to pin: not only what a finished record looks like, but what a record
  looks like between the two writes. Two enums of its own reach it with no fallback variant,
  `PreviousValue` and `SettingOutcome`, and `PreviousValue` is the one a later build is most
  likely to extend, because a registry value type this build cannot write is kept as bytes under
  a single variant today. The durability asymmetry that `write_json` carried is recorded above and was
  repaired on 2026-12-17; it was never part of this item. Also open: nothing removes a record, so the folder
  grows for as long as the program is used, where the download work root is discarded after a
  clean run.

## Raised by the challenge of 2026-12-09

Items that the challenge of the 18 entries of 2026-12-09 produced, and two found on 2026-12-20.
Two are still open: the one on exit code 1641 and the one on the family `squirrel`.

- **Closed on 2026-12-22.** Before an elevated `QuietCommand` removal, require that the live
  machine-scope uninstall registration still publishes the same command. Done for a product code too,
  and for an unelevated removal in the hive the receipt names.
- **Closed on 2026-12-14.** The French command-line help printed "Options:" without a space before
  the colon. The space is now in the French headings, and a test pins it.
- Show an entry that settled after an exit code 1641 as "to check after the restart" rather than
  failed, once a real installer that starts its own restart has been measured on a virtual
  machine.
- The same bounded detection poll on the winget path for the family `squirrel`, only if a
  `ReportedButNotDetected` is ever seen for `discord` there.

- **Closed on 2026-12-22: `resume --json` with nothing readable to pick up printed no document at
  all. Found on 2026-12-20 while putting the damage into the three documents that do print one.** A
  command that ends well now prints one document, `profiles rename` and `profiles delete` apart. What
  follows is the item as it stood. That path says
  its sentence on the error stream and returns before any envelope is written, so a machine reader
  of a folder holding only damaged states gets exit 1 and an empty standard output. It predates
  this work and was left out of the lot on purpose: the three surfaces repaired that day all print
  a document already, and what this one needs is a decision about whether a `states` document with
  an empty payload should be printed at all, which is a different question from what a document
  says. It is not the only path that answers with silence: an `install --json` whose plan is empty
  says its sentence and returns without a document, and so do the `resume` paths that refuse a saved
  update run, that find nothing left, and that lose a state to another run. So silence on a `--json`
  surface is closer to a habit than to a contract here, and nothing in the documents promises either
  way. What makes this one worth repairing before the others is that its exit code says the answer
  was incomplete while its standard output holds nothing to be incomplete.

- **Closed on 2026-12-22: the `io` cause in the `unreadable` entry dropped the discriminator a
  reader would branch on.** The entry kept only the message of the operating system, in the language
  of Windows, so a script could not tell "retry with rights" from "the file is gone". It now holds
  `io_kind` beside `detail`: `not_found`, `permission_denied`, `in_use`, `invalid_data`, and `other`
  for every class that has no name here, which answers what an unknown class serialises as. A file
  held by another program is told by the two codes of Windows for it, 32 and 33, because the standard
  library gives neither a class of its own. The name is not `class`, which a receipt already uses in
  the same document for the end of an operation. The field was added and none changed, so no format
  number moved.

## Measurements waiting for a test machine

- **Does Windows Explorer rewrite `Explorer\Advanced` at log off? Raised on 2026-12-17 by the
  challenge of the settings-in-install design, and narrowed on 2026-12-20, when a challenge of this
  item found that it does not decide what it was written to decide and does not need this section.**
  Applying the settings after the applications is correct whichever way the answer falls, and
  applying them before is correct only if the answer is no, so the order is decidable without any
  measurement and the answer is "after": the worst case of "before" is a silent loss with a record
  that says the value was written, which is the failure mode this project singles out as the worst,
  while the worst case of "after" is settings not applied at all on a run that never finished, which
  the final report can state. The premise itself is unsupported anywhere in this repository: both
  catalogue entries for those settings say they were measured read-only, nothing was ever measured
  writing, and the setting schema carries no field about when a value takes effect or who owns it.
  Taken at its word the premise also implies that `settings apply`, which is already shipped, loses
  those settings at the first log off with no install and no restart involved, which this item
  previously denied without measuring. (Added on 2026-12-23: `settings apply` wrote its three values in a
  virtual machine that day and they were read back within the same minute. Nobody logged off, so this
  question is still open.) And the measurement, if it is wanted for its own sake, needs
  a log off rather than a virtual machine: apply the two settings with Explorer running, confirm
  them, log off, log back on, read them again. What remains for the owner is whether a test that
  writes to his own machine is acceptable, not whether to obtain one. Two of the three shipped settings live under
  `HKCU\...\Explorer\Advanced`. Explorer is understood to write those values back from its own
  memory when a session ends. The design under review applies the settings before the operations
  loop, and that loop can start a restart. If Explorer rewrites them on the way down, an install
  that applies the settings and then restarts loses them in silence, the record says they were
  written, and the resumed run applies none of them by design. `settings apply` never exposed this,
  because it starts no restart, so it would be a defect this feature creates rather than inherits.
  The measurement is small and decisive: apply the two settings, let an installer start a restart,
  read the values back. If the answer is yes, settings must be applied after the applications, not
  before, and the design's order is exactly backwards.

On hold since 2026-12-10: none of these has been run in full. They wait for new virtual machines.
`v0.1.0-pre.2` was published on 2026-12-23 without them. Its release notes name more parts that were
never tried for real, among them a run started from the window and the compact form of the
Applications page. Two of the parts they named at first were tried the same day, after the
publication, and passed: removing an application installed with the vendor's own installer, and
`winforge settings apply`. The entry of 2026-12-23 in `docs/decisions.md` says how far that trial went.

Each measurement below starts from a clean snapshot that has winget and is signed in, is run from an
administrator prompt unless it says otherwise, and has its result recorded in
`docs/decisions.md`. "Windows 11" means that Windows Server does not answer the question.

| What to measure | On | What the answer decides |
|---|---|---|
| The 15 ArtCraft entries installed by `winforge install`: the exit code, the folder they land in, the `HKLM` or `HKCU` uninstall key, the verdict of detection, and whether a second plan leaves them out | Windows 11 | Found under Program Files and detected: the four office Crafts are ticked in `office` and LibreOffice becomes offered. Otherwise nothing changes |
| The file associations (`.docx`, `.xlsx`, `.pptx`, `.pdf`, `.odt`) before and after the Crafts | Windows 11 | Whether two office suites can be ticked together |
| Quick Assist and WhatsApp from the Store with `--scope machine`: the exit code, the provisioned package, and what another account of the computer sees. CUE Splitter was measured on 2026-12-22: nothing is installed (0x8A150113 with winget 1.11.510, 0x80246010 with 1.30.320) | Windows 11, with the Store | Whether each one becomes `per_user = true` |
| The plans of the shipped profiles, then `base` installed twice | Windows 11 | The second run has nothing to do. It also measures the detection of `adoptopenjdk`, which is written and not measured |
| `python3` installed at machine scope, then detected | Windows 11 | Whether its machine detection holds |
| Editing profiles without elevation: save from a shipped profile, update, rename, delete, and the refusal of a shipped name | Windows 11 or Windows Server | Whether the store works under a real Documents folder |
| The window closed once during an installation, then closed twice | Windows 11 | A resume state is written after the first close, and none after a second one |
| A second run, from the window and from the command line, while a first one installs | Windows 11 or Windows Server | The second run is refused with exit code 1 and writes nothing |
| A computer that has no winget: what `winforge install --install-winget` does | Windows Server 2022 | Whether Windows Server can be supported, or has to be refused with a reason |

## Not planned

- A generated single-file stub installer. It cannot be signed, so every generated binary
  starts with no reputation and warns on first run. The reasoning is in
  `docs/decisions.md`.
- Declining bundled extras as a general feature. It needs a vendor enterprise installer
  per application and most do not have one.
- Restoring an older version of an application, or a Windows setting, as part of removal.
- Any account, sign-in or telemetry.
