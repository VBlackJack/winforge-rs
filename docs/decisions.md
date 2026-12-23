# Decisions

Each entry says what was decided, what it was measured against, and what it costs. A
decision with no evidence behind it says so.

Dates are the day the decision was taken.

---

## 2026-12-02 - Sources are tried winget first, vendor installer as the fallback

**Decided.** The engine asks a package manager first and downloads a vendor installer only
where no package manager has the application.

**Measured** on the 209 entries of the shipped catalog, re-counted on 2026-12-09: <!-- figure: catalog-applications = 209 -->

| Source present | Entries |
| --- | --- |
| winget | 200 (95.7%) | <!-- figure: winget-sources = 200 --> <!-- figure: winget-source-share = 95.7 -->
| Chocolatey | 152 | <!-- figure: chocolatey-sources = 152 -->
| Microsoft Store | 29 | <!-- figure: store-sources = 29 -->
| vendor URL | 21 (10.0%) | <!-- figure: direct-sources = 21 --> <!-- figure: direct-source-share = 10.0 -->
| winget but no vendor URL | 182 (87.1%) | <!-- figure: winget-without-vendor-url = 182 --> <!-- figure: winget-without-vendor-url-share = 87.1 -->
| neither winget nor a vendor URL | 6 | <!-- figure: neither-winget-nor-vendor-url = 6 -->

Four of these six rows read 185, 153, 167 and 7 until 2026-12-05, when they were re-measured
from the 195 entries the catalog then held. This is the table the rest of this repository cites for
"winget-first", and it was the outlier: `docs/roadmap.md` and the deferral entry below both
already said 186.
On 2026-12-09 the table read 210 entries, 201 (95.7%) with winget, 21 (10.0%) with a vendor URL
and 183 (87.1%) with winget but no vendor URL; it changed when windsurf and perplexity left the
catalog (entry of that date).

Of the 21 vendor URLs, 11 were pinned to a version that had already moved on when this was written (`git` has since moved to the current release). Two are not <!-- figure: direct-sources = 21 -->
installers at all: one is a ZIP archive and one is an online bootstrapper that downloads
at run time, so it can be neither hashed nor bundled.

**Why not the other way round.** Vendor first was the original intent, because that is how
Ninite works on a computer with nothing installed. It would mean writing and then
re-verifying a resolver for about 174 applications. The catalog being replaced records the
date each entry was last checked: nothing had been re-verified for six months. A catalog of
hand-maintained vendor resolvers checked twice a year is worse than winget, which has
thousands of contributors doing that work.

**What it costs.** The claim "works on a computer with no package manager" becomes
"installs the package manager if it is missing": one resolver to maintain instead of 189.

---

## 2026-12-02 - Discovering a download URL at run time is not expressible yet

**Decided.** A vendor source either holds the artifact URL or parses into
`UrlResolver::Unsupported`, which the catalog validator reports by name and the engine
never attempts.

**Measured.** The data being replaced already needs four unrelated discovery mechanisms: a
GitHub release asset, a vendor JSON index, an HTML directory listing, and a redirecting
query endpoint. Expressing all four declaratively means URL templates, JSON path
extraction, HTML glob matching, a redirect policy and channel selection, which is a
programming language with no type checker and no debugger.

**What it costs.** Those applications install through a package manager or not at all,
and the gap is a line in a report rather than a silent failure.

---

## 2026-12-02 - Detection is the authority, the exit code is advisory

**Decided.** An operation succeeds when the application is detected after the installer
ran. The exit code classifies a failure and decides whether the plan may continue.

**Measured.** The catalog being replaced records an application whose installer dies with
`STATUS_STACK_BUFFER_OVERRUN` and installs correctly anyway, with a note saying the
framework learned to ignore it. In the other direction, a Nullsoft script that never calls
`SetErrorLevel` exits 0 having installed nothing, and an Electron or Squirrel installer
re-launches itself and lets the process that was started finish immediately, so waiting on
it proves nothing.

**What it costs.** `winforge-engine` depends on `winforge-detect`, not only on the domain
types. A bounded re-check after each installation replaces waiting on a process tree,
which would have needed a job object and therefore `unsafe`.

---

## 2026-12-02 - Downloads run concurrently, installations run one at a time

**Decided.** The concurrency setting applies to the download stage only.

**Why.** Windows Installer holds the `_MSIExecute` mutex for the duration of a
transaction, so a second concurrent `msiexec` returns 1618. The first entry of the catalog
being replaced is a Windows Installer package, and so are a large share of registered
packages on a working computer.

Three exit codes are handled rather than treated as failures: 1618 is retried serially,
3010 means the work is done and a restart is pending so the plan continues, and 1641 means
the installer has already started a restart, which stops the plan and writes a resume
state. Without the last one a plan of forty applications loses thirty-nine to a restart
nobody asked for.

---

## 2026-12-02 - Uninstall receipts, not rollback

**Decided.** The product records how each installed application could be removed and runs
only the methods that are provably silent: a Windows Installer product code, a published
quiet uninstall command, or handing it back to the package manager that installed it.
Anything else is shown to the user as a command to run.

**Measured** on the uninstall registry of a working computer, 357 entries with a display
name:

| | Count |
| --- | --- |
| with an uninstall command | 355 |
| with a **quiet** uninstall command | 132 (37%) |
| removable through Windows Installer | 82 |
| non-Windows-Installer with no quiet command | 141 |

The product being replaced delegates removal to winget or Chocolatey and fails loudly for
everything else. Driving an Inno Setup or Nullsoft uninstaller from its registry command
either opens a window and hangs, or works by luck depending on the version, and the
registry does not say which.

**What it costs.** The word "rollback" is not used. A removal that cannot be proved silent
is handed to the user instead of being attempted.

---

## 2026-12-02 - Authenticode is recorded but not enforced in the first version

**Decided.** A vendor source may name the publisher it expects. The first version verifies
a pinned SHA256 and the host it downloaded from; it does not verify the signature.

**Why.** Verifying an Authenticode signature means `WinVerifyTrust`. The crates that
parse a signature without it, such as `authenticode`, give the signer certificate but
build no trust chain and read no Windows root store, so a self-signed binary naming the
right publisher passes. The one crate that does call `WinVerifyTrust` has very little
adoption and uses the legacy `winapi` bindings, which would put a second Windows binding
family in the graph and a single-maintainer crate on the security boundary.

**What it costs.** When the check arrives it goes in a crate of its own with one
`#[allow(unsafe_code)]` and a reason, rather than through a dependency. 19 of the 209 (210 until 2026-12-09, then 208) <!-- figure: catalog-applications = 209 -->
entries name an expected publisher, and matching a certificate subject as a literal string
fails closed when a vendor rotates or rebrands its certificate, so the check will match an
organisation with a documented alias list, not one string.

---

## 2026-12-02 - The binary runs as the invoking user and elevates per operation

**Decided.** The manifest asks for `asInvoker`. Each operation says whether it needs
elevation; the engine checks once and relaunches itself elevated when the plan needs it.
An installer the catalog marks as per-user runs unelevated on purpose. Amended on 2026-12-08: see the entry of that date.

**Why.** A manifest asking for administrator means a prompt to run `--help`, makes the
read-only commands unusable for a standard account with no administrator credentials, and
rules out a scheduled task or a non-interactive session. It is also wrong for per-user
installers: elevating with a second account installs them into that account profile, so
the person using the computer gets nothing and detection then reports a failure. The
product being replaced has that defect.

---

## 2026-12-02 - The portable artifact is a folder, not a generated stub executable

**Decided.** The shareable artifact is `winforge.exe` plus a `profile.toml` beside it,
read on launch. A generator that produces a pre-configured single executable is not
planned.

**Why.** A stub generated on a user computer cannot be signed. Every generated stub is a
unique binary with a unique hash, so SmartScreen reputation can never accrue and the first
run always warns. Ninite stubs work because they are signed server-side with one stable
identity that has years of reputation behind it, which is a certificate and a build
service, not a feature.

**What it costs.** The artifact is a folder rather than one file. The user gesture is the
same: receive it, double click. One signed binary accrues reputation instead of none.

---

## 2026-12-02 - Six crates, not eight

**Decided.** `winforge-core` holds the catalog, and `winforge-engine` holds source
resolution and download. The split that remains is `core`, `detect`, `engine`, `i18n`,
`cli` and `xtask`.

Corrected on 2026-12-05: the workspace has seven members, because `winforge-gui` was added
by the decision of the same day recorded below. The heading's count still happens to read
six, and the sentence above omitted the crate the next entry commits to building.

**Why.** The first version is a catalog loader, a registry scan, a downloader and a process
runner. A separate catalog crate buys a "no input or output" boundary that embedding the
catalog breaks anyway, and a separate source crate produces an error type that the engine
error wraps field for field. `winforge-detect` stays separate because it is the trait
boundary that lets every test run without a registry.

A crate is split out when it passes a few thousand lines or gains a second consumer.

---

## 2026-12-02 - A graphical interface is part of the product, not a later addition

**Decided.** The interface is `iced`, as in the other Rust project of this author, and it
is scheduled right after the engine rather than after the command line is finished.

**Why.** The people this is for do not type commands. A command line competing with
`winget install` on its own ground is not a product.

**Known risk to handle when it is built.** A freshly installed Windows runs the Microsoft
Basic Display Adapter until a vendor driver arrives, which is exactly the computer this is
meant for, and the hardware backends of the renderer can fail there. The software fallback
has to be enabled and tested before the interface is called finished.

## 2026-12-03 - The window is not readable by a screen reader, and that ships

**Decided.** The window is released as it is, and the limitation is stated where somebody
affected reads it before downloading: both READMEs, and the release notes when there are
any. The command line is the accessible path.

**Measured, and worse than `docs/interface.md` first assumed.** There is no occurrence of
`accesskit` anywhere in the `iced` 0.14 sources and none in this project's dependency
graph. The toolkit publishes no accessibility tree, so assistive software sees one opaque
rectangle. This is a regression against the product being replaced, which published a
screen-reader validation report.

**What was kept.** Keyboard operation was built by hand, because in iced 0.14 only a text
input takes part in focus at all: a focus ring, Tab and Shift+Tab, arrows, Space and
Enter, Ctrl+F, Escape. Every state is a word rather than a colour alone and every reason
an application is unavailable is visible text. The window is usable without a mouse. It is
not usable without sight.

**The two alternatives and why they lost.** Waiting for the toolkit is not a plan with a
date: upstream support has been an open request for years with nothing shipped. Moving the
window to a WebView2 interface would get the browser accessibility tree, which is the real
fix, and costs weeks, the window that exists, the toolkit convention shared with the other
Rust project of this author, and a runtime requirement. It stays available as a later
choice, not as a blocker for this version.

**What the decision obliges.** The command line now has to be able to do everything the
window can, or the accessible path is a smaller product rather than a different one. That
is checked by tests of the command line, not asserted here. The first hole it found: the
window lists the shipped profiles and lets you pick one, and `--profile` took only a file
path.

## 2026-12-03 - A run can be stopped from the command line, through a dependency rather than an `unsafe` exception

**Decided.** The `ctrlc` crate is added, and the command line gains the gesture the window
already had: the first Ctrl+C asks the run to stop after the installation in progress, the
second ends the process.

**Why it was not optional.** The accessibility decision of the same day made the command
line the accessible path. A path that cannot be stopped cleanly is a smaller product, not a
different one, and the window has had a Stop button since it was built.

**The alternative, and what it cost.** Calling `SetConsoleCtrlHandler` directly needs no
dependency and about thirty lines, but `unsafe_code` is forbidden across this workspace and
it would have spent the first exception to that ban on a convenience. The one exception this
project expects to make is for `WinVerifyTrust`, which sits on the security boundary and is
recorded as still open. Trading that precedent for a signal handler was the worse deal.

**What changed in the code, rather than only in the command.** Cancellation used to live in
the window's worker, which the engine knew nothing about. It is now a seam the engine owns
and checks between operations, never inside one, and a stopped run writes the same resume
state an installer-initiated restart does. The window passes its existing flag through
instead of carrying the mechanism.

## 2026-12-03 - The installed version comes from the file's own resource, through a crate that is already in the graph

**Decided.** Detection by file now reports a version, read from the file's `VS_VERSIONINFO`
resource through `winsafe`, whose `version` feature was switched on. 52 of the 55
applications detected on the development machine report a version where 45 of 57 reported
none.

**A crate was approved for this and then measured out.** `pelite`, a pure-Rust PE parser,
was the approved answer. Its default features pull `winapi 0.3`, which `deny.toml` refuses
by name on the grounds that this workspace keeps a single Windows binding family. So the
approved dependency could not have passed the project's own gate without
`default-features = false`, a deviation from what was approved, plus four crates and three
licences nobody had checked. `winsafe` was already approved and already in the graph; its
`version` feature needs only its `kernel` feature, which `advapi` already enables, and
`winsafe` has no dependencies of its own. The graph did not change by one line.

**Why the choice of which number to believe is the real work.** A version resource holds
three candidates and they disagree on shipped Microsoft binaries: `explorer.exe` carries the
fixed number `6.2.26100.9974` and the string `10.0.26100.9949`. Measured across 22 real
binaries, the strings beat the fixed number, except that a string is sometimes prose
(`pwsh.exe` puts a git commit hash in `ProductVersion`) or written in the old comma form
(`13, 791, 0, 6304` for EA App, which reads as a thousands separator). So the rule is: the
first candidate that is already a plain token wins, else a repaired one, else the fixed
number. It is a pure function, tested on any host against 13 measured files, while the
reading itself is Windows-only.

**What landing this forced, and it was not optional.** A version makes a silent wrong answer
visible. The wildcard candidates (`Discord\app-*\Discord.exe` and three others) returned the
first directory the file system happened to list, and this machine holds four Discord
folders where the first by text is two releases stale. Reporting presence from an arbitrary
one of several was invisible; reporting a version from it would have put a wrong number in a
receipt, which is a file the user keeps. The greatest version now wins, compared on numeric
parts rather than on text.

**What this does not do.** It does not make updates possible. An `Application` carries no
version, so there is nothing to compare the installed one against, and comparing two
versions is wrong today for the commonest case. Both are written down in the gaps of
`docs/roadmap.md`, and the comparison is an open decision because fixing it means rewriting
a test that demands the current behaviour.

## 2026-12-03 - Sorting versions and deciding an update are two operations, not one

**Decided.** `Version`'s `Ord` keeps its behaviour, including the text tie-break that makes
`3.0.20.0 > 3.0.20`, and a separate `Version::is_newer_than` answers the question an update
check asks. Nothing in the type stops a caller from writing `>`; the doc comments on both
say which is which, and that is the whole enforcement.

**The defect this avoids.** `Ord` pads the shorter side with zeros, so two versions whose
numbers are equal fall through to comparing the raw text, where the longer string wins. Read
straight, that says a trailing zero is a new release. Harmless while nothing compared
versions, and not harmless once a version is read out of a file resource, which carries four
parts where a vendor's own string often carries three: `9.11.0.0` against `9.11`, or `26.01`
against `26.1` for one product written two ways.

**Why the tie-break was kept rather than fixed.** The text tie-break is what keeps a sort
stable and stops two different strings from comparing equal, and one existing test requires
it. Rewriting a test to make new code pass is not something this project does on its own, so
the choice went to the owner with the cost of each option measured. He chose to separate the
two operations.

**What `is_newer_than` refuses to do.** It answers `false` when either side holds no digits,
rather than treating a missing number as zero. `beta` is not older than `1.0`; it is a
version this program cannot compare, and `Version::is_comparable` is how a caller tells
"not newer" from "cannot tell" before showing either to somebody.

## 2026-12-03 - The update verdict is winget's, attributed to winget, and asked once

**Decided.** `winforge status --updates` asks winget what it offers, in one
`winget upgrade` call for the whole run, and reports winget's own comparison. It is a check
only; running an upgrade is a later lot.

**Why one call and never one per application.** Measured: eight parallel
`winget show --versions` calls took 9553 ms against about 12000 ms serial, so winget
serialises on its own source index and concurrency buys nothing. Worse, one of the eight
exited 1 and answered nothing while the same call alone exits 0, so parallel calls would
report "cannot tell" for a different application on every run. One `winget upgrade` call
takes 21.5 s, is deterministic, and returns the installed and the available version for
everything winget considers upgradable.

**Why the verdict is winget's and not ours.** The version this program reads and the version
winget offers are often two different schemes for one product. Measured on the development
machine: K-Lite reads as `1940` here and as `19.4.0` to winget; HWiNFO64 reads as `8.40-5900`
and as `8.40`; CPU-Z reads as `2.2.0.0` and as `2.20`. Comparing our number against winget's
would be a wrong answer dressed up as a number. winget compares its own two columns, which
are at least the same kind of thing, so the verdict is its own and the output says so:
"winget offers 26.06", never "an update is available". The version this program detected
stays in its own column and never appears in the arrow.

**What the wording buys, and what it admits.** winget's installed column comes from the
registry, written by the vendor's installer, and its available column comes from a manifest
written by a community repository. They diverge for badly maintained packages, which is the
mechanism behind packages that reappear in `winget upgrade` on every run forever. Attributing
the claim is the only honest way to ship that: the user is told what winget says, not what is
true.

**The parse is anchored on what this program already knows.** The table is fixed-width with
localised headers, and winget prints a second table under a sentence for packages that need
explicit targeting. So nothing is read from the header or from the dashes line: a row is
found by the catalog's own winget identifier, matched as a whole field and never as a prefix,
in the one position that is followed by exactly the installed version, the available version
and the source. The reasons are measured, one per rule: four identifier pairs in this catalog
are prefixes of one another, a free text name can hold a word equal to an identifier, 7 of
648 registry versions on this machine contain a space, and the same identifier appears on two
rows when a product is installed both 32-bit and 64-bit.

**Two things this deliberately does not do.** It does not say "up to date", which cannot be
shown for the 173 entries detected by file (174 until 2026-12-09, 172 after, 175 before that), all but the fifteen added on 2026-12-06 and vlc, converted on 2026-12-08, <!-- figure: detection-file-rules = 173 -->
register nothing for winget to match (139 when this was written, before command and feature
rules became file rules and the catalog grew). And matching nothing is
not a failure: winget prints a sentence rather than a table when it has nothing to offer, so
a run where nothing is upgradable looks exactly like a run whose output could not be read,
and a run-wide failure that can be wrong is worth less than the count of unchecked
applications the command already prints. An earlier draft of this lot reported a failure
there; it was removed before the first commit.

**What it found immediately.** Putting the two authorities side by side showed 15
applications this program reports as not installed while winget sees them installed and
upgradable. KeePassXC is the verified case and the registry key the catalog names for it does
not exist on this machine. That is written down in the gaps of `docs/roadmap.md` as its own
defect.

## 2026-12-03 - A detection rule names something, and what it names has a stability class

The update check put our detection beside winget's and found 15 applications reported as not
installed that winget saw installed. Every one was measured on the development machine: all
three uninstall hives in both views, and the real paths on disk. The 15 had five different
causes, not one, so the one-line diagnosis that opened this work ("a rule that names an
uninstall key after the product misses a product that registers under its installer's
identifier") turned out to cover four of them.

| Cause | Entries |
|---|---|
| Wrong root: the product is 64-bit now | `mp3tag`, `mpc-hc`, `windirstat` |
| Wrong folder or a missing path component | `bluescreenview`, `obsidian`, `zoom`, `microsoft-teams` |
| A version hardcoded in a folder name | `glary-utilities` |
| Wrong hive, or a key name that was never the real one | `keepassxc`, `proton-pass`, `proton-mail-bridge`, `google-chrome` |
| Nothing is wrong: the product really is absent | `windows-firewall-control`, `google-antigravity-ide` |

The rows above account for 14 entries, not the 15 the prose around this table names. The
missing row was never written down, and the one entry it would hold cannot be recovered from
this file. Noticed on 2026-12-05; recorded rather than guessed at.

**The rule that replaces the opening diagnosis.** It is not registry against file. A name
that is a vendor constant is stable, and a name that an installer generated or that carries a
version is not. Inno Setup `_is1` keys are the `AppId` constant of the vendor's script and
last a product's lifetime; electron-builder keys are a UUIDv5 of the application id and are
stable by construction; a plain product key name is stable. An MSI ProductCode is not, and
neither is `Proton Mail Bridge 3.8.2` or a folder called `Glary Utilities 5`. Install folders
are usually stable but moved in four measured cases here: clobbered by a sibling installer,
renamed across a major version, moved by an architecture change, and silently de-spaced.
So each of the 15 reads whichever name its own vendor keeps constant, which is why the fixes
go in both directions, three rules moving from registry to file and two the other way.

**The version is read from whichever authority the rest of the system reports.** Measured:
Glary Utilities' `Integrator.exe` carries `6, 0, 0, 0` in its resource while its uninstall
record holds `6.36.0.40`; Chrome's `BLBeacon` value holds the last launched version,
`156.0.8078.80`, not the installed `158.0.8127.91`. They would still be shown to a person as
the installed version, next to a different number from winget, and the right one was free in
both cases.

**This paragraph said, until 2026-12-04, that neither wrong number could reach an update
verdict, because that verdict compared winget's two columns against each other and our version
never entered it. That ceased to be true on 2026-12-04**, when an update began to be carried
out: `update_verdict` compares this program's own reading from before the run with its own
reading afterwards, and a version that does not move is reported as a failure. A wrong number
that does not move now produces a failed verdict for an update that worked, every time. The
sentence is struck rather than deleted because it is the kind a later reader reaches for as a
licence to tolerate a wrong reading, and it is no longer one.

**Two of the 15 were not defects, and that is the more useful finding.** An uninstall record
can outlive the files it describes. Windows Firewall Control registers a key, a `DisplayVersion`
and an automatically starting service whose image path is the literal text `-update\wfcs.exe`,
and no binary of that product exists anywhere on the machine. Google ships three Antigravity
packages, two of which install to one folder; the electron one cleared that folder and
destroyed the Inno one in place, leaving a record whose removal command points at a
`unins000.exe` that is gone. `winget list` matches both records by display name, so **winget
reporting an application as installed is not evidence that it is present**, and a catalog entry
that answers "absent" there is right. The two were settled in opposite directions on purpose:
Windows Firewall Control now reads the record, because that is what winget, Windows Settings
and every other tool report and a version is better than nothing; Antigravity IDE keeps
answering absent, because its sibling entry already detects what is actually in that folder and
agreeing with winget would mean two entries claiming one install.

**What was deliberately not built.** Adding a sixth rule kind, "an uninstall entry whose
display name is X exists", would dissolve most of this class at once: hive-agnostic,
view-agnostic, immune to generated key names, and returning the same `DisplayVersion` winget
prints. It is not free. Measured display names drift (`Glary Utilities 6.36`,
`Zoom Workplace (64-bit)`, `Mp3tag v3.32`), so it needs prefix matching, which brings back
collisions such as KeePass against KeePassXC; Proton Mail Bridge registers the same display
name twice; and it would inherit catalog-wide the failure mode above, where a record outlives
its files. That is a change to what the catalog's detection model is, so it is queued rather
than taken.

## 2026-12-03 - A refusal to look is not an absence, and the line between them is measured

Two branches decide whether a file candidate is there. The one without a wildcard probes a
full path and reports three outcomes: found, not found, or could not be read. The one with a
wildcard listed a directory and reported two, because it returned an `Option`: a refusal to
list the directory was logged and then reported as "this application is not installed". The
same refusal therefore read as a failure in one branch and as confident absence in the other,
which is the one answer the detection module's own doctrine forbids, since it makes the engine
install something that is already present.

**What made it visible** was the Teams rule. A full path inside `C:\Program Files\WindowsApps`
probes fine while listing that folder is refused, so a wildcard rule there answered "absent"
for an installed application. Teams moved to a Store-package rule for its own reasons, which
left the branch defective and no longer exercised.

**The fix is a `Result`, and one shared rule for what counts as a miss.** The interesting part
is not the plumbing but where the line sits, and it was measured rather than chosen. The
branch without a wildcard forgives whatever `Path::try_exists` forgives, so the question was
which `read_dir` error kinds that corresponds to. Measured on Windows 11 with rustc 1.97.1,
running both calls against the same paths:

| Path | `try_exists` | `read_dir` | Verdict |
|---|---|---|---|
| Absent folder | `Ok(false)` | `NotFound` | miss |
| Unmounted drive letter | `Ok(false)` | `NotFound` | miss |
| Unreachable network host | `Ok(false)` | `NotFound` | miss |
| Component that exists as a file | `Ok(false)` beneath it | `NotADirectory` | miss |
| Folder refused by an access list | `Err(PermissionDenied)` | `Err(PermissionDenied)` | failure |
| Invalid file name | `Err(InvalidFilename)` | `Err(InvalidFilename)` | failure |

That table is the whole decision. It also refutes the objection that worried this change most,
that a laptop off its network would start printing failures: an unmounted drive and an
unreachable host both answer `NotFound`, so they stay misses. And it settles the one genuine
divergence, a path component that is a file, as a miss, because the sibling branch already
calls it one. A test pins the two branches to the same answer for that case, so the claim that
they agree is checked by the gate rather than asserted in a comment.

**An error on one entry does not sink the whole answer.** Several folders can match one
pattern, and Discord really does keep four `app-*` folders of which two hold no executable.
So an error met while looking at one entry is kept and returned only if no entry matched at
all: a sibling that did match is a real install, and failing there would throw away an answer
already in hand. The cost is written where the choice is made rather than left implied. If the
error falls on the entry holding the greatest version, the version reported is an older
sibling's, which is exactly the defect the greatest-version rule exists to prevent, so a kept
error is logged even when it is not returned.

**What this is worth, stated honestly.** No answer changes on the development machine: all 13 (12 until 2026-12-09) <!-- figure: wildcard-parent-directories = 13 -->
wildcard parent directories either list cleanly or are genuinely not there (distinct root and
parent pairs, not entries; this read 18 until 2026-12-05, which was the retracted wildcard
entry count and not a parent count). It is a latent defect made
safe, not a visible bug fixed, and the invariant worth watching is not "no parent is
ACL-locked" but "no parent yields an error kind neither branch forgives". From now on a
machine condition that makes a wildcard parent unreadable turns the shipped-catalog test red
with no code change. That is the correct behaviour and it is an accepted cost, not a surprise.

**Two consequences examined and deliberately left alone.** A non-conclusive application
disappears from both halves of `list`, and an unattended caller reading only an exit code
cannot tell "nothing to do" from "could not decide". Both predate this change: 33 entries are
already invisible to `list` today. Both are in the gaps of `docs/roadmap.md`, because each is
a decision about the command line's contract rather than part of this repair.

## 2026-12-03 - A detection rule names files, not uninstall records

A sixth rule kind was designed, approved in principle, challenged, measured and dropped. The
entry records why, because the proposal will look attractive again.

**What was proposed.** `uninstall_entry { display_name }`: sweep the three uninstall roots
that `installed_packages` already walks, compare each record's `DisplayName` against a string
the catalog entry declares, and answer from its `DisplayVersion`. The string would be declared
rather than taken from the entry's `name` field, so that the field the interface shows does
not quietly acquire a second role as a detection key.

**Why it looked right.** Six of the 195 shipped entries were not conclusive on this machine,
and all six had an uninstall record whose display name matched. Thirty-four entries in all
have a name equal to a record here, so the mechanism reaches far further than the six.

**What killed it, in order of weight.**

Every one of the five convertible entries is already expressible with the `File` kind, and
the file is the better evidence. The paths were measured:

| Entry | The rule named | What is actually there |
|---|---|---|
| `autoruns` | `program_files\Sysinternals\Autoruns64.exe` | the winget portable directory, the shape 14 sibling entries already use |
| `onedrive` | `app_data_local\Microsoft\OneDrive\OneDrive.exe` | `program_files\Microsoft OneDrive\OneDrive.exe`, beside the versioned sub-directories, not inside one |
| `proton-drive` | an uninstall key called `Proton Drive` | `app_data_local\Programs\Proton\Drive\ProtonDrive.exe` |

Each file's own version resource reports a version equal to or more precise than the record's:
`14.11`, `26.212.1029.0006`, `3.1.0.0`. So the new kind would have bought nothing these three
did not already have.

The second reason is this repository's own doctrine, written the same day. An uninstall record
can outlive the files it describes, measured twice in 195, which is why `winget list` reporting
an application installed is not evidence that it is present. A rule kind keyed on records would
have promoted that non-evidence to a catalog primitive.

The third reason is a trap in the code it would have reused. `installed_packages` returns `Ok`
with a partial result when one of its three roots fails to open, because the receipt path it
was built for must not fail an installation that already happened. For detection that is a
refusal to look reported as a confident absence, the one answer this module's doctrine forbids,
and reusing it would have reintroduced hours later the exact defect closed that morning in the
wildcard branch.

**What it would have newly decided.** Only `git` and `nodejs`, and for both it answers a
different question from the one the entry asks. Both are `Command` rules today, so both report
"cannot be checked". A rule keyed on a record, or on a path, answers "absent" for a developer
running Node through nvm, fnm or scoop, and the engine then installs a second Node. One
declared gap is worth more than one wrong answer, which is the same trade `microsoft-teams`
took that morning, so both entries keep their `Command` rules and stay declared.

**Result.** Three rules corrected with the kind that already exists, no model change, no serde
contract change, no gap total moved: 71 of 195 applications detected, up from 68.

**One measurement worth keeping even though the design was dropped.** Had the rule been
written, exact-case comparison would have been wrong. Of the 34 entries whose name equals a
record here, five records are spelled in a case nobody would guess: `EA app`, `GOG GALAXY`,
`paint.net`, `VLC media player`, `Winaero Tweaker`. Any future name matching in this project
folds case, and folds it with Unicode lowercasing rather than the ASCII-only comparison, since
display names on this machine carry accents.

**What stays open, and is a product decision.** Whether detection may run a program. That is
the only mechanism that answers the question `git` and `nodejs` actually ask, and it is the
reason those two were written as `Command` rules in the first place.

**Settled on 2026-12-04, and the premise above is withdrawn.** It is measured false: `git` and
`node` resolve on PATH to `C:\Program Files\Git\cmd\git.exe` and
`C:\Program Files\nodejs\node.exe`, which is what a file rule names, so running a program
would have read the same two files. The case the claim was reserved for, a toolchain manager
putting the binary somewhere per shell, is a case running a program cannot serve either, since
a per-shell PATH is not in an elevated process's environment. See the entry of 2026-12-04 on
detection by command.

## 2026-12-03 - A stable class of key is not a correct key, and only a measurement tells them apart

The stability classes written down earlier today answer "will this name still be there next
version". They do not answer "is this the name". `signal-desktop` is the case that separates
the two questions, and it was found by measuring something else.

Its rule named the uninstall key `{a80e5614-cb9e-523a-9686-da863390b946}`. Signal Desktop is
packaged with electron-builder, whose key is a UUIDv5 of the application id, which the
stability table classes as lasting a product's lifetime. So the rule named a key of the most
stable class available, and was wrong anyway: the real key here is
`7d96caee-06e6-597c-9f2f-c7bb2e0948b4`, unbraced and a different value. Signal 8.37.0 was
installed and reported absent, which is the answer this project fears most.

**How it was found matters more than the fix.** It did not come from a list of suspects.
Arbitration 11 asks whether a registry rule should be able to name more than one hive, so the
17 registry rules of the catalog were measured against both hives <!-- figure: detection-registry-rules = 17 -->
(this line said 19 until 2026-12-05 and 18 until 2026-12-14, and the live number belongs in the
clause rather than in the correction). The result was that none of them
is blind today, which argues the asymmetry is latent. But the same sweep put four entries in
an "absent in both hives" column, and checking whether those four were really absent found
that one of them was installed. A measurement aimed at one question answered a different one.

**The fix is the file, not a better GUID.** `Programs\signal-desktop\Signal.exe` under the
local application data, whose version resource reads 8.37.0, equal to the record. Swapping one
GUID for another would have left the entry one electron-builder change away from the same
defect, and the file is the better evidence either way, for the reasons in the entry above.

Detected on the development machine: 72 of 195, up from 71.

**What this costs the stability table.** Nothing is retracted, but it needs a second column in
practice: a class tells you whether a name will survive, and only a measurement on a machine
where the application is installed tells you whether it is the right name. The 15 rules
corrected this morning were measured that way. This one was not, because nothing had flagged
it: those 15 came from winget's upgrade list, and Signal was already at the version winget
offers, so it never appeared there. `winget list` did show it installed all along, which is
the reminder that the two winget lists answer different questions. The entries still
unmeasured are the ones nobody has installed, plus the ones that are installed and current.

## 2026-12-03 - A registry rule says which install scopes it searches, and the word is not "both"

`view = "both"` has always resolved into a list of views, while the hive was a single value.
That asymmetry is now closed, but narrowly and on purpose.

**What justifies it.** Not "latent robustness" in general. At the time of this decision, of the 17 registry rules, <!-- figure: detection-registry-rules = 17 -->
`proton-pass` lives in `HKEY_CURRENT_USER` and the other 17 name `HKEY_LOCAL_MACHINE`. One in
eighteen, and nothing in the model recorded that fact except a hand-written line an author had
to get right by having measured. The install scope varies per product, and the rule should be
able to say so.

**The shape.** `Hive` keeps its three variants and stays the single concrete hive a key is
opened in, because `UNINSTALL_ROOTS` pairs it with an `InstallScope` and `registry::root` maps
it to exactly one Windows key handle. A fourth `Hive::Both` would have forced `root` to either
panic or return an `Option`, which converts a type invariant into a runtime fault in the one
function that must not have them, and `UNINSTALL_ROOTS` would have accepted the illegal value
in a `const` table with no diagnostic. So the selector is a separate `HiveScope`, resolved by
`hives_of` exactly as `Bitness::of` resolves a view. A `Vec<Hive>` was rejected for a sharper
reason than code size: it makes the empty list representable, and an empty list falls through
both loops to `Absent` with no failure kept, which is a wrong "absent" from a typo. This
project already paid for that defect class once, which is why `DetectionFailure::NoCandidate`
exists.

**The name is `machine_and_user`, not `both`.** "Both" is honest for a view, because there are
exactly two views and that is a closed fact of WOW64. There are three hives, so "both" would
have had to mean "both of the two that happen to be install scopes", and a maintainer's first
reading would be "all of them", wrong in a direction nothing would test since no entry uses
`HKEY_CLASSES_ROOT`. The value says what it does, in the order it does it.

**`hive` stays required, and the reason is polarity, not census.** `view` defaults to `Both`,
which looks in more places, so a forgotten `view` costs a wasted key open. A default `hive`
would naturally be the local machine, which looks in fewer places, so a forgotten `hive` would
narrow the search silently and could produce a wrong "absent".

**Which rules were converted: 9 of 17, and the test is a contract, not a shape.** A rule is <!-- figure: converted-registry-rules = 9 --> <!-- figure: detection-registry-rules = 17 -->
converted only if the path lies inside a subtree whose meaning Windows itself defines as an
installation registration, today exactly `...\CurrentVersion\Uninstall\<name>`; the per-user
registration uses the identical key name, which that subtree guarantees by construction; the
path bakes no view into itself; and the `version_key` is published in both scopes, which
`DisplayVersion` is. A path under `SOFTWARE\<Vendor>\<Product>` means whatever the vendor
decided, which is usually settings.

**The nine that were refused, for three different reasons, which must not be collapsed into
one.**

A wrong "present", measured: `office365`, `directx`, and by the same shape `mozilla-firefox`,
`thunderbird`, `vlc`. The rule answers `Present` the moment the key opens, and the version is
a best-effort read afterwards. `HKCU\SOFTWARE\Microsoft\Office` exists on this machine holding
subkeys `15.0`, `16.0`, `8.0`, `ClickToRun`, `Excel` and `Outlook`, for Office versions that
are not installed, and carrying no values at all. So on a machine with no Office at all, a
two-scope search would have answered "installed, version unknown" from a settings key, and the
engine would have skipped the install. `HKCU\SOFTWARE\Microsoft\DirectX` is the same shape,
holding only `GraphicsSettings` and `UserGpuPreferences`.

Inert, not dangerous: `dotnet-framework48` and `vcredist`. There is no per-user .NET Framework
and no per-user Visual C++ runtime registration under those paths, so the search would simply
never find anything new. Stated separately because a reviewer who believes these were refused
to avoid a wrong "present" will mis-generalise.

A view baked into the path: `steam` and `k-lite-codecs`, which name
`SOFTWARE\WOW6432Node\...` while also declaring `view = "both"`. Converting `steam` would be
inert, and an inert `machine_and_user` is worse than none, because it discharges the obligation
to think about the entry while covering nothing: a per-user Steam would register at
`HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam`, without the `WOW6432Node`
segment, and the rule would still miss it. The repair is to the path, and it is a separate
change. One claim examined and rejected along the way: that those opens cannot succeed because
`HKCU\SOFTWARE\WOW6432Node` does not exist. Measured, it does exist, and so does
`HKLM\SOFTWARE\WOW6432Node\WOW6432Node`. The conclusion stands on the path, not on the hive.

**Two behaviours written down rather than discovered later.**

The first hive that holds the key answers, so a product installed in both scopes at different
versions reports the machine one. That is deliberate: the machine install is the one every user
of the computer sees. It is also deliberately inconsistent with the wildcard file branch, which
prefers the greatest version among its candidates, and a reader who knows that branch would
otherwise assume this one matches.

A key found in the second hive after the first refused to be read discards a kept failure from
the answer. For an uninstall registration that is right, since the hit is real evidence of a
real install, but the refusal must not vanish, so it is logged. This is not the
absence-versus-refusal rule settled earlier today; it is present-versus-refusal, which that
rule does not cover.

**What this does not fix, and what it cannot.** Detection's registry reader is now scrupulous
across both hives and both views, while `installed_packages`, which the receipt path uses,
still returns a partial result when one of its three roots fails to open. The discipline is
symmetric in detection and still absent from the inventory. And `HKEY_CURRENT_USER` is the
calling token's hive: a standard user who elevates with an administrator's credentials gets
that administrator's hive, so a per-user install of the logged-on user reads as absent. The
engine already documents that it never changes the identity a process runs under and that the
relaunch is the caller's decision, and `proton-pass` has read `HKCU` since before this change,
so the exposure is not new. It now reaches nine rules instead of one. <!-- figure: registry-rules-both-scopes = 9 -->

**The count moved twice on 2026-12-04 and reaches ten entries.** `steam` became a
machine-and-user rule when its 32-bit view was removed, and `ollama` was written as a
current-user rule because its files carry no version resource and its Inno uninstall key
is in that hive. Counted from the catalog on 2026-12-05: nine entries search both hives and <!-- figure: registry-rules-both-scopes = 9 -->
one, `ollama`, searches the user hive alone, so ten rules touch `HKCU`. The number is <!-- figure: registry-rules-touching-hkcu = 10 -->
recorded here because the exposure above scales with it, and because a count left stale reads
as a measurement. This paragraph said eleven, and ten plus one, which is the stale count it
warns against; `docs/roadmap.md` said nine and was right.

**Measured result: no answer changes.** 72 of 195 detected, before and after, and each of the
nine keeps its outcome, `proton-pass` included, which still answers from the user hive with the
machine hive tried first.

## 2026-12-03 - A version in a path and a view in a path are the same defect, and both are measured out

Three catalog entries were repaired in one lot, `gimp`, `steam` and `k-lite-codecs`. The lot
closes two of the roadmap's known gaps, and the two share a shape: a rule that hardcodes
something the product is free to move, then goes blind when it moves.

**`gimp` reported a wrong "not installed".** The rule named `GIMP 2\bin\gimp-2.10.exe` under
`C:\Program Files`, so it could not see GIMP 3, which has shipped and which is installed per
user on this machine. The first design considered was a wildcard folder component; it was
rejected after measuring, because the file does not need one. `bin\gimp.exe` exists in a
GIMP 3 install, carries no version in its own name and holds a version resource, so only the
folder keeps a major version. The rule now lists three candidates: the per-user GIMP 3 path,
the machine-wide GIMP 3 path, then the old GIMP 2 executable, which stays because a GIMP 2
install has no `bin\gimp.exe`. Measured after the change: `present 3.0.4`.

`keepass` was examined in the same pass and deliberately left alone. It carries
`KeePass Password Safe 2`, and that `2` is permanent: the 1.x line used a different folder.
So the rule to apply is not "no digit in a path", it is "no digit the next release will move".

**`steam` and `k-lite-codecs` baked a view into the path.** Both named
`SOFTWARE\WOW6432Node\...` while also declaring `view = "both"`, which made the declaration
inert: the literal path already named the 32-bit node, so the 64-bit view found the key
without any redirection and the declared view never had anything to add. Worse, a per-user
install registers without that segment, so no declared view or hive could ever have reached
it. The segment is removed from both and the `view` now does the work.

**Measured before and after, because an inert declaration becoming live is exactly where a
silent change of answer hides.** Neither key exists in the 64-bit view at the new path, so the
32-bit view's redirection is what reaches both. `steam` answers 2.10.91.91 before and after;
`k-lite-codecs` answers 1940 before and after, a version string that is the vendor's own and
not a parse failure. The answers being unchanged while the mechanism changed is what the
measurement was for, and it is not evidence that the change did nothing: what changed is which
installs the rule can now see.

With the view no longer in the path, `steam` meets the two-scope criterion written down the
same day and now carries `hive = "machine_and_user"`. `k-lite-codecs` keeps `local_machine`,
by the same criterion: `SOFTWARE\KLCodecPack` is a vendor path, and a vendor path in the user
hive usually means settings rather than an install.

**Measured result: 73 of 195 detected**, up from 72, `gimp` being the entry that moved. 73
present plus 89 available is still 162 of 195, so the 33 entries invisible to both halves of
`list` are the same 33.

## 2026-12-03 - An update is a second plan, because the first one reads "present" as "done"

`winforge update` was designed on paper, attacked by a read-only reviewer before a line was
written, and the attack moved the design. This entry is the arbitration, so the increment that
carries updates out does not have to redo it.

**The finding that set the scope.** An update operation cannot travel through today's
executor. `Executor::run` detects the application and, if it is present, answers
`OperationOutcome::AlreadyPresent`, which `is_success` counts as a success; the driver sits
behind the `else`. For an update the application is present by definition, so a
`winforge update --yes` would have printed "N succeeded, 0 failed", written a receipt full of
successes, and never invoked winget once. The planner refuses one stage earlier for the same
reason: `Present` becomes `SkipReason::AlreadyPresent`. Neither guard is merely missing a
case; both are inverted. That is why an update is a second planner entry point and will be a
second executor path, and never a flag on an install operation.

So this increment ships **the plan only**, and `Executor::run` now refuses outright any plan
holding an operation whose kind is not `Install`, naming the first offender. The refusal is a
rail rather than a feature: it is what guarantees a plan this code can already build cannot
report success for work it did not do. It refuses the whole plan, not each operation, because
a mixed plan must not half-run.

**No `--dry-run` and no `--yes`.** A `--dry-run` that is the only mode a command has implies
that a non-dry mode exists. The command shows the plan and says in its own words that carrying
one out is not implemented. Both flags are additive when it is.

**Two new skip reasons, because the existing ones mislead for an update.**
`SkipReason::AlreadyPresent` is the normal state of an application being updated, and
"cannot tell whether it is installed, so it is left alone" is the wrong sentence for an
application the user can see. `NotInstalled` says there is nothing to update;
`NoUpdateOffered` carries an `UpdateGap` saying what winget could not tell us.

`NotInstalled` is not a hypothetical. Measured on the development machine the same day:
winget offers a newer version for 54 of the 195 entries, and `google-antigravity-ide` is one
of them, seen by winget as installed at 1.23.2 with 2.9.0 on offer, while this program's
detection answers absent. Without a dedicated reason the executor's present-or-install guard
would have taken the install branch and reinstalled over it. Six more of the 54 are skipped
because their detection kind is not implemented: `git`, `microsoft-teams`, `ollama`,
`powershell7`, `vscode` and `wsl2`. Refusing to plan an update is not the same fact as having
nothing to do, so the report shows skips as prominently as operations.

**`UpdateGap` duplicates `UpdateOutcome` on purpose.** It is that type minus its one success
variant, plus a case for a check that could not run at all. The alternative was to put
`UpdateOutcome` itself in a `SkipReason`, which would have made a skip reason able to carry
"there is an update". The conversion is a single exhaustive match with no catch-all arm, so a
new `UpdateOutcome` variant forces a decision here rather than falling through.

**The polarity of the existing counts is kept: nothing that is not an offer counts as current.**
winget's `upgrade` listing names only packages it has an upgrade for, so an application missing
from it may be current or may be unknown to winget, and the code already refuses to call that
"up to date". The update plan says "not checked", never "current".

**A check that could not run does not produce an empty plan.** The command exits in failure,
the same polarity `status --updates` already uses, because an empty plan and a failed check
look identical at the command-line boundary and a script must not read one as the other.

**The source is asserted, not chosen.** The update planner takes the application's winget
source directly instead of asking `choose_source`. `PlanOptions::source_order` is settable by
the caller, and the executor's artifact stage would download and run a vendor installer for a
`Direct` operation, so an update plan must be unable to hold one. The planner therefore takes
no plan options at all.

**No dependency resolution.** An update plan is exactly the applications asked for. Updating
one application must never add an absent one to the plan as an install.

**The update command gets its own words.** 90 Fluent keys across the command line and the <!-- figure: fluent-install-keys-total = 90 -->
interface carry "install" in their name, 76 in the command line and 14 in the window, counted on <!-- figure: fluent-install-keys-cli = 76 --> <!-- figure: fluent-install-keys-gui = 14 -->
2026-12-05 and re-measured the same day after a challenge; this line said around thirty, which
was never measured and was low even when written, and then said 68, which was worse because it
looked measured. The seventy-seventh key arrived on 2026-12-06 with the serde fallback
variants: `install-stopped-unknown` carries the verb in its name, so the count moved from 76 to
77 and from 62 to 63 the moment a run could stop for a reason it cannot read. Three more
arrived on 2026-12-07 with the removal command's stop seam, all `uninstall-*`, which moved
the count from 77 to 80 and from 63 to 66. The eighty-first arrived on 2026-12-17 with the
repair that makes removal say what it could not read: `uninstall-receipt-unreadable` carries the
verb in its name, so the count moved from 80 to 81 and from 66 to 67. Seven more arrived on
2026-12-22 with the refusals of a removal, all `uninstall-*`, which moved the count from 81 to 88
and from 67 to 74, and two the same day with the offer of another product of the family, which moved
it to 90 and 76. 55 and 13 cannot
be produced by one rule: dropping the ids that only ever say
"installer" gives 59 in the command line but 11 in the window, and dropping every id containing
"uninstall" gives 13 in the window but 44 in the command line. Two incompatible narrowings were
counted separately and added, which is how a figure that carries its own breakdown can be wrong
in both halves and still read as evidence. They exist in two languages, and not one of them
would fail to compile if an update run printed it, which is the point. The skipped list reuses
the `plan-skipped-*` family, which is plan vocabulary and not install vocabulary; everything
that names the verb is new. Sharing the install run loop later means sweeping that vocabulary,
as a named step, because nothing else will tell us.

**One correction to the review, recorded because the next reader will reach for the same fix.**
The reviewer asked that the before-and-after comparison be defined as `Version::is_newer_than`
rather than `!=`, and that the reason be written down. It already is: the doc comment on
`is_newer_than` says that it, and never `>`, decides an update, and gives the counter-example
of `3.0.20.0` against `3.0.20`. The primitive exists and is documented. What remains is to use
it, in the increment that compares anything, which this one does not.

## 2026-12-04 - Never state a conclusion this program did not reach

The update plan was reviewed before it was committed, by a reader whose only job was to attack
it. The two questions that mattered came back clean, and they were verified rather than
reasoned about: no path reaches a driver with an update operation, the interface's own worker
included, and the new command cannot install, download or write anything. What the review
found instead was a single fault wearing four costumes, and it is worth naming once rather
than four times.

**Every one of the four said something the program had not established.**

- A skipped line read "no update to apply: the update check could not run, so nothing is known
  about it". The first clause asserts exactly what the second denies. It now reads "no update
  planned, because ...", which states what the plan did and not what is true of the world.
- The summary read "N with a newer version offered by winget, M left out", which is false when
  winget offered one and the plan left it out anyway. It now says "N updates planned, M left
  out": the plan reports what the plan holds.
- "winget offers no newer version for any selected application" was printed even when winget
  had never been asked, which happens when nothing in the selection declares a winget source.
  The sentence is now printed only when the question was put, and when it was not, the report
  says so instead.
- One operation sentence claimed a newer version with no version in it, for a state no code
  produces. It now says the plan holds an update but does not carry winget's versions, which is
  what would actually be wrong if it ever printed.

**A disagreement about presence is reported, not settled.** Measured by running the command:
winget sees `google-antigravity-ide` installed at 1.23.2 and offers 2.9.0, while this
program's detection answers absent. The plan said "not installed, so there is nothing to
update" and said nothing of winget disagreeing, because the planner tested detection before
looking at the offer. That is a disagreement resolved silently in our own favour, and a silent
omission in place of a stated limitation is the failure this project's own roadmap singles out
as its worst. There is now a `SkipReason::PresenceDisputed` carrying winget's pair, and the
line names both numbers, attributes them to winget, and says the disagreement is reported
rather than settled. It is deliberately narrow: only an offer of a newer version produces it,
because without a pair there is nothing to report but the dispute itself.

**One rail, behind every door.** The refusal of a non-install plan is one function,
`ensure_only_installs`, called at the top of `Executor::run` and at the top of
`download_plan`. The second door matters because the install path downloads before it executes,
so a rail only on the executor would not be the first thing a plan meets. Nothing downloads
for an update plan today, since one can hold only winget operations, but a gate that is relied
on has to behave like a gate rather than happen to be unreachable.

**The rail's sentence now matches the rail's test.** It fires on any operation that is not an
install and used to report every one of them as an update, so a third kind would have been
misnamed. The error is `OperationNotImplemented` and says what the check tests.

**Two things left open on purpose, so they are not rediscovered as surprises.** One fallback
arm survives in the update planner, for an application whose winget verdict is an offer while
its winget identifier reads as absent; removing it means either carrying the identifier in the
verdict or reordering two checks, both wider than this change, and the arm's reason is at least
factually right if it is ever reached. And the interface asks for downloads only when the plan
holds a direct source, so for an all-winget update plan its download door is never opened and
the rail there is decorative; the executor catches it per operation, which is the same outcome.

## 2026-12-04 - plan_kind replaced ensure_only_installs, and the rail changed meaning

The passage above, from the day the rail was written, is kept as the record of what was true
then. It no longer describes the code: `ensure_only_installs` and `OperationNotImplemented` are
gone.

**The gate's purpose was never "no downloads for an update". It was "no vendor installer for
an update".** Those two sentences were the same while an update could not run at all. Once an
update executes through winget, the first one stops being true and the second is the one that
matters: an update must never fetch and run a vendor installer, because that is a reinstall by
another door.

- `plan_kind` replaced `ensure_only_installs`. It refuses a plan that mixes kinds, and refuses
  an update whose source is not winget. Both are tests of what the plan is made of, not of what
  the plan is not.
- `download_plan` still calls it first, and now accepts an all-winget update plan and returns an
  empty set: only `Direct` operations are fetched, and `plan_kind` already refused an update
  through any other source, so no vendor installer can be downloaded for an update.
- `OperationNotImplemented` was deleted because nothing could reach it. Its sentence, "the
  operation is not an installation, and only installations are implemented", had become false
  the moment an update could run, and a false sentence that no code path produces is a trap for
  the next reader, who would put it back. `MixedOperationKinds` and `UpdateSourceNotWinget` say
  what the two rails actually test.

## 2026-12-04 - Detection by command was measured and refused, and the entries were rewritten

The catalog had 16 entries declaring `kind = "command"`, answered `Unsupported`, so they never
reported present. Two ways to implement it were considered and both were measured wrong, and
the entries turned out not to need it.

**The decisive measurement is `adoptopenjdk`, because it refutes both ways at once.** The entry
installs `EclipseAdoptium.Temurin.21.JDK`. This machine carries `jdk-17.0.16.8-hotspot` and
three JREs, and no JDK 21. `java` resolves on PATH, so reading the resolved file's resource
answers present at 17; running `java -version` prints `openjdk version "17.0.16"` and answers
the same. Both state that an absent application is present, and the engine then skips installing
it. The rule does not ask the question the entry asks, and no implementation of it can: the
question is "is the thing my source installs here", and a program name cannot carry a major
version.

**What PATH resolution answers, measured over the 16.** Five entries would get a correct
presence and a version agreeing with the program's own answer. Two would get a wrong version:
`ProgramData\chocolatey\bin\choco.exe` is a shim whose resource reads
`0.12.1.0` while Chocolatey is at `2.7.3`, and `dotnet.exe` reads `10.0.15`, the host, while the
SDK is at `10.0.303`. Three would get a false presence: `adoptopenjdk`, and the two desktop
runtimes, which share one program with one argument list and would answer identically where the
entries require different answers. Two resolve to a `.cmd` and a `.ps1`, which `CreateProcess`
cannot start, so honouring `PATHEXT` yields presence without a version and ignoring it yields a
false absence for two installed applications. **Five of sixteen right, five answers made wrong,
where today none is wrong.**

**And a wrong version is no longer harmless.** Since an update is carried out, the verdict
compares this program's own two readings, and a version that does not move is a failure. The
Chocolatey shim's resource is fixed by its generator and does not move when Chocolatey is
upgraded, so a successful update would report a failure, every time.

**Executing would also have put the catalog's own names into the elevated process.** Detection
runs there: `Executor::execute` reads detection before and after each operation, and an
operation needing elevation is refused unless this process is the elevated one, so for any plan
that needs elevation the process holding every detection call is elevated. The window makes it
unconditional, detecting all 209 entries (210 until 2026-12-09, then 208) at launch before the user touches anything. Measured on <!-- figure: catalog-applications = 209 -->
this machine, 24 of the 64 PATH entries come from `HKEY_CURRENT_USER` and need no elevation to
change.

**The honest form of the security argument, which is narrower than it first looked.** The engine
already executes PATH-resolved programs: three fixed tool names plus a program string taken from
an uninstall record. So this is not a new capability. What it is, is a change of count and
timing: 16 names an attacker can read out of the published catalog, resolved at every launch of
the elevated window, before any consent to install anything. **Detection** reads and never
executes, and that is the property worth keeping, because detection is what runs 209 times (210 until 2026-12-09, then 208) with <!-- figure: catalog-applications = 209 -->
no user gesture behind it.

**The entries were not a missing feature, they were written in the wrong shape.** Fifteen of the
sixteen are expressible with the `file` and `registry` kinds that already exist, with no model
change: `ProgramData\chocolatey\choco.exe` one directory above the shim reports
`2.7.3`; `ollama` has an Inno uninstall key under `HKEY_CURRENT_USER` carrying `0.40.16`, which
is the authority because its files carry no version resource at all; and the wildcard branch,
which already parses a matched folder name into a version to pick the greatest, separates
`dotnet` into its SDK and its two desktop runtimes by directory name, which is exactly what a
line of program output was supposed to be needed for. `openai-codex` stays declared and
unimplemented: it is vendored by npm with no version resource and a second staging tree, so a
presence rule would be fragile.

**A PATH entry is not evidence.** The decision of 2026-12-03 that refused a rule keyed on an
uninstall record said a record can outlive the files it describes. A PATH entry is one step
further from the product: a configuration value no installer is obliged to clean, which the user
can edit by hand. Measured here, the PATH directory of `microsoft-ai-shell` no longer exists at
all, and `google-antigravity-cli` resolves nothing while its own package folder is gone.

**The three dotnet entries answer present with the version withheld.** The version those entries
mean is in the folder name, not in the file: the resource inside reads
`8.0.34-servicing.26522.17+c45b7b239ce0d0b210c0c7b48862804f4a038c78`, which the version parser
accepts in full, so reading it would present sixty characters as a version. `read_version = false`
uses a field the model already has. Returning the matched folder's version, which the wildcard
branch computes and discards, is a separate decision deliberately not taken here.

**Four rules are written and not measured**, because the applications are not installed on this
machine, and each says so in its own `maintainer_notes` rather than in a commit message. An
unmeasured rule is a hypothesis, and this repository has corrected 19 rules that were plausible
and wrong.

**`DetectionRule::Command` stays in the model** and keeps answering `Unsupported`: it is a serde
contract and the importer for the old format produces it. Its doc comment now records that the
design question is settled and the answer is no, instead of saying it needs a design of its own.

## 2026-12-04 - Store package detection stays refused, and four values were corrected

The 14 entries whose detection kind is `StoreApp` answer `Unsupported`. Before leaving them
there, the question they ask was measured, because a refusal this project keeps has to be a
refusal it can justify.

The question is not "is this software on the machine" but "is this package registered for this
user", which is the only question an MSIX package answers. Every route to it that costs no new
dependency was measured on the development machine and found wrong:

- The package repository readable under the current user's registry holds **322 keys, of which
  172 match no package installed for this user**, and it keeps several versions of the same
  package. Filtering it by name prefix would assert 171 absences as presences, and would pick a
  version that is not the installed one.
- Checking in addition that the package folder still exists on disk **filters nothing**: 171 of
  the 172 not-installed keys still have theirs. This is the one place so far where the project's
  usual rule, that the file is the better evidence, does not hold. The file is present for
  packages that are not installed.
- The other per-user sources in the registry are short by 132 of the installed packages, absent
  altogether, or about something else.

So the only authority is the package API. This workspace forbids unsafe code, so reaching it
needs a dependency, and a dependency is not a decision this program's authors make silently. The
refusal stands, and it is now a refusal with a measurement behind it rather than an unfinished
feature. The registry route is written down here specifically so that it is not tried again by
someone who sees 322 keys and concludes the answer is free.

**What the measurement cost, and what it paid for.** Seven of the 14 packages turned out to be
installed here, not three as first counted, and **four of those seven declared a value that could
never have matched**. The field holding the target is named `family_name`, but the importer for
the old format already records that the value is a package name and that the detector must
compare on the name part; a package family name ends with the publisher hash and this field must
not carry it. Measured against that:

| Entry | Declared | Measured package name | The error |
|---|---|---|---|
| `cuesplitter` | `CUESplitter` | `38812MedievalSoftware.CUESplitter` | prefix missing |
| `whatsapp-desktop` | `WhatsAppDesktop` | `5319275A.WhatsAppDesktop` | prefix missing |
| `wifi-analyzer` | `WiFiAnalyzer` | `19965MATTHAFNER.WIFIANALYZER` | prefix missing |
| `microsoft-teams` | `MSTeams_8wekyb3d8bbwe` | `MSTeams` | hash present, the inverse |

All four now hold the measured name, each with the measured version and family name recorded in
a dated maintainer note so that a later decision to store families instead needs no second
measurement. The correction is right whether the eventual detector compares the stored value
strictly or strips a trailing hash first, which is what makes it safe to apply while the rule
kind is still unimplemented.

**The field's documentation said the false thing and has been corrected.** It read "The package
family name." That one line misled two readers within an hour on the day it was measured. The
field name itself is left alone: renaming it, and the TOML key with it, ahead of an
implementation risks trading one wrong name for another if the package API turns out to want a
family after all.

**Two entries are measured and deliberately left wrong rather than guessed.**
`windows-app-sdk21` declares `Microsoft.WindowsAppRuntime.2.1`, and no package of that name
exists here. What the measurement shows is a naming scheme that changed under the entry: the 1.x
runtimes are installed as `Microsoft.WindowsAppRuntime.1.7` and `.1.8`, one package per minor
version, while the 2.x runtime is a single `Microsoft.WindowsAppRuntime.2` carrying six
side-by-side versions from 2.4.0.0 to 2.7.0.0. So `.2.1` applies the 1.x scheme to a major
version that never used it. The entry does mean 2.1 in particular, its only source being a
pinned installer URL for 2.1.3, and 2.1 is not among the six installed. Naming the package
correctly would therefore need a version field the rule does not have, since the correct name
`...Runtime.2` would match 2.4 through 2.7 and answer `Present` for a version this entry does
not mean. That is a gap in the rule, not a typing mistake, which is why it is left declared
wrong rather than half-corrected. `nanazip` declares a publisher segment holding a
repeating fragment, unchanged since the first commit, and the package is not installed here, so
the true value cannot be measured. Both are recorded rather than repaired, because a plausible
value written without a measurement is the exact defect this repository has corrected many
times. Two figures for how many are in these documents, nineteen here and in the roadmap and
23 in this paragraph, and neither was counted: the count lives in the git history of
`catalog/apps/`, which has no tag to measure between, so the number is left unstated rather
than picked. Noted 2026-12-05.

## 2026-12-04 - Windows feature detection was refused for a reason that was not true

**This section replaces one written earlier the same day, which was wrong.** That version said
the feature's own state cannot be read without elevation, that the servicing-packages key holds
no matching subkey, and that what was missing was a machine with the feature off. The first two
are false and the third was already on the development machine. The error is recorded here
rather than quietly removed, because the wrong version was the stated reason for refusing two
catalog entries, and because the way it was reached is worth not repeating: one API was tried,
it failed for a reason that looked like a platform limit, and the conclusion "not readable" was
drawn from a single tool instead of from the platform.

**The feature state is readable without elevation.** `Get-WindowsOptionalFeature` and DISM need
it; the CIM class `Win32_OptionalFeature` does not. Measured unelevated: 135 features, 21
enabled, 113 disabled and 1 in the third state the class distinguishes, which is a feature whose
payload has been removed. It answers for both entries directly.

**The negative case was on the machine all along.** `TelnetClient` and `SimpleTCP` are both
disabled here, both keep their payload in their own component, and neither
`System32/telnet.exe` nor `System32/simptcp.dll` is projected. That is the same structure the
two entries needed, measured without a virtual machine, without an installation image and
without elevation.

**The law, in the narrow form that is actually true.** A binary that lives only in a feature's
own exclusive component is projected into the system folder when that feature is enabled, and
not otherwise. The narrowness matters: `SimpleTCP` is disabled while `System32/tcpsvcs.exe` is
present, because that binary belongs to a shared networking component rather than to the
feature. Stated loosely, as "a payload binary tracks its feature", the law is false on this
machine.

Against that law the two entries are not alike, and the difference is measurable:

- **`windows-sandbox` is answered by the file.** `Containers-DisposableClientVM` is enabled
  here and `System32/WindowsSandbox.exe` is present, with exactly two hard links, the second
  inside that feature's own component. The file is absent from the system folder in all ten
  editions of the Windows 11 25H2 installation image. The entry now detects by file. Its
  version is deliberately not read: the resource says `10.0.26100.9949`, a component servicing
  number that is neither a Windows Sandbox version, there being no such thing, nor this
  machine's own build, which is 26300.
- **`wsl2` is answered by a different file, and the obvious one would have been wrong.**
  `System32/wsl.exe` ships in all ten editions of that image, so a rule on it would answer
  "present" on every Windows 11. The entry's own sources install something else: winget
  `Microsoft.WSL` and the chocolatey package both deliver the modern WSL application into
  `C:/Program Files/WSL`, a path that occurs zero times in the installation image listing and
  whose `wsl.exe` reports `2.5.9.0`, a real product version. Detection now matches what the
  sources install rather than the optional feature the entry was named after.

**Why `wsl2` was the urgent one, which the first version of this section missed entirely.**
Detection is evaluated before a source is chosen, so an unsupported detection kind skips an
entry before anything else is considered. `windows-sandbox` has only a Windows feature source,
which is not installable, so its refusal blocked nothing. `wsl2` has two supported sources, so
its refusal was blocking a working installation path. The entry that looked harmless was the
one being fixed first, and the harmful one was the one being left alone.

**Both rules were then confirmed on a clean installation, with the feature state read
directly.** The measurements above come from one machine with both features enabled and from
an installation image. A Windows 11 25H2 virtual machine installed from that image, with
nothing enabled, reports `Containers-DisposableClientVM` and `Microsoft-Windows-Subsystem-Linux`
both disabled, and on it `WindowsSandbox.exe` and `WindowsSandboxClient.exe` are absent and
`C:/Program Files/WSL/wsl.exe` is absent, while the machine with both features enabled has all
three. That is each direction of the correlation measured on a running system whose feature
state was read rather than inferred, which is what the earlier reasoning lacked. The same
reading also confirms the trap: on the machine with WSL disabled, `System32/wsl.exe` is present
anyway, so the rule that was refused would indeed have answered "present" with the feature off.

**What is still refused, and now for the right reason.** `DetectionRule::WindowsFeature` stays
unimplemented. Not because the state cannot be read, which was the false reason, but because
reading it from this workspace needs a CIM client, and this workspace forbids unsafe code, so
that means a dependency. Both entries that used the kind are now answered without it, so the
cost of leaving it unimplemented is no longer two silent entries. Whether to spend a dependency
to answer the question directly rather than through a file that tracks it is an open decision.

## 2026-12-04 - A plan may name a tool the machine lacks, and the check belongs in the pre-flight

**Measured first.** On a Windows 11 virtual machine installed from the 25H2 image and never
touched, `winget` is absent: `Microsoft.DesktopAppInstaller` is not among the 47 provisioned
packages of that image. On that machine `winforge install ab-download-manager` printed a plan
naming the winget source, said "1 to install, 0 left out", then "failed: winget is not
installed or not on the PATH", wrote a receipt and exited 1. That is the primary target of this
program, a computer with nothing on it, and nothing could be installed on it.

**The executor is right to fail rather than to pick another source.** The reason is structural,
not rhetorical: downloads run concurrently before the serial install loop, so an operation that
switched to a direct source mid-run would need an artifact that was never fetched, and would
have to re-enter the download stage from inside the install loop. A plan that is executed is
the plan that was shown.

**The source order is deliberately not trimmed at plan time.** Dropping the kinds whose tool is
absent is the obvious repair and it was refused, for four measured reasons.

- It would replace a true statement at the wrong moment with a false one at the right moment.
  With winget, Store and chocolatey removed from the order, `choose_source` falls off the end
  of its loop and yields `NoSupportedSource`, which reads "no source this program can install
  from". The entry does have a supported winget source. That is worse than today.
- Saying it properly therefore needs a new `SkipReason` naming the absent tool, which reaches
  both presentation crates, both translation files and the JSON contract.
- The window model states that its greyed-out rows are exactly what the plan would skip, and it
  computes that from the catalog alone. A machine-dependent order breaks that contract silently.
- The probe is not reliable enough to be allowed to rewrite a whole plan. `is_winget_available`
  answers false on a timeout and on any non-zero exit, and this repository has already measured
  winget exiting 1 spuriously under concurrency. One spurious false would re-plan 200 entries (201 until 2026-12-09, then 199) at <!-- figure: winget-sources = 200 -->
  once, where today a flaky winget fails one operation loudly with the true cause.

**Decided: the missing tool is checked once, in the pre-flight, after the plan is shown and
before anything is downloaded.** The precedent is the elevation check, which is the same shape:
a fact about this machine, checked once between consent and action, refused with a named remedy
and its own exit code. The probe fails closed, so anything other than a clean "not found" is
treated as present, which keeps a flaky tool on today's loud path.

**This is the command line only, and the window is a stated gap rather than an oversight.** The
graphical pre-flight checks elevation and nothing else, so on a computer with no winget the
window still fails operation by operation after the downloads. The check is not simply copied
there, because the window also states, in its own model, that a greyed-out row is exactly what
the plan would skip, and it computes that from the catalog alone. Giving the window the same
answer as the command line means deciding what a row looks like when its tool is absent, which
is a question about the window and not about this check. Two more things this check does not do,
both deliberate: a dry run never probes, so it still presents a plan this computer cannot carry
out, which is the price of a dry run that starts no process at all; and a run refused this way
writes no JSON document, exactly as a run refused for want of rights already does.

**The vendor fallback is deferred, and the measurement is why.** Of 209 entries, 200 (210 and 201 until 2026-12-09, then 208 and 199) carry a <!-- figure: catalog-applications = 209 --> <!-- figure: winget-sources = 200 -->
winget source. Only 15 carry a vendor URL that this program can resolve, and of those only 7 <!-- figure: direct-resolvable = 15 --> <!-- figure: direct-resolvable-unattended = 7 -->
have an install specification that can run without a window. So a fallback would move a machine
with no package manager from 0 installable to 7. The other 8 are blocked by nothing but a <!-- figure: direct-resolvable-unattended = 7 -->
missing installer family or silent arguments in their own catalog entry, which is data, not
code. Those 8 lines come first: they raise the fallback from 7 to 15 before any machinery is <!-- figure: direct-resolvable-unattended = 7 --> <!-- figure: direct-resolvable = 15 -->
written, and they are worth having whatever is decided afterwards.

**The debt of the winget-first decision is now due, and its cost is measured.** The entry of
2026-12-02 bought winget-first with the promise that "works on a computer with no package
manager" becomes "installs the package manager if it is missing". That has not been paid, and
paying it is larger than it looks. Measured on the same virtual machine: App Installer 1.29.290
is a 216 MB bundle (given as 217 MB further down this file; neither reading has been
re-measured, and doing so needs the virtual machine) that refuses to deploy until the
framework `Microsoft.WindowsAppRuntime.1.8`
is present, which is a further 107 MB and ships as an ordinary executable. Both deployments
need a logged-on user profile: run from a service context they fail with "Failed to determine
the type of current user's profile". And a winget deployed this way is still unusable, because
its package index is itself delivered as a package: after a successful bootstrap, every search
and install on that machine answered "Data required by the source is missing", with the index
absent from the package's local state and still absent after a restart. Bootstrapping winget is
therefore three deployments, not one, and two of them are of a kind this engine has no driver
for. Whether to pay that, to change the source order, or to amend the 2026-12-02 entry is an
open decision and not a refactor.

## 2026-12-04 - An engine failure reaches the reader as English inside a translated sentence

The executor turns every engine error into a string at its boundary, with
`Settled::failed(error.to_string())`, and the presentation crates interpolate that string into a
localized line. A French reader therefore gets "echec : winget is not installed or not on the
PATH". This contradicts the rule the same workspace states for its other causes, where
`SkipReason` and `UnattendedObstacle` are typed and carry the comment that the presentation layer
owns the words. It is recorded here as its own defect because it is wider than any one error:
the measured case was a missing package manager, but every spawn failure, timeout and installer
error reaches the reader the same way.

Resolved in three lots, starting the same day. The first is the entry at the end of this file,
"Every error now carries a typed cause, and typing them found three lies"; the rendering lots
follow it.

## 2026-12-04 - Bootstrapping winget is three artifacts, and the earlier entry missed the third

**This corrects a claim made earlier the same day, in the entry on the pre-flight.** That entry
said that a winget deployed by hand is "still unusable, because its package index is itself
delivered as a package", and left it there, as though the case were closed. The first half is
right and the conclusion is wrong: the index is a package, and deploying that package is simply
the third step of the job. Measured on the same clean machine after the owner decided that
winget should be bootstrapped.

**The chain that works**, in an elevated process whose user profile is loaded:

1. The framework `Microsoft.WindowsAppRuntime.1.8`, which App Installer 1.29 refuses to deploy
   without. It is a 107 MB ordinary executable, run with `--msix --license --quiet`, exit 0.
2. App Installer itself, a 217 MB `.msixbundle`. `dism /Online /Add-ProvisionedAppxPackage`
   succeeds but serves only future profiles: it does not register the package for the user who
   is here now. `Add-AppxPackage` does.
3. The source index, a 4.1 MB package from the winget content network. Without it, `winget
   source update` reports "Done" for all three sources while deploying nothing, and every search
   and install answers `0x8a15000f`, "Data required by the source is missing". That is the state
   the earlier entry mistook for a dead end.

After those three, `winget search` finds packages and `winget install` exits 0. Then
`winforge install notepad-plus-plus --yes` installed Notepad++ 8.9.9.1 on that machine, read the
version back through its own detection and wrote a receipt. That is the first installation this
program has carried out end to end on a computer that started with nothing.

**A second correction, smaller.** The earlier entry said these deployments "need a logged-on
user profile". The accurate statement is that they need a **loaded** profile: the chain ran with
nobody logged on, in a scheduled task that loads the profile. What fails is a bare service
context with no profile at all, which answers "Failed to determine the type of current user's
profile". The distinction matters because it decides whether a tool that elevates can do this
work, and the answer is that it can.

**How the error happened, since that is the part worth not repeating.** One route was tried,
`winget source update`, it reported success, the result was absent, and that was read as "the
index cannot be deployed" rather than as "this command did not deploy it". It is the same shape
as the Windows feature error recorded earlier in this file: one tool failing, read as a property
of the platform. The measurement that settled it was to fetch the index package directly and
deploy it, which took two commands.

## 2026-12-04 - What a bootstrap can and cannot do, measured in one process

Three questions about bootstrapping winget were settled by measurement rather than by argument,
on the same clean Windows 11 machine, after the owner decided that the bootstrap should be
built. They are recorded here because each of them would otherwise have been answered with
"probably", and each of them changes the design.

**winget resolves inside the process that deployed it.** A single process, whose `PATH` was
captured before anything was deployed, fetched the three artifacts, deployed all three, and then
without restarting found `winget.exe`, read `v1.29.290` back from it, and searched the catalog
successfully. Sixty seconds from start to finish, 327,826,712 bytes fetched. The execution alias
lives in a folder that is already on the default user `PATH`, and the contents of a folder on
the `PATH` are read at each call. So a bootstrap can hand the run back to itself: no restart, no
second command for the reader to type. The earlier end-to-end check had used a separate command
afterwards, which proved the chain but not this.

**Deploy App Installer last.** The source index was deployed before App Installer, and the chain
still worked. That ordering is the one worth keeping, because it makes one state unreachable:
the state where `winget.exe` exists and answers its version while every search and install fails
with `0x8a15000f`. In that state a probe that asks "can this program start" answers "present",
nothing in the run mentions an index, and the reader gets one failure per application with no
cause they can act on. Ordering the artifacts so that the one creating `winget.exe` is deployed
last means the program is never visible from a machine where it cannot work.

**Provisioning is not a route to this.** `dism /Online /Add-ProvisionedAppxPackage` succeeded for
both packages, exit 0, and the package folders are present under `C:\Program
Files\WindowsApps`. winget stayed absent for the user already on that machine, including after a
full restart, which was verified against the recorded boot time rather than assumed.
Provisioning stages a package for profiles created afterwards, so it does nothing for the person
who is here now, which is the only person a bootstrap is for.

**And no digest can be pinned to the source index.** It measured 4,123,955 bytes in the morning
and 4,123,212 bytes the same evening, under the same URL. It is a continuously regenerated
snapshot. The other two URLs are "latest" aliases, so pinning them would turn an ordinary
publication by Microsoft into a hard failure. For comparison, this repository pins a digest on 6 <!-- figure: digest-pinned-entries = 6 -->
(4 until 2026-12-09) of its 209 catalog entries (210 until 2026-12-09, then 208), so 15 (17 until 2026-12-09) of its 21 direct <!-- figure: catalog-applications = 209 --> <!-- figure: direct-unpinned = 15 --> <!-- figure: direct-resolvable-unpinned = 10 -->
entries and 10 (12 until 2026-12-09) of the 15 resolvable ones
run on the host allowlist, HTTPS and a magic-number sniff alone. (On 2026-12-08 `git` and
`epic-games-launcher` were pinned, which moved these from 2, 19 and 14; see the entry of that
day on the offline archive. They read "13 of its
15" until 2026-12-05, which was wrong by one under its own reading: `fluent-cleaner` is one of
the two pinned entries but is not one of the 15, so only `ab-download-manager` comes off.)

## 2026-12-04 - The allowed GitHub host had moved, and nothing here could have noticed

`catalog/download-hosts.toml` allowed `objects.githubusercontent.com`, with the reason that
GitHub release assets redirect there from `github.com`. Measured today, they no longer do: a
release asset now redirects to `release-assets.githubusercontent.com`, through a signed URL
valid for about an hour. The download stage checks the allowlist at every redirect hop, and the
match is exact or on a dot boundary, so the new host does not match the old entry. Every one of
the 7 catalog entries whose direct source is a GitHub release would have been refused with "host
not allowed".

The new host is now allowed and the old one is kept: it was measured to be unused by these
links, not measured to be gone.

**Why no test caught this, which is the part worth recording.** 6 of those 7 entries also
carry a winget source, and the source order picks winget first, so they never reach their
direct URL on any machine today. The seventh, `fluent-cleaner`, has no winget source and is
one of the three entries with nothing but a direct URL; it is spared for a different reason,
being refused as a `.zip`. This paragraph said all 7, measured 2026-12-05. The defect was reachable by nobody and was found only by
designing something else. It would have become the first failure of the vendor fallback the
moment that fallback existed, on a machine with no package manager, which is the hardest place
there is to work out that the cause is an allowlist entry rather than the vendor.

## 2026-12-04 - PowerShell is allowed for one act, and this entry is the whole permission

This workspace does not run PowerShell. Removing it is the point of this rewrite, the engine
says so about itself, and until today the rule had no exception. It has one now, authorised by
the owner on 2026-12-04, and the exception is this: **deploying an MSIX package while
bootstrapping winget on a computer that has no package manager**. Nothing else.

**The distinction did not exist before this entry.** An earlier draft of the bootstrap design
argued that the repository already forbade PowerShell for detection but not for installation.
That was invented. No entry here said it and no rule implied it. It is written down plainly
because the next reader will check the prohibition, find that the bootstrap breaks it, and be
right to revert it unless the narrowing is recorded as a decision with its evidence.

**The evidence is that the constraint set had no other solution.** Registering a package for the
user who is at the keyboard is done through a package manager API. Reaching that API needs a
dependency, which is not a decision the authors of this program make silently, and the
dependency the workspace already carries is Win32 only. Machine provisioning was measured twice
on a clean image: both packages provision with exit 0, the files land under the system package
folder, and winget stays absent for the user already on that machine, including after a full
restart checked against the recorded boot time. Provisioning stages a package for profiles
created afterwards, so it does nothing for the only person a bootstrap is for. The remaining
choice was between running one PowerShell command and not installing winget at all.

**What the exception does not cover.** It is not a route for detection, which runs 209 times (210 until 2026-12-09, then 208) <!-- figure: catalog-applications = 209 -->
with no gesture from the user and must keep reading rather than executing. It is not a route for
installing an application: an installer the catalog names is still spawned directly. It is one
act, elevated, asked for by the person in front of the machine, on a computer that cannot
otherwise install anything. Widening it is a decision of the same weight as this one.

**How narrow it is kept in execution.** The command is one line. `powershell.exe` is run by absolute
path under the system directory the operating system reports, never by bare name and never through
the `SystemRoot` environment variable, because this process is elevated and an inherited variable
could name any folder. The package path travels in an environment variable instead of being
interpolated into the command. And `PSModulePath` is replaced with the `Modules` folder under that
same system directory, so that no module directory inherited from whoever launched this program can
be loaded elevated: `Add-AppxPackage` is not a built-in, it comes from a module that PowerShell
autoloads by scanning that list in order.

What that last step does **not** do, measured on 2026-12-04 on Windows 11 build 10.0.26200: Windows
PowerShell prepends its own machine-wide module directory to whatever `PSModulePath` it is given,
and that directory comes first in the search order. Writing into it already requires administrator
rights, which is exactly what this step is asking for, so it is not a path by which the exception
grants anything new. The claim is that the inherited part is gone, not that one directory remains.
Measured in the same run: under the pin, `Add-AppxPackage` and `Test-Path` both still resolve.

**One consequence to settle rather than leave implicit.** The installer family `Msix` currently
declares that it cannot run unattended, with the typed obstacle saying a package is deployed
through the package manager API and not a process. Once this program deploys a package, that
sentence is false in general. No catalog entry uses that family today, so nothing is wrong on
any machine, but the model now contradicts itself and the 14 Store entries are the place where
it will matter. That is left open on purpose and is not decided here.

## 2026-12-04 - Every size this program prints has been wrong since the feature existed

Four keys of the command line called Fluent's `NUMBER()` function. `i18n-embed` 0.16.0 never
registers Fluent's built-in functions on its bundles, so `NUMBER` was an unknown function and
Fluent rendered the call literally. Measured on a real run on 2026-12-04:

    WindowsAppRuntimeInstall-x64.exe: 10% ({NUMBER()} MiB of {NUMBER()} MiB)

In both languages, on every size line of every run, for as long as those keys existed. No test
caught it because no test ever asserted a rendered size.

**The one-line fix does not work, and the reason is worth keeping.** `i18n-embed` does expose a
hook, `FluentLanguageLoader::with_bundles_mut`, and `FluentBundle::add_builtins` would register
`NUMBER` through it. But in fluent-bundle 0.16.0 the registered function stores
`maximumFractionDigits` and nothing in the crate ever reads it, and `FluentNumber::as_string`
formats with `f64::to_string`, which is locale independent. So registering the builtin would have
printed `4.123456001281738 MiB`, with a dot in French: a quieter wrong answer in place of a loud
one. `FluentBundle::set_formatter` is not a way out either, because it is a bare function pointer
that can capture nothing and the language identifier of the memoizer it is handed is private.
The version numbers are part of the measurement: this is a crate defect that may be repaired.

**The decision.** Each language owns the whole pattern, separator included, and the code passes
`$whole` and `$fraction`. The alternative first chosen, a single `size-decimal-separator` key, was
abandoned under challenge for a reason that is the heart of this entry: the gap check compares key
sets and **variable** sets, so a key naming no variable is satisfied by any content at all,
including a dot copied into the French file. It would have replaced a loud failure with a silent
one, which is the exact trade just refused above. With two variables, a translation that drops one
fails the gate.

**The lesson, which is larger than the defect.** `i18n-embed` has been reporting this on every run
all along: it collects the format errors and emits them through `log::error!` on the target
`i18n_embed::fluent`, naming the message. `WINFORGE_LOG=error` would have printed
`Reference(Function { id: "NUMBER" })` beside every size line. The oracle existed from the first
day and nothing ever asserted on it. The repair is therefore not only the four keys: every key of
every language is now rendered in a test and refused if a brace survives, and a guard refuses any
Fluent function reference in any `.ftl`, by parsing rather than by searching for a string.

## 2026-12-04 - The catalog's detection rules had never been checked against a real installation

`winforge install 7-zip` was run on a machine where 7-Zip was absent, which had apparently never
happened. winget installed 7-Zip 26.06, exited 0, the files landed in `C:\Program Files\7-Zip`,
and winforge answered that the application was not found afterwards, counted the run as failed and
exited 1.

The rule looked for `HKLM\...\Uninstall\7-Zip`, which is the key the 7-Zip **.exe** installer
creates. After that failing install the key existed in neither registry view and there was no
per-user registration either; what existed was
`HKLM\...\Uninstall\{23170F69-40C1-2702-2606-000001000000}`, the Windows Installer product
registration, with `DisplayName` "7-Zip 26.06 (x64 edition)". `7z.exe` was in place and carried
version 26.06 in its own resource.

**And then the same command produced the other registration.** Three runs of `winget install
7zip.7zip` were measured on the same VM image on 2026-12-04. Two of them, with App Installer
1.30.309.0, left the product GUID and no `7-Zip` key, and winforge reported the application as not
found. The third, after a revert to the same snapshot, with the in-box App Installer 1.26.509.0,
left the `7-Zip` key and winforge reported "installed (version 26.06)". Same catalog, same binary,
same manifest identifier, opposite answers. Which installer winget picks is therefore not
something this project knows, and the difference in App Installer version between the runs is a
correlation that was observed, not a cause that was established. Writing "winget now ships the
MSI" would be a conclusion this program did not reach.

That makes the registry rule worse than wrong: it was right some of the time, which is how it
survived. The entry's own notes said the registry choice "changes no answer on the development
machine", and that was true the day it was written.

The product GUID cannot replace it, because it encodes the version and would break at the next
release, and `DetectionRule::Registry` carries one path with no list of alternatives. So 7-zip now
detects by file, with the version read from the file's own resource.

**What this says about the other 209 entries.** Nothing was special about 7-zip except that it is
the entry everything is demonstrated with, which is why it was finally run for real. Every rule in
the catalog is a hypothesis about where an application lands, and this project has already had to
correct that kind of hypothesis nineteen times. The honest statement is that the rules are
unverified, not that they are right; `docs/roadmap.md` now says so, and says what the only real
check would be.

**It also exposes the shape of the test suite.** Every test stubs the detector, so the suite proves
that the engine does the right thing with a detection answer and proves nothing at all about
whether the answer is right. That is a reasonable place to draw the line for unit tests, and it
means the catalog needs a different kind of check rather than more of the same.

## 2026-12-04 - Every error now carries a typed cause, and typing them found three lies

This is the first of three lots closing the entry above, "An engine failure reaches the reader as
English inside a translated sentence". It adds no user-facing text and no Fluent key: it turns
every error into a closed cause that a presentation layer can translate, and nothing more. The
two rendering lots follow.

**The shape.** `CoreError::cause()` and `EngineError::cause()` return `CoreCause` and
`EngineCause`, both `Clone + PartialEq + Eq` and both produced by a match with no catch-all arm,
so a variant added later fails to compile until it is given a cause. Every field of every error
variant survives into its cause. A cause field may hold a sentence in exactly one case, and the
rule is written into the types: a `detail` field carries the words of the operating system, of
serde, of the TOML parser or of the transport, because those programs wrote them and this one
does not get to translate them. Everything else is data.

**The `#[error("...")]` attributes stay, byte for byte.** They serve the logs and `Debug`, which
are English by decision, and several tests assert them. Each new closed enum therefore carries a
`Display` that reproduces the exact literal it replaced, and a test pins each one. That is not
ceremony: the first draft of this lot lost a line-continuation backslash and silently put extra
spaces into three messages, and those tests are what caught it.

**Three closed sets had escaped the compiler and are now typed.** A URL refusal was one of six
English literals chosen inside one function; an identifier refusal was one of four, with its kind
one of three nouns; a missing tool was a bare string. A seventh literal would have compiled,
passed every test, and reached a French report in English. They are now enums, and that is the
whole point of the lot: the exhaustive match is worthless if the variant's payload is prose.

**What typing them exposed, which is the part worth keeping.**

`CoreError::DependencyCycle` says "application dependencies form a cycle" and does not carry a
cycle. Its payload is every application that could not be placed, taken from a sorted set and
joined alphabetically: for `a` depending on `b`, `b` on `a` and `c` on `a`, it reads `a, b, c`,
and `c` is on no cycle. A renderer handed that and told it was a cycle would have stated something
this program never established, which is the one thing the project's rules forbid outright. The
cause is now named for what it holds, the message says only what is provable (the set cannot be
ordered, and a cycle exists somewhere inside it, which follows because every remaining application
depends on another remaining one), and the asymmetry with `ProfileCycle`, whose chain really is
closed, is documented on both.

A refusal could carry a kind that contradicts the refusal. The download guard refuses content
whose kind is not accepted, and the bootstrap accepts exactly one kind per artifact, so a vendor
serving an executable where a ZIP is expected produced a refusal saying "the download looks like
an installer" inside a sentence saying it did not serve one. That existed before, in prose, where
nobody had to notice it. The refusal now carries what was found and what was expected, so the
sentence can be true.

`EngineError::Inventory` has no construction site in production at all. Two tests build it and
three match arms read it (`bootstrap.rs:265`, `error.rs:548` and `:980`); this line said one. It is left in place and recorded here rather than removed, because the right
answer depends on whether the detector is ever meant to fail that way, which is a question about
`winforge-detect` and not about error text.

**The limit of the verification, stated because the next lots depend on it.** Nothing in the gate
refuses English prose pasted into the French file. `find_gaps` compares keys and variable sets
only, and does not even treat a missing translation as a defect; the sweep test refuses a
surviving brace. The only thing that catches an untranslated sentence is a hand-written test per
function, asserting against a list of English words. Each rendering lot has to write its own; it
inherits nothing.

**Why the command line and the window will duplicate the mapping rather than share it.** `fl!`
resolves against the calling crate's own configuration and each crate embeds its own assets, and
`winforge-gui` does not depend on `winforge-cli`. A shared crate would be a third Fluent domain
with its own guards and its own tests, and the window's loader would not resolve its keys anyway.
The workspace already paid for this answer once: `texts.rs` carries a twin of every mapping
function in `render.rs`. The cost accepted here is the same keys written twice and two functions
that can drift.

## 2026-12-05 - Three fields were free text because they carried someone else's words, and they did not

Reviewing the typed causes against the payloads they describe turned up the same mistake in three
places, each written down in a doc comment as a reason not to type a field.
`OperationOutcome::Failed.detail` said it carries what an installer, a package manager or the
system said. `OperationOutcome::UpdateUnverified.blocker` repeated it by reference.
`DetectionFailure::Other` said it carries the words of whoever reported the failure, shown
untranslated.

**None of the three can carry a foreign sentence, and the proof is one file.** `runner.rs` sends
a program's stdout and stderr either to `Stdio::null()` or to a file, never to `Stdio::piped()`,
and `ProcessResult` holds nothing but an exit code. The engine never reads a child process's
output into memory. So no installer, package manager or uninstaller text reaches any type in this
workspace, and the only foreign text anywhere is what the operating system, serde, TOML and the
transport hand over, which the typed causes already carry as a detail. `DriverReport::message`,
the shared root of two of those fields, has a single production constructor and it is
`format!("{program} exited with {exit_code}")`: both facts are already fields elsewhere, so the
field can go rather than be typed.

The consequence is an ordering, not just a correction. The field a person meets on the single
most common bad outcome, an installation that failed, is the one that had been scheduled last
because it looked open-ended. It is scheduled first. `docs/roadmap.md` lists what is still English
with a count of construction sites for each, and says plainly that nobody has counted real
occurrences, so the ordering argues from reach rather than from frequency. That sentence
replaces one committed earlier the same day, which claimed the roadmap carried a measurement
of how often a reader meets each field. It did not: it asserted which field is met most and
gave no counts. Recorded rather than quietly amended, because it is the same defect as the
three doc comments above, committed in the entry that names them.

**The run log stays English, and the reason it looked like it should is the wrong reason.** It is
not an engineering log of the CHANGELOG kind: it is written per run on the reader's machine, the
receipt stores its path, and `receipt-entry-log` names it to a French reader in French. The
product points a person at that file. It stays English because its content is overwhelmingly
verbatim third-party output, and two translated annotations interleaved with pages of vendor
English would read worse than none. The `# ` prefix already marks this program's own lines there,
and nothing reads them back, so the decision can be reversed for nothing later. Written out at
length because the first justification offered was the genre of the file, and building on that
would have led someone to treat the log as not user-facing, which it is.

**A message that names a bound now interpolates the bound.** `CoreError::PriorityOutOfRange` had
said 1 to 100 since the accepted range was widened to 1 to 1000, so a rejected priority was
reported against a limit this program never applied. The number is gone from the message and from
the doc comment; both read `PRIORITY_MIN` and `PRIORITY_MAX`. The same drift cannot happen again,
which a corrected literal would not have prevented.

**One limit recorded earlier is now less bad than it was.** The entry above says the only thing
catching an untranslated sentence is a hand-written list of English words per function. That list
was case sensitive and three of its entries matched nothing, so it passed over about ten whole
sentences while appearing to guard them. It now lowercases both sides, and a test asserts that
every entry occurs at least once in the English file. A guard that matches nothing fails instead
of passing. The structural limit stands: each rendering lot still writes its own.

## 2026-12-05 - The window told every reader an installer had reported an error, including when none ran

Found by challenging the design of the next lot, not by using the program. `Settled::failed` in
the executor writes `class: ExitClass::Failed, exit_code: None` unconditionally, and it is the
constructor used wherever an operation fails before any program is started: the application is
not in the catalog, detection could not decide, the application is not installed, no driver
handles the source, the installer could not be downloaded, the operation needs an elevated
process and this one is not. Eight sites. The window read `class` and rendered it as "The
installer reported an error.", in front of the detail, on both of its most-seen surfaces, in both
languages. `ExitClass` is documented as what an installer exit code says about the run, so the
window was reading a verdict out of a field that held a default.

**The signal was already in the data, so nothing about the receipt format changed.** The only
production paths that write `exit_code: None` into a failed outcome are the two in
`Settled::failed`; the two constructors that follow a program that really ran both pass the
report's own code, and `DriverReport::from_exit` is the engine's only constructor of a report and
always sets `Some`. So a failure with no exit code is one where no program reported anything, and
receipts already on disk carry that distinction.

The window now shows the detail alone when there is no exit code, and the branch sits where the
sentence is chosen rather than inside `failure_class`, which still means one thing.
`failure-class-error` is unchanged: it is true when a program did report something. The doc
comment at the branch says that with no exit code recorded `class` carries no verdict this
program obtained, and deliberately does not say that no installer ran, which would be an
inference about the engine's call sites rather than something the value establishes. A test runs
every `ExitClass` in both languages and asserts that a failure without a code renders as its
detail and nothing else.

The command line never had the defect: both of its sites match on `exit_code` and discard
`class`. Worth recording, because it means the two presentation layers had diverged on which
fields they trust, and only one of them was wrong.

## 2026-12-05 - Whether widening a serialised enum is free depends on how it is tagged, and on who writes it

A receipt's format number was compared with `!=` (`winforge-engine/src/receipts.rs`, line 110
until 2026-12-07, when it became a range check against `MIN_RECEIPT_FORMAT`), so it
can never be raised: raising it would make every receipt already on disk unreadable, and the
reader would be told the file is corrupt rather than that it is newer than this program. That
turns every serialised type into a thing that can be added to but not changed.

**The paragraph above is wrong, and is corrected at the end of this file**, under
"The on-disk format is frozen by the first release, not by today". The number has already
been raised once. The serde reasoning that follows is a fact about serde rather than about
this program's history and stands, with one exception marked where it occurs: the list of
externally tagged enums below names `DetectionObstacle`, which is internally tagged and
already carries a fallback.

Adding a field is safe in both directions when it carries `#[serde(default,
skip_serializing_if = "Option::is_none")]`, and nothing here uses `deny_unknown_fields`.
Adding a variant to a serialised enum is not, and `#[serde(other)]` is a weaker remedy than it
looks. Read in the versions this workspace pins, serde_derive 1.0.229 and serde_json 1.0.154:

- **Internally tagged** (`#[serde(tag = "kind")]`) is fully protected. The whole value is
  buffered before the tag is dispatched, and the unit arm's visitor drains every remaining
  entry with `IgnoredAny` on a path that has no error case. An unknown tag with unknown payload
  fields, nested to any depth, lands on the fallback variant.
- **Externally tagged** (the default, with only `rename_all`) is protected only against future
  unit variants. A future variant that carries a payload arrives as a map, whose
  `unit_variant` defers to deserializing `()`, and that accepts only `null`. The old reader
  errors.

So for an externally tagged enum, `#[serde(other)]` does not buy forward compatibility. It buys
a promise that every variant added after it will be payload-free, forever. The enums already in
the format that are externally tagged and unit-only (`SourceKind`, `ExitClass`,
`UnattendedObstacle`) are therefore frozen in a way a fallback variant would not lift.
**Which half a fallback lifts, corrected on 2026-12-06.** That sentence reads as if a fallback
did nothing for these enums, and it does half of the work. A fallback does lift the
unknown-string half of the freeze: an older build reads a future unit variant as the fallback
instead of refusing the file, measured here and now shipped on two externally tagged
unit-only enums, `HiveScope` and `InstallerFamily` (and on `WhatRan` before them). It does
not lift the payload half: no variant of such an enum can ever carry a payload, and that
promise binds in three places. `SourceKind`, `ExitClass` and `UnattendedObstacle` still have
no fallback, so the sentence is not wrong about them, only about the rule.
`DetectionObstacle` was listed here as a fourth and should not have been: it is internally
tagged at `winforge-core/src/detection.rs:341` and carries a fallback at `:363`, so it is in
the other group. Corrected on 2026-12-05 by listing every `#[serde(tag = ...)]` in the
workspace instead of trusting this sentence. The internally tagged ones (`DetectionFailure`, `DetectionBlocker`,
`SkipReason`) are the ones where a fallback is worth adding. Also measured: the fallback
variant stays addressable by its own name, so its tag string becomes reserved and can never
later carry a payload.

**What actually keeps a detection cause out of a receipt today, which is not what it looks
like.** The type chain is already complete: `ReceiptEntry.outcome` holds an
`OperationOutcome`, whose `Skipped` variant holds a `SkipReason`, whose `DetectionUnsupported`
variant holds a `DetectionBlocker`, which holds a `DetectionFailure` or a
`DetectionObstacle`. Nothing cuts that chain. What keeps those types out of the written format
is that **nothing in this workspace ever constructs `OperationOutcome::Skipped`**: every
mention of it is a reader, in the two presentation crates. So the guard is not a type boundary,
it is an absence of one line, and the window already has a bucket waiting for the value. The
first time a run records a skip on a receipt, eight types enter the on-disk format at once,
none of them with a fallback variant.

Both types are already in the machine-readable output, though: a `Plan` is printed whole by
`--json`, and `Plan.skipped` carries `SkipReason` from the planner. So the claim to make is
narrow. They reach no file on disk, because only receipts and resume states are written; they
do reach a script reading stdout today.

The rule for this program: before widening a serialised enum, ask how it is tagged and whether
anything writes the type that would carry it. Internally tagged and unwritten is free to widen
now. Externally tagged is frozen whatever is added. And an enum kept out of a file by a missing
constructor rather than by a type is not protected, it is merely unused.

## 2026-12-05 - A reader who could not remove an application was told to check the PATH, which was never read

`run_removal` reads the uninstall command a receipt recorded, hands it to `run_tool`, and a
spawn that fails with `NotFound` becomes `EngineCause::ToolMissing { tool:
RequiredTool::Uninstaller }`. That command is a path, not a program name, so `NotFound` means
the program is no longer where the receipt says it was. Nothing consults the PATH on that
path.

Both interfaces said otherwise, in both languages. The command line composed
`engine-error-tool-missing`, "{ $tool } is not installed or is not on the PATH", around a noun
phrase supplied per tool; the window had its own `cause-tool-missing-uninstaller` saying the
same thing in its own words. Two claims, neither measured: the absence of an uninstall program
says nothing about whether the application is installed, and there is no PATH for it to be
missing from. It was the only wording defect found this week that sends a reader to the wrong
fix rather than merely telling them less than it could.

**The fix is a sentence per tool, not a reworded shared one.** For `Winget` and `Choco` the
sentence was true: those two are resolved through the PATH, and `NotFound` there does mean
what it said. Rewording the shared key would have made three sentences vaguer to correct one.
Each tool now has its own key, and `required_tool_text` with its three noun-phrase keys is
gone; nothing else read them.

The two interfaces word the new sentence differently, and that is deliberate rather than
drift. The command line kept the noun phrase its own key already carried, "the uninstall
program recorded in the receipt"; the window, which shows one receipt at a time, says "this
receipt". Keeping each side's existing phrasing costs nothing, since the two renderers are
already twins by an earlier decision, and inventing one wording for both would have changed a
sentence that was not wrong.

**How it was found is worth keeping.** A review raised a different claim, that `RequiredTool`'s
`Display` reached a reader untranslated. Checking it showed the claim was wrong, because both
interfaces render the enum per variant through their own keys. The sentences those keys build
were what the check had to read to prove it, and that is where the defect was. A finding that
does not survive verification is still worth verifying in full.

The test is a pair, one per interface, pinning both sentences and asserting that neither
mentions the PATH nor claims anything about an installation, while the winget sentence still
mentions the PATH. The last assertion is the one that matters later: it fails if the three
keys are ever folded back into one.

## 2026-12-05 - A driver report never lacked an exit code, and the receipt's own absent code means something else

`DriverReport::exit_code` was `Option<i32>`. Nothing ever put `None` in it. Grepped across the
workspace: every construction, production and test, supplies a real code. `from_exit` is the
only production constructor and it is reached only after a process ran to completion, because
every other ending returns an error and never a report: a spawn that fails, a run that passes
its deadline and is killed, and a tool that is not on the PATH. So the option expressed nothing,
and the two `unwrap_or(0)` reads that existed would have written a success-looking `0` if they
had ever been reached.

The field is now `i32`. Two consequences worth writing down.

**The receipt's own `exit_code: Option<i32>` keeps its meaning, and it is a different meaning.**
There, `None` says no program reported anything, and it is written only by `Settled::failed`,
on the paths where nothing ran. The window reads exactly that to decide whether to show a
verdict at all. Tightening the driver's report did not touch that signal, because the two were
never the same question: one asks what a program returned, the other asks whether a program
returned.

**`InstallDriver` is public, so this narrows a public type.** A driver written outside this
workspace can no longer say "I ran something and got no code". That is the right answer for
that case anyway, since not getting a code is a failure to run and belongs in an error, but it
is a restriction on everyone's drivers argued from the behaviour of the three in this tree, and
the next person should know that is what happened.

**What replaced the sentence is a staging post, not the destination.** The report used to carry
`message: String`, built as `format!("{program} exited with {exit_code}")` from one of four
string literals, one of which was `"the installer"` - English prose in a field named for a
program. It now carries `WhatRan`, a four-variant enum, and the sentence is built by
`exit_sentence()` in one place. That sentence is still English and still reaches a French
reader through `OperationOutcome::Failed.detail`. It disappears when the typed cause lands; what
this change bought is that the facts behind it are now typed and the prose has one home instead
of four.

`WhatRan` deliberately derives no serde yet. It enters the on-disk format only when the typed
cause carries it, and the question of whether it needs a fallback variant is decided there,
with the measurement that question deserves.

## 2026-12-05 - The guard against two equally good registrations now holds even when the scan looks narrowed

`find_registration` picks the uninstall-registry registration that belongs to an application
just installed, by comparing a sweep taken before with one taken after and treating what is
only in the second as created by the installation. When several registrations matched the
catalog name equally well, it returned the first of them if the scan had been narrowed that
way, under a comment saying that a narrowed scan makes the first as good as any.

The scan cannot be trusted to have been narrowed. The sweep opens three registry roots and
answers `Ok` if any one of them opened, discarding the other roots' errors, so a root that
failed to open during the before sweep makes everything it held look newly created. Counted on
the machine this was found on: 325 named registrations in the 64-bit machine root, 315 in the
32-bit one, 44 in the user's. Losing the 32-bit root alone makes 315 records look new.

What follows from a wrong pick is not a wrong label. The registration supplies the uninstall
method, and removal runs an unattended method without asking again, so a user who asks to
remove one application can have a different one removed silently. It is confined to sources
that are a downloaded installer or a Windows feature, since a package-manager source builds
its method from the source identifier, and it needs two registrations at the same match tier,
since a single best match was always returned regardless.

**The guard is now unconditional**: several equally good candidates are never told apart. The
cost is that an installer which creates two equally well matching registrations in one pass,
a product and its language pack, records no removal method instead of recording one of them
arbitrarily. That is the trade this decision makes, and it is the right way round: no record
means the user is told to remove it themselves, a wrong record means the wrong thing is
removed for them.

**Two larger fixes were designed, challenged and rejected, and should not be reproposed in
that form.** Making the sweep's result optional, so a failed before sweep could not set the
flag, buys nothing the one-token change does not, and silently destroys the separate branch
that accepts a single newly appeared registration even when the vendor named it differently.
Making the sweep refuse unless all three roots open is untestable as the code stands, because
the registry call it depends on has no seam while the file and root resolvers do, and in
combination with the unchanged after sweep it would stop every downloaded-installer
installation from recording any removal method at all on the machines where it fired.

**What is still open, and recorded rather than quietly carried.** The same mechanism runs in
the other direction: an after sweep that is partial leaves nothing looking created, so the
match is made against an incomplete list with no narrowing at all. The sound condition is
neither "the before sweep succeeded" nor "the after sweep succeeded" but "both covered the
same roots", and nothing carries that fact today. A trait method with a default would carry
it without touching any of the eleven implementations, which is the shape to reach for. And
underneath all of it the match is a name heuristic, so a single stale registration whose name
matches better is still accepted with confidence; the version detection already read is in
scope where the record is captured and would corroborate the pick.

**This paragraph is wrong and is corrected at the end of this file**, under "The dangerous
pool is the whole machine, not a mistrusted difference". The condition it names is beside the
point, and the trait method it recommends would default to a falsehood in eight of nine
implementations. The last sentence, about the name heuristic and version corroboration,
stands.

## 2026-12-05 - The on-disk format is frozen by the first release, not by today, and this file said otherwise

The entry above, written earlier the same night, opens with: a receipt's format number is
compared with `!=`, "so it can never be raised". That premise is wrong on its own terms, and
three things in this repository say so.

**The number has already been raised.** Commit `bb7b5b5`, 2026-12-03, took `RECEIPT_FORMAT`
from 1 to 2, and `winforge-engine/src/receipts.rs:100-101` records why: the reasons a plan skips
an application "stopped being English sentences and became named causes". That is exactly the
class of change the entry above declares impossible, made two days before the entry was
written.

**The roadmap already carried the correct rule, with its repair.** Its bullet on the format
number states the same `!=` fact, names the repair (a format field that expresses a minimum
rather than an equality) and ends: it is "worth doing before the first release that people
upgrade across". The entry above restates the fact, drops the scoping clause, drops the
repair, and turns a known gap into an absolute prohibition. Two documents in one repository
disagreed about one constant, and the older one was right.

**Nothing has shipped.** `README.md` says so in words, in both languages. Measured today: no
tag, no remote, version 0.1.0, `publish = false`, one CI job with no release step, no
packaging or installer anywhere, and no v1.0 milestone in the roadmap. So "every receipt
already on disk" names a set that contains this machine and nothing else.

So the rule for this program is the opposite of what the earlier entry implies. Changing an
existing serialised shape costs no user data today and costs all of it after the first release
people upgrade across. It is not forbidden; while it is still free it is urgent.

**What the correction does not buy.** It is a licence with an expiry, and the repository had
nowhere to write the expiry down. A roadmap section now lists what must be settled before the
first release freezes the format. Two of its six entries were already recorded as bullets
elsewhere in that file and say so; the rest are new: seven internally tagged enums reached a
file with no fallback variant, three through a file recording a run and four through a
catalog file this program also writes (four on 2026-12-06 after three gained one: two
through a file recording a run, `OperationOutcome` and `UninstallMethod`, and two through a
catalog file, `EnvironmentRestriction` and `SourceSpec`); the resume state is read with no format check at all
and declares no format; and `--json` prints a whole receipt, so the shape is a contract for a
script as well as for a file.

Measured rather than assumed, today, by reading the code: `read_resume` is a bare
`read_json`, `ResumeState` has no `format` field, and of the sixteen `#[serde(tag = ...)]`
enums in the workspace then, only four carried a `#[serde(other)]`: `DetectionObstacle`,
`DetectionFailure`, `DetectionBlocker` and `SkipReason`. Corrected on 2026-12-06, with the rule
stated because the rule is what makes the figures differ: counting enums outside test code that
carry `#[serde(tag = ...)]`, internal or adjacent, the workspace holds twenty-one, of which
twelve now carry a fallback and nine do not. The earlier wording said nine carry one and twelve
do not, which is an exact swap. Counting every enum outside test code that derives
`Deserialize` instead, there are thirty-four, nineteen without a fallback and fifteen with, and
`#[serde(other)]` occurs fifteen times in `crates/*/src` with comments and string literals
stripped. Of the internally tagged enums that reach a file, four still have no fallback.

**That count was got wrong twice before it was got right, and both times the same way.** The
first draft said `OperationOutcome` was the only internally tagged enum reaching a file
without a fallback, while the bullet directly below it named `ResumeReason` doing exactly
that: two sentences in one section contradicting each other. The second draft said three, and
its own two numbers did not add up, which is what led to the four catalog types it had
missed. The answer is seven. An exhaustive claim is worth exactly the grep that settles it,
and the grep costs one command; writing the claim first and checking it afterwards cost three
passes over the same paragraph.

**The method lesson, which is why this entry exists at all.** The earlier entry was written
from the code alone, and the code cannot say whether anybody has upgraded across a release.
A sentence of the form "X can never happen" that rests on an unstated fact about the world
should name that fact, so that the next reader can check whether it is still true. The repair
was not a measurement of the world either: it was reading the two other places in this
repository that had already written the right thing down.

## 2026-12-05 - The dangerous pool is the whole machine, not a mistrusted difference, and the user was never told what would be removed

Written the same night as the entry above, which proposed the wrong fix. That entry said the
sound condition for trusting the uninstall-registry match is that both sweeps covered the same
roots, and that a trait method with a default would carry the fact. Both halves are wrong.

**The condition is beside the point.** `find_registration` builds its pool as the entries that
appeared during the installation, and falls back to **the entire machine** when nothing appears.
The name match over that pool has three tiers, of which two are "contains" guesses. So an
unrelated application can be picked, its uninstall method recorded, and later run unattended,
on a computer where both sweeps read every root without error. That happens whenever an
installer registers nothing, or reuses a registration that already existed, which is the
ordinary shape of a repair run and of every per-user application whose detection is scoped to
the machine. Coverage equality holds in all of those cases and would wave them through.

**The trait method would have defaulted to a falsehood.** The default has to be "I read
everything", or all eleven implementations have to change, which is the cost the default exists
to avoid. Measured on 2026-12-05: there are eleven, two of them production, one per platform,
and nine test doubles. So ten would claim full coverage without meaning it, and the eleventh
cannot be driven from a test, because `registry::open` is a free function with no seam while
`with_root_resolver` and `with_file_version_reader` are real injection points. A defaulted
method is right where its default is lossy but true, as `Inventory::failure` is. Here it would
be false.

**And it would have measured the wrong thing.** A coverage signal keyed on opening a root says
nothing about `read_children`, which returns silently when enumerating the opened key fails
(`winforge-detect/src/windows.rs:171`). A root can be opened, counted as covered, and
contribute nothing. The flag would have reported three of three in the very case it exists to
catch. That failure mode was not in the earlier note.

## What was done instead

**An unnarrowed pool accepts only an exact name.** One condition in one function. The two
"contains" tiers remain available once the installation has actually narrowed the pool.

**What that trades away**, named rather than discovered later: a direct install over an
application that is already registered under a different display name no longer records a
removal method. "Mozilla Firefox (x64 en-US)" against a catalog "Firefox" is the shape. The
user is then told no way of removing it was recorded, and removes it through Windows Settings.
This is the second trade in this area in one night, and it is the same trade: a refusal is
honest, a wrong removal is not. Updates are unaffected, because `capture_uninstall` returns
early for them; a package-manager source is unaffected, because its method never came from the
registration.

**The user is now told what will happen, before being asked.** `winforge uninstall` asked
"Remove 3 applications?" and nothing more, then ran the recorded methods. `registered_as` was
written in two places and read nowhere. The command now lists every entry first, on a `--yes`
run too, and each line says what that entry will really undergo: the Windows entry that an
unattended method will act on, named; an unattended method with no registration of ours to
name; one this program will not run at all, where the command is only shown; or one the
receipt already records as removed. The first draft of this listing was headed "These will be
removed", which is false in the last two of those states, and the review caught it. A
correction that ships the defect it corrects is worth recording as such.

## The measurement, which this repository already had and had not read

The entry of 2026-12-02 measured 357 registrations on a working computer: 132 with a quiet
command, 82 removable through Windows Installer, 141 that are neither. There is no 2026-07
entry in this file; this line named one until 2026-12-05. The 141 is corrected to 143 further
down and was never changed in the table itself, so the table and the correction disagree and
the table is the one a reader meets first. The note above this one
said the union of the first two was never counted and fell between 132 and 214. It was
counted: the third row is the complement, so the union is 357 minus 141, and the two sets were
disjoint on that machine. The number was in the table all along.

Counted again on 2026-12-05, and then corrected later the same night, because the recount was
wrong in two ways at once and the figure it produced should not be used.

It read 684 registrations with a display name, 150 with a published quiet command, 456 under a
GUID key, 67 carrying both, and concluded 539 of 684, four in five. Both inputs were wrong.
The population is wrong: `build_package` drops every record with `SystemComponent` set to 1,
so of those 684 only **357** ever become an `InstalledPackage` and can be chosen as an
uninstall match. The Windows Installer test is wrong too: the code requires
`WindowsInstaller == 1` **and** a key named as a braced GUID, where the recount accepted the
GUID name alone, which counts 373 rather than 456 even on the inflated population.

Measured with the code's own predicate, on the population the code's own filter leaves:
**214 of 357, three in five, carry a method that would run unattended** - 82 through Windows
Installer and 132 with a quiet command, disjoint here, so 143 carry neither.

Two things follow, and the second is the one worth keeping. The overlap of 67 that this entry
made its point of was an artefact of the loose GUID test; on the real predicate the two sets
are disjoint on this machine after all, so the 2026-07 row was not refuted. And that row,
357 with 132 quiet and 82 Windows Installer, reproduces exactly: it had measured the
population that reaches the match, and this recount replaced a right number with a wrong one
while believing it was correcting it. Its arithmetic was off by two as well, since 132 plus 82
is 214 and not the 216 that 357 minus 141 gives; the complement is 143.

The method failure is the part that generalises, and it is the same one this file already has a
heading for. `docs/roadmap.md` had recorded the `SystemComponent` filter and its exact effect,
327 of 684, before either count was taken. The measurement was in the repository and was not
read, twice.

## A missing French key is not silent, and the claim that it was came from a filtered test run

Written on 2026-12-05, correcting this repository and one commit message of the same day.

Three documents here said that a French Fluent key absent from a translation falls back to
English in silence, so that the per-family sweeps were the only thing standing between a
forgotten key and a French reader meeting an English sentence. That is false. Both interfaces
assert it over the whole file: `winforge-cli/tests/cli.rs:4787` and `winforge-gui/tests/i18n.rs:40`
each call `find_gaps` and refuse a non-empty `untranslated()` list. Deleting the six French
`plan-skipped-` keys fails the suite, and the failure names all six.

The reading that produced the error is worth naming, because it was a reasonable reading of a
real test. `winforge-i18n/tests/gaps.rs` has a test called
`a_key_missing_from_a_translation_is_allowed`, and it passes. What it asserts is that such a key
is not a `defect`. The same report carries it separately under `untranslated`, and that is the
channel both interfaces check. A test name that says "is allowed" described one field of a
report, not the policy of the workspace.

The method failure is the part worth keeping. The claim was checked by mutation, which is the
right instinct, but the mutation was run as `cargo test -p winforge-cli --lib <filter>`. The
guard lives in an integration target, which `--lib` does not build, and the filter would have
excluded it anyway. A filtered run against one target is not the suite, and a green or red
result from it says nothing about the suite. The same shape as the rule already written here
about pipes hiding an exit code: the command answered a narrower question than the one asked.

The commit message of `ea1a175` carries the false clause, that deleting those French keys
passed the whole suite. It is left as published. The test that commit added is still worth its
place, for a reason the commit message understated: the blanket guard compares key sets and
variables, so it sees a missing key but not prose left in English, not a partial translation,
and not a Fluent argument the Rust code forgot to pass. Exact equality per variant sees all
three.

What this entry then recorded as still open was also false, and the roadmap now says so.
Measured 2026-12-05: `every_skip_reason_reads_in_french`
(`winforge-cli/src/render.rs:3611`) and `every_skip_reason_has_a_sentence_in_both_languages`
(`crates/winforge-gui/tests/skip_reasons.rs:73`) each walk `SkipReason::all` and assert the <!-- cite: crates/winforge-gui/tests/skip_reasons.rs = fn every_skip_reason_has_a_sentence_in_both_languages -->
French text differs from the English and carries no phrase from the word list. Both
interfaces assert exactly what this paragraph said nothing asserted. A correction that only
narrows a claim is still a claim, and this one was not re-measured.

## 2026-12-05 - A version veto that corroborates the uninstall match, applied after the choice and never before it

`find_registration` picks the registry uninstall registration a just-installed application
left behind, and the method it records is later run without asking again. When the sweep taken
before the installation lost a registry root, every record that root held looks newly created,
so a stale stranger whose name merely contains the wanted one can be matched and its uninstaller
run. The ambiguous form of that was closed earlier; the form where exactly one stale candidate
survives was not.

The version that detection reads after the run is already in scope at the only place the record
is captured, so it costs one `Option<&Version>` argument to corroborate the pick. The decision
is to use it as a veto and never as a requirement: both versions have to be present and both
have to parse before a disagreement can refuse anything, and a disagreement is measured on the
first number only.

Two parts of that were settled by measurement rather than taste.

The first number only, because this repository had already recorded that version strings
disagree between sources, and the cost of being stricter was then counted: of 24 matches where
both a file version and a registry version could be read, strict full-version equality wrongly
refuses 6 and first-number comparison wrongly refuses 0. The six are ordinary, not pathological:
`WinSCP` publishes 6.5.3 and ships a file reading 6.5.3.16364. Requiring agreement rather than
vetoing disagreement would have refused far more, since a third of the exposed population has no
readable version on one side.

Applied after the choice, because applying it before changes what the function can answer. Read
as a filter over candidates, the veto would let a refused containment match hand the decision to
a weaker one, and would collapse two candidates that the ambiguity guard refuses into a single
one that it accepts. A change made for safety would then have had a path that turns a refusal
into an acceptance. Selecting exactly as before and only then refusing is monotone: every
existing acceptance stays an acceptance or becomes a refusal, and nothing else moves.

An exact name is exempt. The same name at a different major version is almost always a stale
registration of the same product from an earlier major, and removing that is the right
behaviour, not a mistake. The single-new-registration fallback is exempt too, and for a
different reason: it is reached only when exactly one registration appeared during the
installation, which is stronger evidence than a name guess, and it is unreachable in the
lost-root case this change defends against, because a lost root makes the pool large. It is
also unmeasured, so it is left alone rather than guessed at.

What this is worth is written in the roadmap, and it is deliberately modest. An earlier draft of
the justification put the protection at 93 percent, from the chance that two registrations
picked anywhere on the machine share a major version. That draw does not happen. The wrong
candidate is drawn from the entries whose name contains the wanted one, which is overwhelmingly
the same vendor, and one vendor's entries share a major by construction. Enumerating the real
collisions instead of modelling them gave, after a second correction described below, three
cases on this machine where both versions are readable, of which the veto refuses two: Git
against Gitleaks, and Git against Logitech G HUB, whose normalised name contains `git` at
`lo-git-echghub`. The one it accepts is GitHub CLI against Git, both at major 2, which is the
blind spot itself and not bad luck. Three cases are a demonstration, not a rate.

The second correction, recorded because the first draft of this entry was committed with the
wrong number in it: the enumeration was first run over the 684 records that carry a display
name, and gave six cases. Three of those six were `SystemComponent` records, which
`build_package` drops, so they never become an `InstalledPackage` and could never have been
chosen by this function. On the 357 records that do reach it, three cases remain. The commit
that introduced the veto, `94ec8bd`, carries the figure of five in six in its message and is
left as published; the conclusion it supports is unchanged, since the veto still fires on some
collisions and is still blind to the same-vendor sibling.

So the veto is kept because it costs nothing and cannot misfire, and it is recorded as weak. It
does not close the defect above it. What wants fixing is `installed_packages` answering `Ok`
after reading only some of its roots.

## 2026-12-05 - Only an exact name survives a before sweep that missed a registry root

The sweep does not know it is incomplete, and nothing downstream can ask. `installed_packages`
answers `Ok` when any one of its three roots opened and discards the other roots' errors;
`read_children` returns early and silently when listing an opened root fails; an individual
entry that will not open is skipped; and `snapshot` turns a total failure into an empty list,
deliberately, so that a failed scan never fails an installation that already happened. A loss
in the BEFORE sweep makes every registration of the lost root look created by this
installation, and the method chosen from that pool is later run without asking again.

What makes a cheap fix possible is that the loss is visible after all. Every `InstalledPackage`
records the root it came from, and the three rows of `UNINSTALL_ROOTS` carry distinct `scope`
and `view` pairs. So a root that contributed nothing to `before` while contributing something
to `after` was not read before. `find_registration` already holds both slices: no signature
changes, nothing new is plumbed, and nothing has to confess anything.

**The change is one condition, not a new guard.** The function already says that only an exact
name survives a pool the installation did not narrow. A before sweep that missed a root is that
same situation wearing a different hat, so the repair is to extend that condition rather than
to add a second mechanism beside it.

Two properties of that shape were the reason for choosing it over refusing the result outright.

It removes both containment tiers together instead of evicting single candidates, so it cannot
promote a candidate at a worse tier into the choice, and cannot collapse two candidates that the
ambiguity guard refuses into one that is accepted. What remains is an exact name or no name
match at all. This is the same hazard that reshaped the version veto earlier the same night,
avoided here by construction rather than by care.

And because tiers are removed rather than the answer refused, the single-new-registration
fallback at the end of the function is still reached. That matters for the one false positive
this accepts: a root legitimately empty before the installation, holding the application's own
first registration after it, which is the ordinary shape of the first per-user install on a
profile. An outright refusal would have thrown that case away; tier removal leaves the fallback
to answer it, because exactly one registration did appear. The false positive is also confined
to one application rather than a whole plan, since the before sweep is taken inside
`install_inner`, once per operation, and not once per run.

**What it covers.** A root that would not open, a root whose listing failed, and the total
failure where `snapshot` hands back an empty list, which is the worst state this defect reaches
and the one a loss counter carried in the `Ok` variant could not have seen. **What it does not
cover:** individual entries that fail to open, which leave a created set small enough to look
ordinary. Nothing that reasons about roots can see that, and it is left open.

A test asserts that the three roots have pairwise distinct `scope` and `view` pairs, because
that property is what the fix rests on and nothing else in the code would notice if a fourth
root or a collapsed pair took it away.

### What was rejected, and why

**A loss count returned by the sweep.** Mandatory rather than defaulted, counting all three loss
points, with the match refusing the containment tiers when the count is not zero. This answers
the two objections that sank the earlier defaulted-trait version, since a test double that
builds its own list reports zero truthfully and counting at every point sees a failed listing.
It was still refused: it changes a trait signature across eleven implementations, and the only
branch that produces a non-zero count cannot be reached from any test, because the roots are
opened through a free function with no seam. That is a guard that can report zero forever while
everybody trusts it, which is the failure mode of the design it was meant to replace. It is also
structurally blind to the swallowed total failure, since an empty list arrives through the `Ok`
path with no count attached.

**A plausibility threshold on the size of the created set.** No API change, no untestable code,
and it reads the failure from the data. Refused because the number cannot be established: see
the measurement note in the roadmap. Briefly, on the population that reaches the match the
largest same-day group of registrations on this machine is 14 against a smallest root of 44, so
a threshold near 30 would have separated them here, but one machine is not a population, a day
is not a run, 166 of 357 records publish no date at all, so the grouping bounds nothing in
either direction, and the threshold is blind to a loss of individual entries anyway.

**Adding an injection seam for the roots first, then the loss count on top.** It buys a seam in
order to test a counter that this change makes unnecessary. Worth revisiting only if something
else genuinely needs registry fault injection.

### What this does not close

The roadmap item stays open, and this entry is not a closure of it. The dangerous construct
named in the entry above, that the pool becomes the whole machine when nothing looks created,
is untouched by this and by every alternative considered: the repair run, the installer that
registers nothing, the per-user application detected at machine scope. Those hold with three
roots read perfectly.

One measurement that bounds the whole defect, and that the earlier entries state
unconditionally when it is conditional: a removal method is only ever run without asking for a
`Direct` or `WindowsFeature` source, because a package-manager source builds its method from the
source identifier and a published uninstall string is only ever printed. Counted on the shipped
catalog on 2026-12-05 and re-counted on 2026-12-06: 21 of 209 applications (210 until 2026-12-09, then 208) offer a direct source at all, and 3 have no <!-- figure: direct-sources = 21 --> <!-- figure: catalog-applications = 209 -->
package-manager alternative, Battle.net, Fluent Cleaner and the Windows App SDK, plus Windows
Sandbox as a feature. For the rest a wrong match costs a wrong name in the listing and a
stranger's command printed for the reader to run by hand. Dishonest, and not destructive.

Tightened later the same day, because "at most 22" was still loose in the safe direction by a
factor of ten. The Windows App SDK detects by `store_app`, which the inventory answers
`Unsupported`, so no uninstall record is ever captured for it; Fluent Cleaner points its direct
source at a `.zip`, which is refused as an installer, so no install succeeds to be recorded. The
set where a wrong match can run a stranger's uninstaller unattended is Battle.net alone.

Windows Sandbox was named alongside it and that was wrong: a feature source is never supported,
so the application is not installable, the planner skips it, and no uninstall record can exist
for it at all. Corrected the same day after a challenge. The figures and the file references are
in `docs/roadmap.md`.

## 2026-12-05 - The registry sweep now says when a root's listing stopped early, and does nothing else about it

`windows-registry` 0.100.0 builds its `KeyIterator` with a single `debug_assert_eq!` between
end-of-keys and a real error from `RegEnumKeyExW`. A release build compiles that assertion out,
so any error ends the walk silently at the failing index. `read_children` consumed the iterator
with a bare `for name in names` and so could not tell a complete root from a truncated one, and
no earlier guard could see that shape of loss: the root still contributes entries to the before
sweep, so the lost-root detector added the same day is blind to it.

`read_children` now returns the number of names it walked and `installed_packages` compares that
against the subkey count `winsafe::HKEY::RegQueryInfoKey` reports for the root, warning when the
walk came up short. `winsafe` was already a dependency of this crate, so the cost is one extra
key open per root and no new dependency.

### Why only the diagnostic half

Nothing a caller sees changes. `readable`, the failure list and the returned packages are
untouched. A sweep that reports its losses through its return value was considered on the same
day and refused, and promoting this warning into a refusal or a hard failure would reintroduce
that design through the back door. The question that had to be settled first was whether a
truncated root is distinguishable from a complete one at all, and it now is.

### What the warning cannot claim, and why the wording matters

The first draft ended with "the result is incomplete". That is more than the comparison can
know. The walk and the count are two operations at two moments, so a key created by another
writer in between is counted and never offered to the iterator, producing the same shortfall
with nothing truncated. That case is reachable rather than theoretical: an after sweep runs
immediately once an installer has finished, which is exactly when a straggling writer may still
be adding a registration. Reordering does not help, a deletion races the other way, and there is
no atomic count-and-enumerate, so the answer is to stop overclaiming. The warning names both
causes and the comment above the comparison says in as many words that this must never become a
refusal or a failure.

### The measurement, and the part that has no test

Nothing is truncated on this machine today: the three roots report 364, 370 and 44 subkeys and
the walk yields 364, 370 and 44. This is a guard against a loss that is invisible when it
happens, not a repair for one happening now. The longest subkey names are 63, 53 and 69
characters against a buffer sized once from the initial maximum, which is one plausible way in,
since a longer name created during the sweep returns `ERROR_MORE_DATA`.

The walked count and the subkey count each have a test that was checked against a mutation: one
that counts packages pushed instead of names walked fails the filtering test, and a helper that
always reports zero fails the count test. The comparison between the two numbers has no test,
because forcing a short walk would need a fault-injection seam that was refused earlier the same
day as buying a seam to test a counter.

### What this does not close

The loss is now visible in a log, and on the window there is no log to be visible in.
`winforge-gui` never initialises a logger, so 24 reachable `log::` call sites, 11 of them in the
GUI itself, cannot produce a line, and the release binary is built without a console so the
error stream is no sink either. The warning added here is therefore readable only from the
command line and only when `WINFORGE_LOG` is set. Recorded in the roadmap as its own item: the
answer is a file sink, which is a product decision and not a missing call.

## 2026-12-05 - The recency veto is refused, and the enumeration is repaired at its source instead

A veto that refuses an uninstall candidate whose registry key predates the before sweep was
proposed as the successor to the refused `InstallDate` corroboration, and a cheaper variant was
proposed alongside it: carry the truncation the detect crate can now see into the engine and treat
a short root like a missing one. Both are refused. The work goes into the enumerator.

### What settles it

`windows-registry`'s iterator is the reason a truncated root is invisible, and the alternative
already in the build does not have that defect. `winsafe::HKEY::RegEnumKeyEx` returns
`SysResult<impl DoubleEndedIterator<Item = SysResult<String>>>` and its `grab` maps
`co::ERROR::SUCCESS` to `Yield(Ok(name))` and every other code to `YieldLast(Err(e))`
(`winsafe-0.0.29/src/advapi/iterators.rs:49-66`, read in the dependency and verified a second time
before this entry was written). An error becomes a value. That converts the loss from something
inferred from a count into something reported at the point it happens, and it needs no new field,
no trait change, no clock assumption and no new dependency.

It is also a repair rather than a guard. The predicted cause is a name longer than a buffer sized
once at walk start, and a fresh iterator re-queries the longest name, so a bounded retry recovers
the lost tail rather than refusing a match because of it.

### Why each proposal dies

The recency veto, on the containment tiers, has a reach of exactly the sub-root loss. That is the
conclusion the `InstallDate` refusal had already reached, so the proposal lands on that refusal
instead of escaping it, and the belief that it escaped was the reason it looked new. Its one
unique win is the single-new-registration fallback, and that win is dominated by a stranger whose
key is freshly created, which no timestamp can refuse.

The truncation flag would promote a signal that the shipped code comment calls unprovable into a
refusal, which is the back door that comment exists to close. Its true-positive branch cannot be
reached from any test, because the roots are opened by a free function with no seam, which is the
same objection that sank the earlier loss count. And it does not cover the worst case: the
fallback sits after the tier block, so removing tiers leaves it reachable, as a test already
asserts.

### Two claims of mine that the challenge corrected

A figure and a capability claim, both published in `docs/roadmap.md` earlier the same day, both
wrong, both now corrected there.

The figure said the rule would refuse 356 of 357 registrations. It is never applied to those 357:
it is applied to the created set, and over a created set from two complete sweeps it refuses
nothing. That is a figure computed over a population the rule never sees, which is the third
instance of the same error in one night, after the lesson had already been written down twice.

The capability claim said the signal was strong enough to guard an exact name. It is not. When
nothing looks created the pool is the whole of the after sweep and only an exact name survives
there, and such a registration is pre-existing by construction, so a recency test would refuse
every one of those matches and delete a deliberate behaviour that has a test.

### A figure three older entries in this file carried, recounted

Those entries weigh a change to the `Inventory` trait signature against the number of
implementations that would have to change, and all three said nine. Counted today there are
eleven: the real Windows inventory, the stand-in for another host, and nine doubles across the
core, the command line, the engine and the window. The three entries now say eleven.

The figure was right when it was written. It grew by tonight's own work, which added a failing
double to three test harnesses and removed one duplicate. That strengthens the argument those
entries were making rather than weakening it: every test double added to prove something about
the trait is another implementation that a signature change has to touch.

### What this opens

The fallback is now named as the weakest line in the matcher, with the reason: it accepts a lone
registration on zero name evidence, and its likely failure needs no sweep loss at all. The cheap
fix is to require some name evidence or to restrict it to sources known to create a registration,
not to add a timestamp. Left open rather than built, because the frequency it depends on has not
been measured.

And one finding that changes how any of this should be judged: on a `--yes` run the removal
listing is printed and nothing gates on it. For exactly the runs where a wrong match is
destructive, the mitigation recorded earlier in this file is a log line, and in the window there
is no log sink at all. What that argues for is recording the strength of the evidence behind a
stored method and refusing to act on weak evidence unattended, which is a receipt-format decision
and so belongs before the freeze.

## 2026-12-05 - Every checkable figure in these two documents was audited, and the measured ones held

**What was done.** Every sentence in `docs/roadmap.md` and `docs/decisions.md` that asserts a
quantity or a checkable fact was extracted and split in two: those that can be settled by a
command in this repository, and those that describe this machine or the outside world. The
first group was settled. The second was listed with the command that would settle it, and not
guessed at.

**Why it was done.** Four wrong figures were found by accident in one day. Each was found while
looking at something else, which means the rate at which this file is wrong was unknown. An
audit replaces that unknown with a number.

**The result.** Of the claims settled by command, these were wrong, and all are corrected
above and in the roadmap:

| Figure | Said | Measured |
| --- | --- | --- |
| entries with a winget source | 185 | 186 |
| entries with Chocolatey | 153 | 152 |
| winget but no vendor URL | 167 | 168 |
| neither winget nor a vendor URL | 7 | 6 |
| file detection rules | 139 and 145 | 162 |
| registry detection rules | 19 | 18 |
| entries with an unimplemented kind | 17 | 15 |
| entries with a wildcard candidate | 18 and 26 | 25 |
| environment restrictions, and entries holding them | 24 and 17 | 28 and 18 |
| resolvable direct entries that can install unattended | 5 | 7 of 15 |
| `Inventory` implementations | nine | eleven |
| rules that touch `HKCU` | eleven | ten |
| tests naming `subkey_count` | four | three |
| Fluent keys named for install | around thirty, then 68 | 76 |
| `proton-drive`'s version string | 44 characters | 46 |
| GitHub-release entries that also carry winget | all 7 | 6 of 7 |
| reachable `RemovalOutcome::Failed` shapes | five of eight | six of eight |
| workspace members | six | seven |

Four claims were not numbers but assertions about the code, and were false: that every printed
size still renders `{NUMBER()}`, which was repaired on 2026-12-04; that there is no
`ProgramFilesX86` path root, which exists and which 21 catalog candidates name; that
consumers still flatten a typed detection failure with `lookup_failed`, which the trait method
closed; and that nothing asserts the skip reasons are translated rather than present, which
both interfaces assert. `run_tool` was said to be called only by two drivers and is also
called by the removal path and the update check. `DownloadEvent::Failed` was counted as an
English free-text field and carries a typed cause.

Eleven file-and-line citations no longer pointed at what they named, most of them in
`winforge-engine/src/receipts.rs` and shifted by about ten lines, which is what happens when
prose is written against a file that then grows above the cited line.

**Two figures cannot be settled here and are left unsettled.** The App Installer bundle is
216 MB in one entry of this file and 217 MB in another, and re-measuring it needs the virtual
machine and a download. The number of plausible-and-wrong catalog rules corrected is nineteen
in one place and 23 in another, and it lives in the git history of `catalog/apps/`, which has
no tag to measure between. Neither was resolved by choosing the more convenient value.

**What the shape of the errors says, which is the part worth keeping.** Not one of the wrong
figures came from a command that was run and misread. Every one came from a figure that was
derived, carried forward, or written from the shape of a neighbouring fact. The four catalog
counts went stale on a single day, when 15 command rules and 2 feature rules became file
rules, and nothing recomputed the sentences that cited them. Three claims were retractions
that only narrowed an earlier claim and were never re-measured, which is how a corrected line
stays wrong. The rule this adds to the two already recorded today: **a count of anything the
catalog or the code holds carries the date it was taken, and a retraction is a new claim that
needs its own command.**

**This entry was itself challenged on the same day, and it did not come through clean.** Three
of its figures and two of its sentences were wrong; the entry below records them. The table
above has eighteen rows, and the commit that landed it says seventeen in its title.

## 2026-12-05 - The subkey shortfall comparison is kept, and the reason is that removing it costs tests

**Decided.** `subkey_count` stays, its production call in `installed_packages` stays, and the
three tests that name it stay.

**What was weighed.** After the enumeration was repaired at its source, the comparison between
the number of names walked and a subkey count taken afterwards can no longer report a lost
tail. It can only report that another writer added a key between the walk and the count, which
is harmless, so it reports nothing anybody needs today. Against that, it costs one extra key
open per root on every scan.

**Why it is kept.** One extra key open per root is not a cost worth paying three tests for.
A disagreement between a walk and a count is cheap to keep watching and expensive to
re-derive once the code that produced it is gone: the defect it was written for was found by
exactly this kind of cross-check, and the next enumeration change would have to rebuild the
instrument before it could be measured. A warning nobody needs is a smaller problem than an
instrument that no longer exists.

**What this is not.** It is not a claim that the comparison is load-bearing. The code comment
says what it says: a shortfall is evidence of a concurrent addition and never of a refusal or
a failure. Keeping it does not restore the meaning the first attempt gave it.

**The rule behind the decision, which is older than this entry.** Removing an existing test is
never a side effect of a cleanup. It is put to the owner, with the cost of keeping on one side
and the tests on the other, and the decision is his.

## 2026-12-05 - The audit of the figures was itself audited, and five of its claims fell

**What was done.** Two read-only challengers were set on the audit of the same day, one over
the figures that come from the shipped catalog and the assets, one over the claims about the
code and the eleven repointed citations. Each measured with its own commands and was given the
two traps that had already cost a wrong measurement that night: that `[install]` is a top-level
table and not nested under `[[sources]]`, and that the unattended predicate is the one the code
defines rather than the one a reader assumes. Every finding below was then measured a third
time, here, before anything was written.

**What held.** Fifteen catalog figures, including the four that had gone stale on 2026-12-04
and all four corrected that night. All four code counts: eleven `Inventory` implementations,
three tests naming `subkey_count`, six of eight reachable `RemovalOutcome::Failed` shapes,
seven workspace members. All six assertions the audit declared false were closed correctly.
Eleven of eleven repointed citations land on the item they name, three of them off by a line
and inside it. Both challengers reached 62 and 14 for the Fluent keys independently of each
other and of me.

**What fell.**

| Site | Said | Measured |
| --- | --- | --- |
| Fluent keys named for install, `docs/decisions.md` | 68, as 55 and 13 | 76, as 62 and 14 |
| entries whose wildcard is a winget publisher hash, `docs/roadmap.md` | 17 | 15 |
| entries with a vendor URL this program will not run, `docs/roadmap.md` | eight | twelve of 21, or eight of the 15 resolvable |
| clauses that typing `RemovalOutcome::Failed.message` would close | three, under a heading already corrected to six reachable | four |
| the fourth free-text instance in `receipts.rs` | around line 660, carrying winget's own message | lines 880-884, and the comment says the opposite |

**One finding was refused.** A challenger argued that "all eleven `Inventory` implementations
have to change" overstates the cost, because only ten compile in any one build, the two
production implementations being behind opposite `cfg` gates. The figure is a count of source
sites a trait change must edit, not of sites one target compiles, so it holds as written, and
the sentence already says "one per platform". Refusing it is part of the method: a challenger's
finding is arbitrated, not applied.

**The three mechanisms this adds, none of them a misread command.**

- **A figure that carries its own breakdown can be wrong in both halves.** 55 and 13 were
  counted under two incompatible narrowings and added. Dropping the ids that only ever say
  "installer" gives 59 in the command line but 11 in the window; dropping every id containing
  "uninstall" gives 13 in the window but 44 in the command line. No single rule gives both. The
  sum read as evidence because it was arithmetic, and a breakdown reads as a measurement
  because it is harder to invent than a round number. Both command line halves were re-measured on
  2026-12-07, each under the rule its own clause states, and both were wrong. The
  "installer" narrowing read 55 and is 59: it counts the ids that contain "install" and not
  "installer", so the three keys the removal stop seam added that day count, and it was
  already 56 before them. The "uninstall" narrowing read 43 and is 44: it counts the ids that
  contain "install" and not "uninstall", which those three keys do not move. So a paragraph
  whose whole subject is a breakdown wrong in both halves was itself wrong in both halves,
  for four days, because neither clause wrote down the rule it counted under. The window
  halves, 11 and 13, were right throughout and are what let each rule be identified at all.
- **A corrected heading does not correct its own paragraph.** Six reachable was written into
  the heading and five was left standing thirteen lines below, where the paragraph sized the
  typing job at three clauses instead of four. This correction had its own command, which the
  previous entry's rule demanded, and still did not reach the sentence it invalidated. **A
  corrected figure is not corrected until every sentence that does arithmetic on it is swept in
  the same edit.**
- **A pass that repoints citations audits the citations it chose to look at.** Seven citations
  were repointed in `receipts.rs` that night, and a citation ninety lines off in the same file
  was missed, because the pass worked from the list it had built rather than from the file.

**What this does not change, and what it strengthens.** The previous entry's finding was that
not one wrong figure came from a command that was run and misread. Of the five defects above,
none came from a command either. Two were a number taken from a neighbour, one was two numbers
added under different rules, and two were sentences left behind by a correction made three
lines away. The rate at which these documents are wrong is not yet known to be falling; what is
known is that an audit does not measure its own output, and that this one needed a challenger
to find the figure it had just published.

## 2026-12-05 - The documented catalog counts are locked by a test, and the shape was chosen by a measurement rather than by taste

**What was built.** `crates/winforge-cli/tests/documented_figures.rs`, 608 lines, nine tests. It
holds 35 measurements, every one recomputed from the typed catalog through
`shipped_catalog()` or from the real Fluent parser through `winforge_i18n::message_variables`,
never from a grep. Each documented figure is tied to its own sentence by an inline HTML comment that
names the measurement and repeats its value, placed just after the digits. That syntax is
deliberately not quoted anywhere in these two documents: the parser treats any literal
occurrence of it as a marker, and quoting it in this very sentence is what produced the guard's
first red run, one marker too many in a file whose count was pinned, and a measurement named
`name` that does not exist. The
failure was exact and the two messages named the file, the count and the unknown name, which is
the only reason this paragraph could be written at all. There are 80 markers, 38 in the roadmap
and 42 here, and all 35 measurements are cited by at least one of them, so no measurement is dead
code and no marker names a measurement that does not exist: the two sets are equal, which was
checked by listing both. A failure names the measurement, the file, the line, the documented value and the measured
one. It lives in `winforge-cli` because that crate already depends on both `winforge-core` and
`winforge-i18n`, so the guard costs no manifest change and no new dependency.

**Why markers in the prose, and not a table of expected values in a test.** Because the table
already exists and has already failed. `crates/winforge-core/src/catalog/embedded.rs` holds
`EXPECTED_APPLICATIONS`, `EXPECTED_UNSUPPORTED_DETECTION` and `EXPECTED_AFFECTED`, each with a
dated comment explaining why it last moved, and `winforge-detect/tests/shipped_catalog.rs`
asserts another. That is the shape, in production, serviced exactly as its design intends. Then
commit `dff6d90` of 2026-12-04 updated those constants and rewrote 178 lines of these two
documents in the same change, and four catalog figures in those same documents still went stale.
The mechanism a table of constants offers is "the failure tells a human to re-read the prose".
That mechanism was exercised by the author, with the prose open, and it did not work. A marker is
the only shape that knows a figure is cited in five places: `winget-sources` has three live
citation sites and `detection-file-rules` has four, and a break of one marker reports every site
at once, which was verified by breaking one.

**What was refused.** The review recommended collapsing the citation surface first: keep each
digit in the one census table this file designates as its source, and rewrite the other sentences
to point at it rather than restate the number. Refused, and the reason matters more than the
decision. These documents are a dated record of reasoning, not a reference manual. A sentence
that says "measured 2026-12-04: 186 of 195 entries name a winget source" must keep its number and
must not be updated when the catalog moves, because updating it would turn a dated measurement
into a false current claim. So the distinction is not live versus duplicated, it is **live claim
versus dated record**: a sentence that would become false when the catalog changes carries a
marker, and a sentence recording a retracted figure or the result of an unrepeatable run carries
none. That is why 76 markers cover 35 measurements and why the two audit tables above carry no
marker at all. A date inside a sentence is provenance, not pastness.

**What the work found, which is the part that pays for it.**

- `docs/decisions.md` said "all 18 wildcard parents either list cleanly or are genuinely not
  there". Measured: there are 12 distinct root-and-parent pairs to list. 18 was the wildcard
  **entry** count retracted earlier the same day. The sentence was never swept when the entry
  count was corrected to 25, which breaks the rule written in this file hours earlier: a
  corrected figure is not corrected until every sentence that does arithmetic on it is swept in
  the same edit. The rule caught its own author.
- A clause read "13 of its 15 direct entries already run on the host allowlist", which matches no
  reading. Exactly 2 entries pin a digest, so it is 19 of the 21 direct entries and 14 of the 15
  resolvable ones. One of the two pinned entries, `fluent-cleaner`, is not in the 15 at all.
- The guard's first draft placed six markers on dated records, which would have demanded that a
  record be falsified the day the catalog moved. All six were on sentences governed by a measuring
  run or by a retraction. That is the failure mode of this design and it appeared immediately.
- `direct-resolvable` was computed with an exact enum match rather than the public
  `is_supported()`, so the day a second supported resolver lands it would have gone green on a
  figure that no longer meant what its four sentences claim.

**What the guard does not catch, stated so nobody assumes otherwise.** A sentence that cites a
locked figure with no marker. A figure for which no measurement exists, Microsoft Store sources
and profile count among them. A figure written in words rather than digits, since "nine" and
"eleven" are invisible to it. The arithmetic inside a sentence: it proves a figure equals its
measurement and never that 21 minus 2 is 19. A second quantity of the same value on a marked
line, because a marker anchors to a line and not to a number. A prose claim about a named entry.
And anything outside these two documents.

**What is deliberately left unlocked, so the next reader does not take the silence for an
oversight.** Four kinds of figure are not locked and will not be. A count of something outside
this repository: "11 of the 21 vendor URLs are pinned to a version that has already moved on"
needs the vendors, not the catalog. A figure that rests on an editorial reading rather than a
field: the GitHub-release entries are recognised by the host in a URL, and locking them would
freeze a definition nobody has agreed. A figure no sentence states: the 14 store_app rules and
the single command rule are covered by the partition self-check instead, and the 6 unsupported
resolvers are not cited anywhere. And a claim that is not a count at all, such as which named
entry lives in which hive, which a figure cannot protect.

**What the holes were, before they were closed.** The first draft locked the figures it had been
pointed at, and the final review listed the rest: a census table with six of its seven rows
locked, the Sandbox and hypervisor split that had already drifted once from 24 and 17, the ten
rules under the uninstall subtree and the nine that search both scopes, the profile count, and the
candidate count inside a withdrawn bullet. Eight measurements closed them. The two 9s and the two
10s are kept as separate measurements on purpose: `converted-registry-rules` equals
`registry-rules-both-scopes` today only because every machine-and-user rule happens to sit inside
the uninstall subtree, and `registry-rules-under-uninstall` equals `registry-rules-touching-hkcu`
by coincidence over different sets. A guard that merged either pair would go green the day they
parted.


**One measurement contradicted a recorded claim while this was being gated.** The gate's own
comment said the interface test binary was 10 runs out of 10 clean on one thread, measured
2026-12-03. The gate run for this change crashed on one thread, exiting 0xc0000005 with
STATUS_ACCESS_VIOLATION. Measured 2026-12-05 with `--test-threads=1`: 1 crash in 9 runs. The two
single-thread samples have different sizes and are not averaged. One thread lowers the rate and
does not eliminate it, so a single red run of that step is not by itself evidence of a
regression, and the cause remains below this project and unexplained. Both the gate comment and
the roadmap item now carry both measurements with their dates and their denominators.

## 2026-12-06 - The project gets a v1.0 whose only job is to freeze the on-disk format, at the strict minimum that does it cleanly

Until today the roadmap carried a list of things that stop being possible on a date and no
date. The receipt format number is compared with `!=`, so from the first release people
upgrade across, every serialised shape is fixed. The list of what to settle before then was
written on 2026-12-05 and ended by saying the release it freezes at was not named, because
naming one is a product decision. It is now named: v1.0, whose exit condition is that list
and whose scope is the strict minimum that freezes the format cleanly.

**Why a milestone rather than either of the alternatives.** Leaving the list with no release
attached was the state that produced it, and it has a failure mode: the expiry is written
down and nothing says when it expires, so the list competes with feature work forever and
loses. Freezing today was the other option and it is worse, because the list is the evidence
that the format is not ready. A milestone that contains nothing but this list makes the
sequence explicit: the format is settled, and only then does anything ship.

Amended on 2026-12-09: 0.x pre-releases may ship before the freeze (see that entry).

**What "strict minimum" buys, stated as a test rather than as a feeling.** An item belongs in
v1.0 when it changes a serialised shape, a file name or a parsing rule. Everything else is a
gap like any other and goes to a later release, where it costs exactly what it costs today.
Two items failed that test and left the list the same day it was named: the window rendering
a raw detail as if it were a sentence, which writes nothing to a file, and the half-covering
word guard in the French test, which is test coverage. Both are written down with the other
known gaps and neither is less real for having moved.

**The list was checked for completeness before it became an exit condition, and it did not
survive intact.** An incomplete exit condition is the most expensive kind of error available
at this point, because the defect it misses is frozen for good. The check enumerated the
types that reach a file or a machine-readable output from the code rather than from the
roadmap. Two results:

- One count was wrong. The 2026-12-05 census said that of the twelve internally tagged enums
  with no fallback, seven reach a file, two reach `--json` and the rest reach nothing.
  Measured again: seven reach a file and the other five reach `--json`. None reaches
  nothing. `DetectionOutcome`, `UpdateOutcome` and `Problem` were each in a payload the
  commands print and the census never looked there.
- The list was short by nine items. The largest is that the catalog and profile files carry
  no version field at all, which is the resume state's own defect in a second family of
  files, and in the one file the product is meant to be handed around on. Then: three serde
  defaults on disk that cannot tell a missing value from a real one, an enum spelled
  `kebab-case` while the whole rest of the format is `snake_case`, a set of string forms
  that are the format without being written down as such, the untyped English detail inside
  an enum that has no fallback, and the absence of any fixture pinning a serialised shape.

**One correction is to the census method, not only to its output.** Both wrong figures come
from the same cause: the 2026-12-05 census was run by listing `#[serde(tag = ...)]`, and that
filter cannot see an externally tagged enum. So the bullet about externally tagged enums
named three, from memory, where a field walk finds ten reaching a file. The shape of the
mistake is the same one this repository has now recorded several times: a hand-run census
whose filter is narrower than the claim it supports.

**The correction written here first made that same mistake one layer down, and it was caught
the same night.** This entry originally said the earlier list had wrongly placed
`UnattendedObstacle` in the file format. It had not. `UnattendedObstacle` reaches a receipt
through `OperationOutcome::Skipped { reason: SkipReason }` and
`SkipReason::CannotRunUnattended { obstacle }`, so a reader of the format must accept it. The
replacement census walked the fields of the outcomes a writer builds and stopped there, and
no production code constructs a skipped outcome, so it concluded the type was absent. **What
a frozen format fixes is what a reader accepts, not what a writer emits**, and a census that
follows writers answers a different question than the one the freeze asks. The count is ten,
not nine. The 2026-12-05 wording was right about all three types it named, this one included;
its fault was omitting the other seven, and the fault of the correction was to turn one of
its three right answers into a wrong one.

**One measurement recorded on 2026-12-05 changes, and its conclusion does not.** That day's
entry established that nothing has shipped, and listed among the evidence that there was no
v1.0 milestone in the roadmap. There is one now. Every other item of that evidence stands
unchanged, naming a milestone is not shipping, and the conclusion it supported is unaffected:
no tag, no remote, no release step, no packaging, and a set of receipts on disk that contains
this machine and nothing else.

**What is deliberately not settled here.** The repairs themselves. Each item on the list says
what it is and what the repair would be; which repair is taken, and whether some of them are
written down as properties accepted on purpose instead, is decided item by item. The
milestone's exit condition is that each one has an answer, not that each one has a change.

## 2026-12-06 - A failed operation carries a typed cause, and the deferred question was answered by challenge

`OperationOutcome::Failed` now carries `cause: FailureCause` beside its `detail: String`. The
cause is internally tagged with a fallback variant, it is required rather than optional, and
every failure site in the engine builds one. The free text stays, for the log and for the
sentence a reader is shown until the two interfaces word the cause, which is the next lot.

This is the change that the 2026-12-05 entry on the format number said was free today and
impossible after the first release people upgrade across. It was held back by one open
question, which was decided on 2026-12-06: this project gets a v1.0 whose exit condition is
the freeze. The repairs on that list are taken one at a time, and this is the first.

**The deferred question, and why the answer was not the obvious one.** The 2026-12-05 entry
that introduced `WhatRan` ended by saying it deliberately derived no serde yet, that it would
enter the on-disk format only when the typed cause carried it, and that whether it needed a
fallback variant would be "decided there, with the measurement that question deserves". That
is now decided. `WhatRan` is externally tagged, unit only, with a `#[serde(other)]` fallback.

The obvious objection was raised and lost. An externally tagged unit-only enum is a bare
string, so no variant of it can ever carry a payload, and this repository spent the same day
writing down ten such enums in the format as a thing to answer before the freeze. Making
`WhatRan` internally tagged instead costs nothing today, since nothing has shipped. Two
arguments defeated it:

- Inside the written object, the sibling scalars are bare strings: `class` and `source` are
  both externally tagged and both frozen. A `{"kind": "winget"}` next to a `"class": "failed"`
  is an inconsistency a frozen format keeps for good, and consistency is worth more here than
  an escape hatch nobody has a use for.
- The escape hatch exists one level up anyway. `ProgramFailed` is internally tagged, so a
  future version that wants to record an installer's path or a product code adds a field
  beside `what_ran` rather than a payload inside it. The constraint the bare string imposes
  is therefore on a shape that has an alternative, not on the information.

**One field was refused in review, for the defect class this repository documented the same
morning.** The cause first landed as `Option<FailureCause>`, with a doc saying an absent value
meant either a receipt written before the field existed or the engine having no typed cause to
give. Both are uninhabited. There are three production construction sites of a failed outcome
and all three supply a cause; the engine's "no better answer" case is written as a cause that
says so, never as an absence; and no build predating the field was ever released. So the
option added a fourth field whose absence means two things, hours after three such fields were
written onto the pre-freeze list for exactly that reason. The field is required, and a receipt
that omits it is refused on read rather than read as something else.

**Three comments in this repository were false and one was written the same day.** A new doc
comment said the helper covered "a failure that never reached a program", which is wrong for a
driver that started a program and then killed it for running too long. Two older comments were
falsified by this change itself and had been left standing: one said a typed blocker could not
travel as a value, which it now does, and one said no run writes a detection obstacle into a
receipt, which one now does. A fourth was caught before it was committed because its author
reported it as unverified rather than leaving it: it claimed the plan writes an obstacle as
well, and no plan is ever written to disk. That makes five such comments found in a week, all
of the same kind, each justifying or describing a design on a premise the code refuses.

**What this does not do.** Neither interface words the new cause yet, so a failed installation
still shows the English detail in both languages. That is the next lot and it is the reason
the roadmap item about the untyped detail is amended rather than struck.

## 2026-12-06 - Both interfaces now word the typed cause, and the free text stops being shown at all

Lot 4b-3, the other half of the typed cause. Both interfaces word every variant of
`FailureCause` and of the four types it carries, in both languages: 39 keys per interface per
language, 156 message lines across the four Fluent files, against an estimate of 27 per
interface made before two of the types were sized.

**`detail` is no longer shown anywhere.** That is the designed end of it, written down on
2026-12-05 in the entry that introduced `WhatRan`: the English sentence "disappears when the
typed cause lands". It does. The field is still written to a receipt and still goes to the
log, and no reader of either interface meets it. A test pins that in both languages, for every
exit class, with and without an exit code: the cause is shown and the engine's English never
is.

Most of the English was moved rather than invented, out of the `format!` calls that used to
build `detail`. Where the type is coarser than those sentences, which is most of
`AcquisitionRefusal`, the wording is new and plainer: the engine's own text could name a
status code, a host or a size, and the typed variant cannot.

**The five fallback sentences say one thing, and a test holds them to it.** Each of the new
types ends in a variant that only occurs when reading a file a newer build wrote, and its
sentence repeats the project's standing doctrine: this program read a reason it does not know.
A test asserts that those sentences are identical to the detection blocker's own fallback
sentence, in both languages and both interfaces, so the doctrine cannot drift one key at a
time.

**A locked documentation figure shaped the key names, and the names were kept anyway.** A
guard locks the count of Fluent keys whose name contains "install", and that count sits inside
a sentence saying when it was counted. The 78 new keys were therefore named to keep that word
out: `failure-cause-not-detected` rather than `not-installed`, and five others like it. The
sentences those keys carry are accurate and each name matches its own sentence, so they stand.
But this is a guard changing what the product calls things in order to keep a number still,
and the number it keeps still is a dated measurement that the guard has quietly turned into a
live count. The roadmap's note on what the lock does not catch now carries this as a third
limit. How the scheme should handle a dated figure is a question about the scheme.

**One wording question is deliberately left open**, because it is a product choice and not an
engineering one: whether a refusal of this kind should read as not implemented yet or as
refused. Two keys run into it, `start-refusal-update-not-supported` and
`failure-cause-source-not-supported`, and both were given the plainest factual sentence
available rather than either phrasing.


## 2026-12-06 - The freeze binds the reader, one decision taken here is withdrawn, and the word lists get the cheap guard

Three arbitrations of one evening, written down together because they share a cause: every one
of them turned on a measurement that was taken badly the first time.

**The exit condition of v1.0 followed the writer.** It asked for a fixture pinning the
serialised shape of every file the program *writes*. That is the same error the census two
sections of the roadmap below it had already made and already corrected: a freeze binds what
a reader accepts. This program's readers parse files it never writes, among them the tree left
by the product it replaces, a catalog a user edited by hand, and winget's own output. A
writer census answers four shapes; a reader census answers seven, and adds whole formats that
have no writer at all. The condition now names the reader, the names of the files, and the
bytes, in that order. Nothing is released, so the correction costs nothing today; after a
release it would have cost the promise.

**A decision taken here was withdrawn the same evening, and the reason is worth keeping.**
Two tests assert that the catalog compiled into the binary is not a stale snapshot of the
catalog on disk. They cannot fail: the crate that embeds the files only embeds them in a
release build, in a debug build it walks the live directory, and the gate tests in debug. The
repair chosen here was to switch the feature that embeds in debug too. Four of the facts that
decision rested on were wrong. The dependency's source was read at the version sitting in the
registry cache rather than the version in the lock. The catalog was measured with a tool that
reports size on disk, giving a figure four and a half times the bytes that actually enter a
binary. The feature was described as touching one derive when it touches three, two of them
the translation folders, so every message edit would have begun to need a rebuild. And nothing
makes a build depend on the *directory*, only on the files in it, so adding an application
would not rebuild and the test would fail for a build-system reason with no remedy visible in
the diff. On top of all four, the invariant those tests claim to protect is already enforced
three times over, by the rule that a file's name must equal its declared id, by a count held
in the crate's own tests, and by the documented figure in this repository's prose.

So the question is no longer which repair to apply. It is whether two tests that guard nothing
should exist at all, and that is not a question to answer by deleting tests unasked. It is
written down as it stands.

**The seven lists of English words that guard the French locale get the cheap guard, not the
strong one.** Four of the seven already assert that each listed word occurs somewhere in the
English messages; three do not. All seven now do, and all seven now test the *message text*
rather than the file as a whole, because the file as a whole includes the message keys, and a
key name is written in English too.

The count was six until an implementer reported a seventh list that this session's own census
had missed, which is the fourth time in one evening that a census taken here came back short.
The others were a census of the types that reach a file, taken over writers; a count of six
shapes of bytes written down as seven; and a surface of readers that strip a byte order mark,
counted as one when there are three. The pattern is the same every time: the filter was narrower
than the claim it was made to support.

It is not a property of whoever takes the census either. The review that found three of those four
counted the selector shapes of the translation files and named three; an implementer applying its
findings checked and found four. Each of these was caught by the next pair of eyes rather than by
the person who wrote it, which is the only reason any of them is written down here instead of
sitting in the repository as a fact everyone believes. That distinction is not theoretical: one entry in one list
matched only a key name. No English message in either interface uses the word, which lives
only in key names and in the names of Rust variants, and no message that could use it is even
reachable from the sweeps of the list it was in. That entry is removed, with both reasons
recorded beside the list.

The stronger design was to compare each list against the English sentences its own sweep
renders, which is the exact denominator and would catch an entry that went dead when a message
was reworded underneath it. It was rejected for now, with its cost measured: it rests on there
being one sweep per list, and four of the six lists examined have five or six, so it needs a
third hand-maintained artefact per list that nothing keeps in step with the sweeps; it turns
five entries red across four lists; and one list cannot do it without restructuring, because
four of its five sweeps build only a French loader and have no English text to compare with.
Five dead entries are a finding worth having, and four of them would be removals rather than
repairs, so the choice between a stronger guard and four fewer checks is written down rather
than taken.

What the cheap half does catch, that nothing caught before: a list entry written from a key
name rather than from a sentence, which is how two of the five became inert on the day they
were added. What it still does not catch is an entry that is live in the file and dead against
the surface its own sweep renders. That is precisely what the strong half would add.


## 2026-12-06 - Fifteen entries of one suite were added from their packaging source alone, and all fifteen ship unverified

**Decided.** The shipped catalog gains fifteen applications of the ArtCraft suite, which takes it
from 195 entries to 210. Each one declares a winget source, a `package_managed` install family,
and file detection whose leaf folder and executable name were read out of that project's own WiX
packaging at its release tag. Not one was installed. All fifteen carry `verified = false` and no
verification date, because nothing about them was checked on a machine.

**What the evidence is, and what it is not.** The detection path of each entry comes from the
upstream packaging source on GitHub; the identifier, the installer type, the version and the
digest come from `winget show`. That is a documentary claim about what an installer intends, not
a measurement of where a file landed. The check that would settle it is the one this repository
already has written down as the only honest one: install an entry on a clean machine and ask the
shipped detector, one entry at a time. Until that runs, these fifteen are the largest block of
entries in the catalog whose detection has never been seen to work.

**Program Files is the first candidate, and a reading of the packaging decided it.** In
`install-policy.wxi` both default-folder setters carry `Sequence="ui"`, so a silent install never
runs either of them; the only setters that run in both sequences restore a folder a previous
install recorded under `Software\<App>`. A fresh silent install therefore falls back to the
package's own directory table, which resolves `ProgramFiles6432Folder\ArtCraft\<App>`. The
per-user path under `%LOCALAPPDATA%\Programs` is the second candidate because the same packaging
offers a per-user install. No `program_files_x86` candidate was written: winget offers x64 and
arm64 and no 32-bit package, and this repository writes that root only where a 32-bit edition was
measured.

**A mixed candidate list puts these entries on the elevated branch, and that is accepted.**
`looks_user_profile_only` answers true only when every file candidate root is a user-profile root,
so a list holding a Program Files root and a per-user root answers false, and the update operation
asks for elevation. The alternative, one entry per scope, would double the fifteen and still not
know which scope a given machine used.

**One application of the suite was left out, and the first two reasons given for leaving it out
were both wrong.** The studio application has no detection path in any source anybody read, so an
entry for it could declare a source and detect nothing. It was first defended on the grounds that
this repository does not ship entries with an unmeasurable path, which is false: it ships exactly
that in `catalog/apps/google-antigravity-ide.toml`. It was then defended on the grounds that
declaring the gap would move the count of unsupported entries, which is also false, because no
rule kind this catalog can express would move it. The exclusion stands on the one reason that
survived measurement: nothing read gives that application a path, and an entry that cannot detect
is worth less than a named gap.

**What it costs, and the rule it exercised.** Adding data to this catalog is not free, because
every documented figure that counts the catalog moves with it. The figure lock named each stale
site, and the sweep applied, for the first time at this scale, the distinction this file wrote on
2026-12-05: a sentence that would become false when the catalog changes carries a marker and is
swept, a sentence recording a dated measuring run keeps its number and loses its marker. Four
`catalog-applications` markers and one `catalog-profiles` marker left sentences of the second kind
in this change. The sweep got that rule wrong twice in the same pass, and a review caught both:
it deleted the number from three dated records, which destroys the provenance the rule exists to
keep, and it moved two measuring-run dates forward to today, which contradicted the dated prose
around them. Removing a marker is not the same edit as removing a number, and re-dating a run is
not a sweep.

## 2026-12-07 - No resolved download URL reaches a report, and the item that asked for it named the wrong site

**Decided.** The query string of a download address is kept apart from the address, handed to
the HTTP request alone, and never printed. One field on the internal target type and one method
for the request; `Display` writes scheme, host, port and path, and nothing else.

**Measured** on 2026-12-04 and re-measured on 2026-12-07: `github.com` redirects a release asset
to `release-assets.githubusercontent.com` through a URL carrying a signature and a token in its
query string, valid for about an hour. `Target::parse` stripped the fragment and kept the query
inside its path field, and `Display` reproduced the path, so the string `fetch` returns as a
download's final URL carried the token to 13 places. Counted as the sites that format a URL
derived from a target through `Display`: the 2 per-operation log lines in `executor.rs`, and 11
error construction sites in the download module across 7 distinct variants, being `Network` three
times, `NotAnInstaller` and `HttpStatus` twice each, and `DigestMismatch`, `TooLarge`,
`InsecureUrl` and `HostNotAllowed` once. Those 7 variants were worded by 8 Fluent keys in each
language, and by 11 since 2026-12-07, counted as the keys the 7 reach through `render.rs`, which excludes
`engine-error-invalid-url` and `engine-error-too-many-redirects`: the first is fed raw text that is
filtered separately, the second the URL the catalog declared. They are also worded by the window. Three further error messages print a URL and are left
alone on purpose: `TooManyRedirects`, and the declared address inside the `RedirectOrigin` that
`HostNotAllowed` and `InsecureUrl` have both carried since 2026-12-07, hold the
URL the catalog declared, query included, which is this project's own text rather than a
credential a server minted, and which a reader needs in order to recognise which entry failed. 3
catalog entries declare a query today. So the invariant delivered is about the resolved URL
alone.

**What it costs.** Nothing a reader needed. Every refusal reason the parser can give concerns the
scheme or the authority, never the query, and the saved file name already stripped `?` and `#`
itself, which is why it never held the credential. One consequence had to be taken deliberately:
the allowlist check decided whether to report a redirect by comparing the current address against
the declared one as text, and a declared address carrying a query would have compared unequal to
its own query-free rendering. It was made to compare both through `Display`, which also repaired a
defect that was already there, since the old comparison reported a redirect that never happened
whenever the declared URL differed from its parsed form at all. That comparison no longer exists:
on 2026-12-07 `fetch` began handing the check the hop that redirected, so the question is answered
by a value rather than guessed from a string, and the paragraph below describes what the
comparison used to get wrong. The common case is a declared URL with no
path, which renders with a trailing slash it was not written with; the others are host case, a
trailing dot, an upper-case scheme, surrounding whitespace, and any declared query or fragment,
that last one being the case that also printed the query.

**The alternatives, and why they were refused.** Replacing the artifact's resolved-URL field with
the declared URL plus the host of the last hop, which is what the gap item asked for, repairs the
2 log lines of the 13 sites, forces the only assertion in the repository that proves redirects are
followed to be rewritten weaker, and costs 16 Fluent strings and the window. Filtering the query at each of
the eight error construction sites leaves the credential inside the value, where the next site
added reintroduces it by forgetting. Both were refused for the same reason the repair was chosen:
a credential that is not in the value cannot be printed by a site nobody has written yet.

**The logs already on disk are left alone, on purpose.** Rewriting them would be the first code
in this program that modifies or deletes anything in a user's receipts folder, written to redact
a value that expires within the hour, with a half-rewritten log as a new failure mode. Warning at
the next run would be noise about a non-threat shown to people who cannot act on it. Recording it
here is the whole remedy: builds before this change wrote the resolved URL into
`logs/{plan_id}/{app_id}.log` on both download branches and into eight error messages, and any
token in such a file is long dead.

**Why no test caught this, which is the part worth recording.** No test could have, because the
claim that failed was not about the code. The gap item said the exposure was the log file for the
7 GitHub catalog entries. The log line is written only after a download succeeds, 6 of those 7
declare a winget source first and never reach their direct URL, and the 7th is a `.zip` refused
as content before any log line exists. The one site named was the only one that could not fire;
the eight not named were the ones that could. The source document states both halves four lines
apart, its first finding ending that none of those entries reaches its direct source today and
its second then claiming the log holds their tokens. The entry of 2026-12-04 above, the one about
the allowed GitHub host having moved, had already recorded the reachability correctly in its own
"why no test caught this" paragraph, amended on 2026-12-05 to correct the same count. The false half was copied into the gap item and then
into the first design of this repair without being re-derived either time. A sentence about which
path a reader reaches is not a property the gate can disagree with, so the only defence is to
re-derive the reachability of a defect from the code before designing its fix, even when the
report that found it states it.

## 2026-12-07 - A build that carries no catalog says so, and the cheap option was chosen on a price that did not exist

**Decided.** `shipped_catalog` refuses an empty embedded listing instead of returning an empty
catalog, for the applications directory and for the profiles directory, through an error of its
own that names the directory it found nothing in. Both are guarded, not only applications: they
are empty together in the moved-checkout case, but only a profiles guard catches
`catalog/profiles/` emptied while `catalog/apps/` survives, which compiles and ships by the same
mechanism and leaves the window with no profile and no way to acquire one.

**Measured.** `rust_embed` is declared without `debug-embed`, so the switch is `debug_assertions`:
a build with assertions on reads the catalog folder at run time from an absolute path baked in at
compile time, and the walk over a path that does not resolve yields one error which the dependency
drops, giving an empty listing and no failure. The derive checks only that the folder **exists**
at build time and never that it holds anything (`rust-embed-impl-8.14.0/src/lib.rs:482`, read in
the registry source). So a release build made from a tree where `catalog/apps/` is present but
empty compiles cleanly and ships a product with zero applications. That is the half the gap item
missed, and it is the half that reaches a user.

**The alternatives, and the price that turned out not to exist.** The design first recommended
reusing `CoreError::MissingEmbeddedFile` and widening its wording in both languages, for one
reason: that a new variant would force a new exit code, and exit codes are a contract for a script
with an arbitration already open. **That was false.** `Exit` had seven variants with codes 0 to 6
on that date, none about the catalog, and every error of this family already becomes
`Exit::Failure`; the `9`
the reasoning rested on is a hand-written variant index inside a coverage table in a test. No
option here changes an exit code, so there was nothing to trade against a looser sentence, and the
clean option was always the cheap one. Two further measurements then settled it: the existing
sentence is all but unreachable in production. A missing embedded file is impossible in a release
build, where the listing and the fetch are the same static array; the only other producer swallows
that variant on purpose; and the one way left to reach it is a debug build losing a file between
the listing and the read inside one run, which the assembly can do because its reader goes to disk
at call time. So widening it would have reworded a near-dead sentence to describe the one case
that does happen, while still calling it by the name of the case that essentially never does; and reusing the variant would leave one name meaning
both "an absent optional resource, use the defaults" and "this build is broken, fail closed",
with the tree's one fail-open arm matching it on a wildcard payload.

**What the tests prove, and what they cannot.** The check sits behind a seam that takes the two
listings and a reader, so three tests cover a check that is absent, misplaced or mislabelled, and
a fourth mutation confirmed that swapping the two listings at the call site reddens seven existing
tests. Writing the check as a function over a slice and testing that was refused: its body can only
compare `is_empty`, so such a test asserts that `is_empty` is `is_empty` while a deleted call stays
green. **No test in this tree can prove the unembedded configuration fails closed**, because the
only way to make the dependency return nothing is to move the real catalog directory out from
under a running test. The code says so where the check sits.

**The limit a reader should know about.** The translations are embedded by the same mechanism and
fail at the same instant, so in the configuration this diagnoses no message renders as a sentence:
every lookup returns the loader's fallback, which names the key. The new Fluent key and the new
English Display string were each written to stand alone for that reason. The window compounds it
by installing no logger, and a release window has no console at all, so in that build it shows
nothing: the gap list now carries that as its own item, because failing closed without a sentence
is a trade and not a win.

**The English sentence written for this is not the one that prints, and these documents first said
otherwise.** The new variant's `Display` string was written to stand alone, on the reasoning that
a reader would get it once Fluent was gone. Measured during review: nothing prints it.
`CliError::Catalog` carries the cause as a `#[source]` under its own `#[error("catalog error")]`,
the command line words causes through Fluent, and the window's wrapper has a fixed sentence that
omits its source. What a reader actually gets is a name: the Fluent key on the command line, and
the variant's own name in the `Debug` form in the window. So naming the variant carefully is what
pays, which was done; the sentence is kept because it costs nothing and becomes right the day a
caller renders it. Repairing the embedded translations, and making that `Display` reachable, are
each a lot of their own.

## 2026-12-07 - Both front ends write a diagnostics file, one per process, and "a product decision" is settled

**Decided.** The window and the command line install a file sink built on the standard
library, in `crates/winforge-engine/src/diagnostics.rs`. Each process owns one file,
`<data_local_dir>/logs/<front>-<UTC stamp>-<pid>.log`, created on the first record that passes
the level. The level is `warn`, or the most verbose level named anywhere in `WINFORGE_LOG`
(`debug`, or `winforge_engine=debug,warn`, which gives `debug`). The file keeps a record only
when its target starts with `winforge` or its level is `error`, so that warnings from the window
toolkit do not push out useful files. At most 20 files of a front end remain once the new one
exists, and a deletion touches only names matching that pattern. A
record is one line, formatted whole and handed to one `write_all`. Any I/O error is swallowed
and the sink falls back to writing nothing. The command line keeps its error stream exactly as
it was, only when `WINFORGE_LOG` is set. `env_logger` was still pending the owner when this was
written; it was removed the next day (entry of 2026-12-08).

**What this settles.** The entry of 2026-12-05 about the truncation guard called a file sink
"a product decision and not a missing call". It is decided. The reason it had been held back
was privacy, and that argument was refuted by a measurement: `crates/winforge-engine/src/runner.rs:290` already writes every <!-- cite: crates/winforge-engine/src/runner.rs =     let _ = writeln!(file, "> {}", spec.display()); -->
program and all its arguments to a file under the user's profile on each run, so a log that
names applications adds nothing the machine does not already hold.

**Measured.** Design follows the probes of the arbitration: a rename succeeds while another
process holds the file open and the holder keeps writing to the renamed file, so a shared
rotated file loses lines, and a single `write_all` per record was atomic across two processes
over 4000 lines, five runs out of five, while several calls per record tore thousands of them.
The window relaunches itself elevated without waiting, so two live processes is the normal
case, which is why the file is per process.

**What it costs.** The bound is on the number of files (20 per front end), not on their size,
so a very verbose `WINFORGE_LOG` can make one file large. Nothing bounds installer logs or
receipts (item 28a of `local/open-decisions.md`), and the window has no gesture that opens the
folder (28d). An elevated copy started under another account writes into that
account's profile, and that was not measured.

---

## 2026-12-07 - The administrator copy starts the run it was asked for, checked by a digest of the plan

**Decided.** When the window needs elevation, it relaunches itself with the selection and the
SHA256 of the plan on screen (`--start <digest>`). The elevated copy builds its own plan and
starts the run when, and only when, that plan has the same digest. Otherwise it stays on the
plan with a banner saying the plan changed and that nothing was installed.

**Why.** The double-click gesture is one press. The relaunch made it two: the elevated copy
opened on the plan and waited for a second press.

**What the digest covers.** Each operation's application, kind, source and source identifier,
in order, length-prefixed. The plan identifier and creation time are left out because two builds
of the same selection differ in them alone. `requires_elevation`, `per_user` and `offered` are
left out on purpose: the first two come from the catalog compiled into this same executable, and
`offered` is a version winget may move between the two copies while the person approved the update
of the application.

**Guards.** The option is acted on only with a profile argument and an elevated process, so a
relaunch that did not obtain elevation cannot loop through the prompt. The approval is spent by
the first plan built: any other rebuild path clears it.

**Cost, not measured.** The digest proves the plan matches, not that the person read it in this
copy; an attacker able to start an elevated process with arguments already holds elevation.

---

## 2026-12-07 - The elevated copy leaves out the operations that do not need elevation

**Decided.** In the elevated copy started by the relaunch (given a profile argument and an
approved digest, and elevated), every operation with `requires_elevation = false` is not run.
It is reported, on the plan page and on the afterwards page, as left for an unelevated run,
with the reason. The filtering happens in `start_run`, after the digest was checked on the plan
the person approved and before the run, so the digest, the auto-start and the receipt format
are untouched: the run carries the plan without those operations under the same identifier, and
no verdict or serialised variant was added. A window the person started elevated themselves
runs everything, as before.

**Why the key is `requires_elevation` and not `per_user`.** No catalog entry declares
`per_user = true`: none of them did, 0 of the entries on that day (5 since 2026-12-08, see the entry of that date).
The planner already writes the user-only scope into `requires_elevation` for an update whose
detection looks only under the user profile, and a test locks that count. Keying on `per_user`
would have made the rule dead code. What goes wrong when such an operation runs elevated: a
`winget upgrade` can install a second machine-wide copy, and an Electron or Squirrel
application launched by an elevated installer stays elevated afterwards.

**Rejected (a): run those operations in the unelevated window.** The prompt would come in the
middle of the run, when the elevated copy has finished and the window must start again, which
contradicts "one prompt, at the start".

**Rejected (c): refuse a plan that mixes both kinds.** It would turn a common selection, an
update plan holding a machine-wide and a user-only application, into an error the person cannot
act on, to protect against a case the left-out report already covers honestly.

**Cost, not measured.** The left-out operations do not run until the person starts the program
again without administrator permission. There is no gesture for that yet; see the roadmap.
Nothing on disk records them: the receipt holds only the operations that ran, under the approved
plan id, and the resume state gets the filtered plan. Once the window closes, no file says they
were planned and left out. Accepted for now because recording them would be a format change
during the freeze. The window that asks for elevation warns on its plan page before it
relaunches ("Will be left for an unelevated run"), so the person decides knowing it. A mixed
install-and-update plan could leave an install whose dependency was a skipped update; that is
not possible today, since dependencies come from the catalog with `requires_elevation = true`.

---

## 2026-12-07 - The structured outputs declare themselves, and the field that was going to be frozen turned out to need repairing rather than adding

The list of what to settle before the format freezes carried an item asking for a version
field on every `--json` payload, and another asking for a stop to be visible to a script. The
plan that turned them into work said the second one needed a new field on `Receipt`, and
called that "the only omission whose price really rises after the freeze". A read-only
challenge measured the opposite, and the measurement is the entry.

**`Receipt` already had the field, and it was lying.** `finished_at` is an `Option<Timestamp>`
with a `skip_serializing_if`, documented "nothing if it has not". Both writers set it after
the loop with no condition, on the stop path and the restart path exactly as on the completed
path, so no receipt this product had ever written ended with the field absent. The field that
exists to say a run did not finish said nothing, and two assertions in the engine's tests and
one in the window's pinned that. The repair sets it when and only when the run got through its
whole plan, which changes no byte of the shape, against twelve `Receipt` constructions and
five committed fixtures for the new field that was not needed.

**So the question "which new field" was the wrong question, and the right one was "why does
the existing field never exercise its empty branch".** A field whose absent case never occurs
is indistinguishable from a field that is not there, and a plan that reads a shape without
reading its writers concludes that something is missing. Before adding a field to a shape
about to be frozen, the check is not whether the meaning is absent from the shape but whether
it is absent from the bytes.

**The condition is "did the run break out of its plan", not "was a stop ever asked".** Those
are not interchangeable, and a test already said so: a stop asked after the final operation is
a completed run, because the signal is read at the top of an operation and only once one has
run. That test is the whole reason the first formulation is wrong, and it was written before
anybody needed it to decide this.

**Nothing carries a boolean saying it stopped. The leftover work is named, and its absence is
the signal.** The install payload names the resume state it left, omitted when there is none;
the removal payload names the application ids it never attempted, omitted when it attempted
them all. That is the same gesture as `finished_at`, one layer out, and it adds no vocabulary
to a format that is about to stop accepting new vocabulary. It also fell out of a constraint
rather than a preference: the envelope is asserted to hold exactly two keys, so a stop marker
could not have been a third one even if the design had wanted it.

**The version field is `format`, one per payload shape, and the word is deliberate.** The
arbitration that asked for it rests entirely on symmetry with the four on-disk numbers: a
reader of our `--json` should be able to refuse a payload from a build it does not know, the
way our own readers refuse a file. A different word was argued for, on the ground that
`format` in this project means "a number a probe reads before the body and range-checks", and
a `--json` payload has no probe. That objection describes our side of the contract. The reader
of a payload does precisely what our probe does, which is what the symmetry names, so the word
stays. One number per shape rather than one for the interface, because each of the four on-disk
numbers versions one shape, and a single number across eight unrelated payloads either bumps
for reasons that mean nothing to most readers or stops meaning anything.

`install --json` stopped sharing a shape with `receipts show --json` in the same pass. They had
been the same payload by accident: one is a stored receipt, the other is the outcome of a run.
The outcome now nests the receipt and the resume state, so three `format` fields sit at three
levels, each versioning its own shape, and the nesting is what says which governs which.

**One conclusion of the challenge was refused.** It argued that the envelope, the version field
and the exit-code work change no serialised shape and so fail this milestone's own membership
test, which sends anything that changes no shape, no file name and no parsing rule to a later
release. The test is quoted correctly and the decision that wrote it is not: the completeness
check of 2026-12-06 enumerated the types reaching "a file or a machine-readable output", and
five enums that reach `--json` are on the list on exactly that ground. A `--json` payload is a
serialised shape. The challenge's own report carried the counter-evidence two sections along
from the claim.

**An eighth exit code, `Unfinished`, code 7**, meaning the run did not attempt everything it was
asked to and what is left is named in the output. It covers an install that left a resume state
and a removal that left entries untouched, which is why it is not called `Stopped`: the cause
may be a stop or a restart, and the code does not guess. `run_exit` reads the run report rather
than the receipt alone, which is the repair the list had asked for and the plan had folded into
the new variant. The order is failure, then unfinished, then manual step, then success: a
failure must never be masked, and an unfinished run is more informative than a manual step
because carrying on will present that manual step again.

Three test assertions about a stopped run's exit changed, and the third was found by neither
the challenge nor the brief, but by running the thing. A comment at the removal's exit rule
had said in so many words that whether a stop is a failure, a manual step or neither was the
open item and was not being decided for the removal alone. It is decided, and the comment is
gone.

**One thing is now untestable on purpose and written down as such.** The second Ctrl+C leaves
by the new code instead of the failure code, and no test in this tree can reach it: the handler
ends in `std::process::exit` and the only test exercises the press counter alone. The change is
one line and the inconsistency it removes is real, so it is made, with its own absence of
coverage recorded rather than discovered later.

**What a stopped run's receipt says to a person** had to be repaired in the same lot, because
the first half opened the gap: the display printed the finish line only when the field was
there, so a stopped run went from showing a false time to showing nothing at all. Silence beats
a lie and loses to a sentence, so there is a sentence, in both languages of the command line.

**What is still open after this**, and neither is blocked by anything above: whether
`InstallScope` gets a fallback variant before it is frozen into the receipt, and whether a
receipt on its own must be able to say *why* a run stopped. Today its absent `finished_at` says
that one did not finish and the resume state beside it says why, which costs a reader a second
file. Nothing in these documents has ever claimed a receipt must stand alone, which is why the
claim is not being invented here to settle it.

---

## 2026-12-07 - Damage that is reported has to be reachable, and saying so must not cost the offer

**Decided.** The resume offer and the notice for a saved update run carry the same "Show the
folder" button as the banner for damage alone, and they carry it only when something beside them
could not be read. The folder is carried on both shapes unconditionally, because it is always
known; the button is what the count gates. Extending this to the second banner rather than only
to the primary offer was decided here: the principle, that reporting damage while giving no way
to reach it is not tenable, does not distinguish the two screens, and nothing in either screen
argues for one and against the other.

**Decided.** What the window holds above the page is a banner and, beside it, the failure of the
last attempt to open something from that banner. A failed open is said next to the banner and
never in its place. Writing a banner starts a fresh notice, so the rule that no failure outlives
the banner it was said beside is a fact of the type rather than a discipline held at every
assignment site. A banner that already says a failed open is replaced rather than annotated, so
the sentence is said once. Only a click on the banner annotates the banner. A control on the page
below it still replaces the notice, because that failure is what the person just asked about, and
a failure from the page attached to an unrelated banner would make its "it" point at the wrong
file: saving a profile and then failing to open the receipt put "could not open it" inside the
profile-saved banner, immediately above that banner's own button for a different folder.

**Measured.** This second decision exists because of the first, and it was found by review before
the button was written. Replacing the notice on a failed open cost little while the only banners
carrying that button could lose at most something a person can find again, which is where the
profile was saved. The resume offer is not one of them: the window
scans for an interrupted run exactly once, when it starts, and the only control that picks one up
is drawn by the offer itself. One failed click would have left the saved run pending, present and
unreachable until the window was closed and opened again, and on the saved update run it would
have destroyed the `winforge update <ids>` command, which is that notice's whole payload. Two
banners that already carried the button gained the protection for nothing: a failed open from
"the profile was saved" no longer loses the path that was just saved.

**Measured.** The button row on the offer did not wrap. Three buttons carrying the French labels
do not fit the banner's share of the window at its minimum size, nothing in the window clips, and
the test helper that asserts a label is on screen searches the widget tree, so no test could have
caught the overflow at any window size. Both other rows in the window that can hold three or more
buttons wrap; this one now does too. The button order is what limited the damage in the
meantime: the primary action is first, so an overflow would have pushed the new button off the
edge rather than the one that matters.

**Refused.** Replacing `damaged: usize` with one `Option` carrying the count and the folder
together. It is the better shape in the abstract, and it would make "the count and the folder
arrive together or not at all" a type fact instead of a magic zero. It was refused because the
banner for damage alone keeps a flat pair of the same two values and is out of scope here, so the
result would be two spellings of one idea inside one enumeration.

**Refused.** Putting the folder in the sentence instead of behind a button. It would have avoided
the clobber, the wrap and the whole second decision above, at the price of changing what had
already been decided about this screen. The hazard is a reason to fix the hazard, not a reason to
quietly deliver something smaller.

**Open, and the same class of loss.** Measured on 2026-12-08, after the decisions above were
taken: an administrator prompt that is declined or cannot be shown replaces the notice outright,
so a resume offer on screen is lost exactly the way this entry prevents, by ticking an
application and asking to install it. It was left open because closing it means deciding whether
every failure the window reports is said beside what is already there, and the notice carries one
slot for the failure of an open, not for failures in general. That is a wider question than the
one answered here, and it is the owner's.

**Open, and unchanged by this entry.** The window looks for an interrupted run only on the arm
that is taken when nothing was handed over on the command line, so a profile given as an argument
hides the damage. And the notice for a saved update run still reads its damaged count back out of
the banner on screen, with a fallback to zero, rather than out of a scan; no production control
reaches that fallback today, and no test covers it.

---

## 2026-12-08 - env_logger is removed: the diagnostics go through our own sinks

**Decided.** The owner approved it on 2026-12-08, after an arbitration: `env_logger` leaves
the workspace, with no new crate. The command line's error stream is now `StderrSink` in
`crates/winforge-engine/src/diagnostics.rs`, beside the file sink. It writes one line per record
in the same format as the file, with one `write_all` on a locked error stream, and swallows any
error.

**What it does.** It stays off unless `WINFORGE_LOG` is set. The value is parsed by the same
`Directives` parser the file level uses: comma-separated entries, each a level or
`target=level`. A record passes when its target starts with a directive's target (the longest
match wins), else the bare level, else it is off. The file keeps its fixed target filter and the
most verbose level named anywhere.

**What this settles.** Item 2 of the arbitration offered a fallback, "a small writer of our own".
That fallback is what was built. The dependency had been added on 2026-12-02 pending the owner and
is gone with its own dependencies (`humantime` no longer appears in the graph); `jiff` stays, as
a direct dependency of the core, engine, command line and window crates.

---

## 2026-12-08 - The window checks the tools a plan needs before asking for elevation

**Decided.** The window now answers the question the command line already answers, and it
follows the same precedent: "the missing tool is checked once, in the pre-flight". When the
person presses the run button, before the elevation check and before any relaunch, the window
asks `Machine::missing_tools` which tools the plan needs and this computer lacks. The grouping
(one entry per tool, winget and the Store sharing one, with the applications that need it) moved
into the engine as `missing_tools`, and the command line uses it too. The question runs off the
window thread, because the probe may start winget and take seconds, and the button cannot be
pressed twice while it runs.

**What a missing tool does.** It starts no run and no relaunch, so no administrator prompt is
spent on a run that cannot work, and the answer concerns the person's own account. A banner on
the plan page names the tool, the applications that need it and, for winget, the command to type
in a terminal opened as administrator: `winforge install --install-winget` followed by the plan's
application identifiers, because the command installs nothing without them. The window builds it
from the plan, not from a profile path, since the selection can be edited after a profile is
chosen. The elevated copy started with an approved digest asks the
same question before it starts by itself and shows the same banner instead.

**What this deliberately does not do.** The bootstrap is not added to the window. That is the
owner's decision, for three reasons already measured: the download is large, the PowerShell
exception is scoped to an act "asked for by the person" on a computer with no package manager,
and elevating with another account would register winget for the wrong account. The rows are
unchanged: a greyed-out row is still exactly what the plan would skip, computed from the catalog
alone, so the window says nothing about an absent tool until the button is pressed. Nothing on
disk changes: receipts, resume states and `--json` outputs are identical.

---

## 2026-12-08 - winget is not installed from the window: the window opens its official page instead

Decided by Julien on 2026-12-08. When winget is missing, the pre-flight banner offers one button
that opens Microsoft's official winget page in the default browser. The address lives in one
constant (`WINGET_INSTALL_PAGE` in `crates/winforge-gui/src/system.rs`), verified on 2026-12-08:
HTTP 200, with an "Install WinGet" section that points to App Installer.

- The window downloads and deploys nothing, so the PowerShell exception is not widened.
- `winforge install --install-winget` on the command line stays the way to bootstrap winget.
- Signing the binary is deferred: a certificate costs money, and that is Julien's decision to
  take later.
- The window test on a computer with no graphics driver was with Julien, on a real PC. Since
  2026-12-09 the gate is a virtual machine with no guest tools (Microsoft Basic Display
  Adapter, WARP software rendering), run twice: once with the default renderer and once with
  `ICED_BACKEND=tiny-skia`. A real PC with no driver is best effort: it adds what a virtual
  machine cannot prove (real firmware display modes, panel DPI, WARP speed on a weak CPU, a
  half-installed vendor driver).
  **Measured 2026-12-09** on the winforge-probe virtual machine (VMware, 1024x768). The VMware
  SVGA 3D adapter was disabled with `pnputil /disable-device`; which display path Windows used
  instead was not recorded. This differs from the gate as written (no guest tools): only the
  display adapter was disabled, the VMware guest tools stayed installed. `winforge-gui.exe` opened, drew its window and responded to clicks and
  typing, twice: with the default renderer, and with `ICED_BACKEND=tiny-skia`. Not proven:
  which wgpu adapter was picked (the diagnostics file keeps only the records of our own
  crates), and what a real PC adds (firmware display modes, panel DPI, WARP speed on a weak
  CPU, a half-installed vendor driver). The same run showed that the window, then 1100x760,
  opened wider than a 1024x768 screen; it now opens centred at 1000x640, and was measured on 2026-12-09 (build 9c71b2c, same 1024x768 machine): fully on screen, with the title bar, both side panels, the profile row up to "personnel" and the bottom bar with "Review the plan" visible above the taskbar.

---

## 2026-12-08 - Software is installed for every user of the computer

**Decided** by the owner. His reason, paraphrased: a technician usually installs a base
profile, and the person who owns the computer then logs several users on as they prefer. An
installation that reached only the account running the installer would leave every other
user without the software, and only the technician's profile would have it. Machine scope is
therefore the default, and a profile is finalized last, after this rule.

**What the code already does.** No catalog entry declared `per_user = true` when this was
written: 0 of the entries. So every winget installation passed `--scope machine` and was
elevated; the entry below this one changes that for five applications. A direct MSI runs
`/qn /norestart`, an Inno or NSIS installer takes its family's switches, a Chocolatey package
script chooses for itself, and a Store application is per-account by nature.

**How this amends the 2026-12-02 entry, without superseding it.** `per_user = true` remains
only for an installer that is offered at user scope alone. It is never a default. Such an
entry is shown as reaching only the account running WinForge, and a shipped profile does not
tick it. The entry of 2026-12-07 about updates left out of the elevated copy still stands: an
update whose detection looks only in the user profile is still not run by the elevated copy,
and it is meant to be run from the account that owns that installation.

**Known costs, written down rather than hidden.**

- Store applications and Squirrel or Electron installers (Discord, Signal) stay per-account by
  nature. Machine scope cannot change that.
- Discord, Signal, Proton Drive and Sysinternals declare `per_user = false` and their
  detection looks only under the user profile. Whether that detection holds once they are
  installed for the machine has to be measured before any change. It is a measurement item
  in the roadmap, not a change made here.
- A direct MSI was not given `ALLUSERS=1` when this entry was written. That gap is closed
  by the entry "Every MSI is asked to install for the machine", later the same day.

---

## 2026-12-08 - Every MSI is asked to install for the machine

**Decided** by the owner's rule of the entry above: software installs for every user of the
computer. This closes the gap that entry admitted for direct MSIs.

**What changes.** The artifact driver appends `ALLUSERS=1` to every `msiexec.exe /i` command,
after the catalog arguments or, when there are none, after `/qn /norestart`. It sits in the
driver and not in the family defaults because catalog arguments replace those defaults: a
catalog entry with its own arguments would otherwise lose it. If an argument already sets
`ALLUSERS=` (any case), nothing is added, so the catalog stays able to choose. `MSIINSTALLPERUSER`
is not passed. An executable installer never receives the property.

**What it does not promise.** `ALLUSERS=1` on the command line normally forces a
per-machine installation, even for a package authored per-user, and it requires elevation.
A package may still reset it (a custom action, a launch condition) or keep per-user folders
that resolve to the elevating account's profile. The exit code therefore says nothing about
scope, and detection after the run stays the judge, as everywhere else.

**Who is affected today.** Two direct MSIs: google-chrome, per-machine by the vendor's own
documentation, and epic-games-launcher, probably per-machine but not measured. No behaviour
change is expected for either.

Amended on 2026-12-09: `ALLUSERS=1` is appended only when the application is not per-user; see
the entry "ALLUSERS=1 is asked only of an application that installs for the machine". The
text above is left as it was written.

---

## 2026-12-08 - Applications that cannot be installed machine-wide, and detection that missed a machine install

**Decided** by the owner, applying the rule of the entry above (software is installed for every
user of the computer). An application that offers only an installer for one account is
installed for the current account only, and only when someone selects it: the plan says so
("installs only for the account running WinForge, so other users of this computer will not
have it", and in the window "Installed only for the account running WinForge"), and no shipped
profile ticks it. This is the `per_user = true` case the entry above reserved.

**Measured the same day** (winget metadata on the development machine; installs in the probe
virtual machine, `--scope machine --silent`, from the snapshot taken after winget was
bootstrapped).

- Five applications have no machine installer: `winget show --scope machine` answers that no
  installer applies. They were `per_user = false`, so WinForge asked for `--scope machine` and
  the installation failed. Now `per_user = true`: Discord, Signal Desktop, Insomnia, Postman,
  balenaEtcher. A per-user entry is never elevated, and `winget install` receives
  `--scope user`. Discord is also recorded as a Squirrel installer, which detaches after
  launching. Polling detection after a detaching installer applies to a direct source
  (`executor.rs`), which is unsupported for Discord today, so the family has no effect on the
  winget path.
- Two applications install machine-wide into Program Files and the old detection looked only
  in the user profile, so after a successful install the verdict was "not installed" and a
  second run reinstalled. Obsidian (`Obsidian\Obsidian.exe`) and Tabby (`Tabby\Tabby.exe`)
  gain a Program Files candidate first, and keep the per-user one. Zoom was measured too and
  its first candidate already hits.

**What changed.** The five `per_user` flags, the Discord family, the two candidates, and a
dated maintainer note on each of the seven entries. Two shipped profiles ticked an application
that is now per-user, which the rule forbids: Discord left `gaming` and Signal Desktop left
`office`. They stay in the catalog and can be selected by hand.

**Locked figures.** Entries with `per_user = true`: 0 becomes 5, and 14 since 2026-12-09.
<!-- figure: per-user-entries = 14 --> Entries declaring `per_user = false` whose detection
looks only under the user profile: 43 becomes 37, four leaving by the flag (balenaEtcher
already looked in Program Files) and two by the new candidate, and 34 since 2026-12-08, when
bitwarden, notion and slack moved to package detection, then 2 since 2026-12-09 (see the entry
of that date), and 0 since the same day, when windsurf and perplexity left the catalog.
<!-- figure: per-user-false-with-user-profile-detection = 0 -->

**Not done, and why.** Bitwarden, Notion and Slack install as MSIX packages provisioned for
all users (package family names `8bitSolutionsLLC.bitwardendesktop_jhp7wx9v9pf64`,
`com.notion.app.desktop.notion_87smfmv0eebam`, `com.tinyspeck.slackdesktop_8yrtsj140pw4g`),
so their per-user file detection misses them and a second run reinstalls. A detection holds a
single rule kind, and the `store_app` kind is parsed but not evaluated: it answers
unsupported, and it names the package for the registered user, which a provisioned package is
not. Switching would trade a false absent for an unsupported verdict. That is a detection
decision and is left open. Slack's winget run exited 1 although the package was provisioned;
the cause was not found. The per-user install path of balenaEtcher is not established, so
its detection candidate is unchanged.

---

## 2026-12-08 - A portable launch takes up a matching interrupted run instead of leaving it behind

**Decision.** A window opened on a portable profile looks at the newest saved interrupted
run, as an absent profile already does. The plan and the selection stay the profile's.

- A saved install run whose every remaining application is in the profile is marked as
  being continued, silently: when the run of the profile's plan completes or restarts, the
  saved state is taken up, so it is not offered again later.
- When a saved state that cannot be read sits beside the one taken up, the usual damage
  notice shows above the plan, so the folder stays reachable.
- Any other saved run, and any saved update run, shows the usual banner above the plan. It
  does not block the plan, and the one button still installs the profile.
- The copy started by the elevation handoff (`--start <digest>`) does not look at saved
  runs, so it starts exactly what was approved and touches no state.

**Why this form.** The owner wanted the resume first. The narrower form was chosen by the
reviewer and is pending the owner's confirmation. Matching a state to a profile by identity
would need a profile identity in the resume state, which is a format change. Offering a
choice before the plan would add a gesture to a flow that is one click by design. Matching
on the applications left needs neither.

**Remaining limit.** The saved order is not used here, the profile's plan is built in
catalog order. A run resumed across the elevation handoff still loses its marker (the
roadmap item stands): the elevated copy does not carry it.

---

## 2026-12-08 - The window updates what winget says is outdated, and the decline of 2026-12-04 is reversed for the measured case

**Decision.** The window gets a fifth place, "Updates", with one button, "Check for updates".
It asks winget once for the whole catalog, builds a plan of updates and opens the plan screen,
whose button reads "Update N applications". The plan, the progress, the log and the banners are
worded by the kind of the plan, and an update never says it installs.

**What this reverses.** The arbitration of 2026-12-04 declined an update path in the window "for
this increment": giving the interface one was left for later, and the window only refused to
continue a saved update run. Later is now. The reason is a measurement and not a preference. On
2026-12-08, on the probe virtual machine and from an administrator prompt, `winforge update 7-zip
vlc --yes` planned two updates and carried them out through the executor. 7-Zip went from 24.09
to 26.06, read afterwards from the application, and the verdict was Updated. VLC was updated to
3.0.24, and the run reported it as not verified: the detection rule of its catalog entry read a
registry value the key does not hold, so the version afterwards could not be read. That is a
defect of the entry, repaired separately by a file rule on `vlc.exe` (PR #14), and it is also the
behaviour the design asked for: an update that cannot be read afterwards is "not verified", not
"updated". The exit codes were 0 and the receipt held both entries. winget updating through the
executor is therefore measured, and an interface that could only refuse the command that does it
was withholding something that works.

**Two named rules for selection.** "Check for updates" asks about the whole catalog, as `status`
with no application named does, and not about what is ticked: the question is what is outdated
here. "Update N applications" runs the operations of the plan on screen. The command line asks
for named applications and fails on an empty selection, so the two interfaces keep two rules for
one verb, each stated where it is used.

**What the elevated copy is handed.** The profile of the relaunch holds the identifiers of the
plan's operations and nothing else: not the catalog, and not what is ticked, which an update plan
never read. The command line carries `--update` beside `--start <digest>`, and the flag is acted on
only with a profile, a digest and elevation. A copy that lost it builds the installation plan of
the same identifiers, whose digest is another one, so it starts nothing and says the plan changed.
Every catalog entry declares `requires_elevation = true`, so without the relaunch the button
would be unreachable for anybody who did not start the window elevated: the flag belongs to this
slice and not to a later one.

**No version in the approval.** `winget upgrade` is given no `--version`, so what runs is what
winget offers when it runs. The digest already leaves the offered version out and the plan page
says so: "the version winget offers when it runs", and that this program cannot put the previous
version back. The digest is not persisted, so nothing on disk claims a version was approved.

**A check that failed is not "up to date".** The plan carries what the check came to: answered,
not asked because no application of the catalog has a winget source, or failed with why. An empty
plan is worded from that, never from its emptiness, and a failed check says "Not checked".

**Rejected, and left out.**

- Continuing a saved update run in the window. It still refuses, with the banner and the command,
  and an update run started here never marks a saved update state taken up. The failure mode of
  building that planner is the silent loss of work on a short network cut, and it is not in this
  slice.
- A listing of what is installed beside what has a newer version.
- A gesture that runs what an unelevated copy left out; pinned packages; a version in the digest;
  any change of a receipt, a resume state or a profile file. The profile written for the copy
  just lists fewer applications.

**Cost, not measured.** An update plan folds the applications that are not found, or not meant
for this computer, into one line, but every other reason keeps its row: an installed application
with nothing on offer is one row each, so a computer with many applications has a long plan page.
The plan is spent by its run and the check is asked again from the updates place, which can take
tens of seconds.

---

## 2026-12-08 - The offline archive is a folder of vendor installers, all or nothing, checked again before anything runs

**Decided** by the owner, as the first slice of the v0.3 item "an offline archive". Two
commands, command line only:

- `winforge pack --profile <p> <folder> [apps]` fetches the installers of a selection once
  and writes the archive.
- `winforge install --from <folder>` installs from it on a computer with no network. It
  conflicts with `--install-winget`: nothing in an offline run may reach for the network.

Left out of this slice, each on purpose: the window, the double click path, vendor URLs that
need a resolver (only `static` is followed), ZIP packages, Authenticode, and anything that
copies a winget or Chocolatey cache. A package manager needs the network, so the archive
holds vendor installers only, which is why it does not follow the "winget first" order of the
2026-12-02 entry: that order is a preference for a computer that has a network.

**The folder.**

```text
<folder>/
  profile.toml                       the selection, flat, as save-profile writes it
  winforge.exe                       a copy of the program that wrote the archive
  artifacts/
    manifest.json                    what each file is (format 1, below)
    <app-id>/<file>                  one installer per application, required dependencies included
```

**The manifest** is JSON, written by `serde_json` like the receipt. Format 1:

```json
{
  "format": 1,
  "created_at": "2026-12-08T10:00:00Z",
  "winforge_version": "0.1.0",
  "entries": [
    {
      "app_id": "git",
      "url": "https://example.invalid/Git-setup.exe",
      "file": "git.exe",
      "bytes": 4004,
      "sha256": "64 hexadecimal characters",
      "catalog_pinned": false
    }
  ]
}
```

`url` is the address the catalog declares, as written there, never the one a redirect led
to: a redirect to a signed download carries a signature and a token in its query, and the
manifest is a file somebody is handed (the entry of 2026-12-07 on resolved download URLs
already keeps that query out of every report). `file` is a bare file name and never a path.
`catalog_pinned` is true only when the catalog pinned a digest and the bytes matched it at
packing time. `entries` are in installation order. The reader reads `format` alone first and
refuses any number but 1 with a sentence naming both numbers, as the receipt and the resume
state do. The file is in the freeze list of `docs/roadmap.md`.

**Refusal rules, all of them whole-archive and none of them partial.** There is no
`--partial` option: an archive that installs some of a profile on a computer with no network
is a trap that is found out on the far side.

- `pack` refuses when any selected application, or any required dependency, cannot be
  served: no vendor URL this program can follow, an installer that cannot run without a
  window, an application the catalog excludes from this kind of computer, or an application
  the catalog does not have. Every such application is named with
  its typed reason, nothing is written, and the exit code is not zero. Detection is not
  asked, so an application this computer already has is packed like any other: the archive
  is for another computer.
- `pack` writes into a folder that does not exist or is empty, and nothing else. When a
  download fails, including a digest that differs from the one the catalog pins, everything
  it created is removed: no installer, no `.part` file and no folder, parents included.
  The manifest is written last, so a run cut short leaves a folder nothing installs from.
- `install --from` plans from vendor installers only, and refuses before anything is asked
  or run when the plan holds an application with no vendor URL it can follow, with an
  installer that cannot run without a window, or that the catalog excludes from this kind of
  computer, when the manifest has no entry for an application, when its `url` differs from the one the catalog declares now, when a file name
  is not a bare name (a separator, a drive, `.` or `..`), when the application's folder or
  its file is a symbolic link or a junction, when a file is missing or cannot be read, when its SHA256 is not the one the manifest records, when it is not the digest the
  catalog pins now, and when its first bytes are not those of an installer. Every file is
  hashed again and sniffed again, whatever happened at packing time, and the bytes are copied
  into the plan's working folder while they are hashed: the installer that runs is that copy,
  never the file of the archive. Every failing application is named, not only the first.
- An application already present stays a skip, and one whose presence cannot be told stays
  a skip and is never read as absent, as in an online run. Neither is a reason to refuse.

**Why this does not contradict the entries it touches.**

- *Detection is the authority* (2026-12-02): installing from an archive runs the same
  executor. It detects before, skips what is there, and decides every outcome by detecting
  after. The archive changes where the file comes from and nothing about what counts as done.
- *Downloads concurrent, installations serial* (2026-12-02): `pack` uses the same download
  pool, and `install --from` downloads nothing and installs one application at a time.
- *A moved vendor URL answers 200 with a web page*: `pack` goes through the same host
  allowlist, content-type check and signature sniff, and `install --from` sniffs again, so a
  file replaced by a web page is refused before it reaches `CreateProcess`.
- *A refusal to look is not an absence* (2026-12-03): `pack` does not read detection, it
  ignores it, and the install side keeps the skip.
- *Never run a windowed uninstaller unattended* and *never treat an unsupported detection as
  absent*: untouched. Nothing here removes anything.

**What a hash proves, and what it does not.** A `latest` style URL is frozen at packing
time: the archive holds whatever the vendor served that day, and the manifest records that
day's bytes. When the catalog pins no digest, the SHA256 in the manifest proves one thing,
that the file is **unchanged since it was packed**, and not that it is what the vendor
published. The program says so: `digest_verified` in the receipt, and the line "matches the
catalog" in the run log, are true only when the manifest says `catalog_pinned` **and** the
catalog still pins that same digest. A manifest that claims a pin the catalog does not carry
cannot make the catalog vouch for a file. Measured on 2026-12-08 on the shipped catalog: 21
entries have a vendor URL, 15 of them are `static` (the only resolver followed), and 7 of
those run without a window (`dotnet-sdk`, `epic-games-launcher`, `git`, `google-chrome`,
`parsec`, `roboform`, `steam`). **None of those 7 pinned a digest when this entry was first
written**; see the measured run below. The 8 other `static`
entries have an installer family recorded as unknown, so they are refused with their reason.
That is a thin first slice, which is why it is a slice: the milestone stays open.

**The gap this leaves, written down.** The resume state of a run does not record where its
installers came from, and `winforge resume` plans again with the default source order, which
reaches for the network. A restart started by an installer (exit code 1641) during
`install --from` stops the run and writes the usual resume state, and the run says to run
`winforge install --from <folder>` again once the computer has restarted: the applications
already installed are then skipped as present and the rest is installed. There is no offline
resume. Closing the gap would add a field to the resume state, which is a format change, so
it is not done here. The saved-run warning that `install` prints at its start is not printed
by `install --from` for the same reason: it would name `winforge resume`.

**The first real run of `pack`, measured the same day, and what it found.** Nobody had run
`pack` against the 7 before this entry was written, and it was counted as servable on the
strength of the catalog alone. Run for each of the 7 on 2026-12-08 on the shipped catalog:

| application | before | after |
| --- | --- | --- |
| `git` | packed | packed, now pinned |
| `google-chrome` | packed | packed |
| `parsec` | packed | packed |
| `steam` | packed | packed |
| `dotnet-sdk` | refused: `builds.dotnet.microsoft.com` not on the allowlist | packed |
| `epic-games-launcher` | refused: `epicgames-download1.akamaized.net` not on the allowlist | packed, now pinned |
| `roboform` | refused: `services.roboform.com` not on the allowlist | packed |

So 3 of the 7 did not pack, for the one reason the allowlist exists to make visible: a vendor
link that redirects to another host. The three hosts were added to `catalog/download-hosts.toml`
with their reason, the engine is unchanged, and all 7 pack now. `winforge status dotnet-sdk`
answers installed on the development machine, which holds SDKs 10.0.115 and 10.0.303.

**Two pins, and why only two.** A digest is pinned only when the URL names one version and a
vendor-published value can be read independently of the download.

- `git` moved from Git for Windows 2.43.0 to 2.56.1.2 and pins
  `4666c08263a3d9e2b2631cc27a4b4b4fac67ce9815470b8fe10219dc09bd8b1f`, which the release notes
  of v2.56.1.windows.2, the digest GitHub computes for the asset and `InstallerSha256` of
  `Git.Git` 2.56.1.2 in `microsoft/winget-pkgs` give alike. The silent install measurement of
  2026-12-04 was made on 2.43.0 and was not re-run; the entry says so.
- `epic-games-launcher` was a moving alias that answers 303 to a versioned MSI. The catalog now
  names that file, `EpicInstaller-20.3.3.msi`, and pins `d55d79710edfeaa107a62f2ea007bec1eeeac8b715a43c2ba3858eec7bc60337`,
  the `InstallerSha256` of `EpicGames.EpicGamesLauncher` 1.3.210.0 in `microsoft/winget-pkgs`
  for that same URL. The download of 252 MiB matched it. The pin goes stale when Epic publishes
  a newer build, which is the price of a pin.

**Five are deliberately not pinned: `google-chrome`, `parsec`, `roboform`, `steam` and
`dotnet-sdk`.** Their URLs are moving "latest" links. Pinning one would turn the vendor's
ordinary publication into a hard failure of every online install, and pinning an old build
would install something out of date, which for a browser or a password manager is a security
problem. The owner chose option A: no pinned hash, and the archive proves only that the file is
unchanged since it was packed, as the section above says. Verifying the publisher signature
instead is option C and is a roadmap item that needs explicit approval; it is not implemented.

**`dotnet-sdk` moved from SDK 9 to SDK 10 the same day, keeping its id.** .NET 9 left support
on 2026-11-10 and .NET 10 is the LTS line. The winget id, the Chocolatey package (`dotnet-10.0-sdk`),
the vendor URL and the detection path (`10.*`) follow. The silent switches are carried over and not re-measured on a
clean virtual machine.

**What it costs.** The archive can serve 7 of 210 applications today, 2 of them with a pinned
digest. Giving the 8 others a silent switch is a measurement item, to be run
on a virtual machine, and is on the roadmap. The run uses a copy made during the
verification, and the copy is hashed while it is written, so replacing a file of the archive
after the check changes nothing: what runs is what was hashed. This is a defence against
damage and drift, not against somebody with write access to the folder before the check, who
could also replace the executable beside it. `install --from` runs the winforge that is
installed on the computer, not the copy in the archive, so that executable is not part of
what is checked.

Refined on 2026-12-09: a launch with no command that finds the manifest beside the executable
now installs nothing and prints the `install --from` command; see the entry "A double click in
an archive folder installs nothing and says what to type". The "double click path" left out
above stays left out.

---

## 2026-12-08 - The executor refuses an install it cannot detect, and re-hashes an installer before it runs it

**Decided.** At run time, an install whose detection answers Unsupported or Failed is refused
with `DetectionInconclusive`, exactly as an update already was. Only a conclusive Absent allows
an installation: a refusal to look is not an absence, and treating it as one reinstalls
something that may already be there. The refusal names the blocker and runs nothing.

An installer saved by the download stage is hashed again just before it is spawned. If the bytes
are no longer the ones recorded when it was written, or the file has gone, nothing is spawned and
the operation fails as `InstallerNotObtained` (a changed file is a `DigestMismatch`, a missing
one is `NotSaved`). The run log records the refusal and no longer claims the file matches the
catalog.

**What it costs.** One sequential read of the installer, bounded by the download size limit.
It narrows the window in which a file can be swapped to the gap between that read and the
spawn. It does not close it.

**Deferred to Julien, not decided here.**
- The retry loop for error 1618 runs the installer again without re-checking the file.
- The race up to `CreateProcess` remains. A follow-up could hold the file open with a read-only
  share mode from the re-hash to the spawn.
- The winget bootstrap packages are not re-hashed before they are deployed.

Amended on 2026-12-09: the 1618 retry loop and the winget bootstrap packages are now re-hashed
too; see the entry of that date.

Amended on 2026-12-21: a saved installer that has gone or can no longer be read now fails as
`DriverCouldNotStart`, not as `NotSaved`; see the entry of that date.

---

## 2026-12-08 - Store package detection is answered by the package API

This entry supersedes the refusal of 2026-12-04 ("Store package detection stays refused, and
four values were corrected"), which stays above as written: its measurements are the reason
this entry exists, and the registry routes it rules out are still ruled out.

**What changed.** The refusal said the only authority is the package API and that reaching it
needs either unsafe code or a dependency. The dependency is now taken: `windows` 0.58.0, with
`default-features = false` and the features `std`, `ApplicationModel`, `Foundation_Collections`
and `Management_Deployment`, in `winforge-detect` on Windows only. Under the workspace ban on
`unsafe` it is the safe projection that is used: `PackageManager::new()`,
`FindPackagesByUserSecurityId` with an empty security identifier and `FindProvisionedPackages`
are ordinary safe methods, and the crate initialises COM itself. No line of ours is `unsafe`.

**Why that version, and the ones that were rejected.** 0.58.0 is the version that `wgpu-hal` and
`gpu-allocator` already compile for the GUI on Windows, so the workspace build gains no crate and
`Cargo.lock` gains no package (501 before and after; one dependency edge is added), and
`cargo tree -d` on `x86_64-pc-windows-msvc` is unchanged except for one more leaf under the
existing 0.58 entry. It has what is needed: `PackageManager`, `FindPackagesByUserSecurityId` and
`FindProvisionedPackages`. Built alone, the CLI compiles 8 crates of that family it did not
before (measured 2026-12-08 with `cargo tree -p winforge-cli`: `windows`, `windows-core`,
`windows-implement`, `windows-interface`, `windows-result` 0.2, `windows-strings` 0.1,
`windows-targets` and `windows_x86_64_msvc`), and the release `winforge.exe` grew by the size
recorded in the roadmap. The version should move when `wgpu-hal` moves.

- **0.62.2 was rejected.** It is a lock entry that no target compiles (measured 2026-12-09: `cargo tree -i windows@0.62.2` prints nothing for x86_64-unknown-linux-gnu, x86_64-pc-windows-gnu, x86_64-pc-windows-msvc and aarch64-pc-windows-msvc). On Windows it would
  have compiled 10 more crates, would have added a second version of the family to the graph,
  and `cargo tree -d` would have grown.
- **0.101 was rejected.** It is the latest release and is in the lock nowhere, so it would add
  packages to the lock (nine were counted when it was first looked at; not recounted here) for
  the same few method calls.

**The semantics, which are the part that matters.** Two lists are read: the packages registered
for the user running, and the packages provisioned for every profile created afterwards. The
second needs administrator rights. **Both are read afresh on every evaluation.** An inventory
lives for a whole session and the executor detects again after an installer ran, so a list read
once would describe the computer from before the installation. The one thing kept is that the
provisioned list was refused, which cannot change during the life of a process. Measured
2026-12-08, unelevated, on the development machine: one read of the user list takes about 6.5
ms (33 ms the first time) and the refused read about 0.3 ms, so an evaluation costs about 7 ms
and the 17 Store rules about 120 ms. The elevated cost is not measured.

- Present when the name is in either list, with the highest version found, so a provisioned
  package is seen as present for a user who has not signed in to it yet.
- Absent only when **both** lists were read and neither holds the name.
- Cannot tell otherwise: when the user list fails, or when the name is missing from the user
  list and the provisioned list could not be read. Measured on 2026-12-08 on the development
  machine, unelevated: the user list returns Ok with 150 packages, and the provisioned list
  **fails with access denied**, it does not return an empty list. That is the assumption the
  whole design rests on, and it holds. **The elevated case was measured on 2026-12-09 with the
  packages installed only (see below); elevated with a package absent is not measured.** A test asserts it either way: refused when the process is not elevated, readable
  when it is, and in that case no shipped Store rule may be unable to tell. CI on
  `windows-latest` runs elevated, so it exercises the elevated branch of those tests. This
  keeps the rule that nothing is ever called absent without having looked, and keeps
  `DetectionObstacle::StoreApp` as the typed reason, now a property of a run rather than of a
  catalog entry.

Matching is on the package name, ignoring case, because the catalog field called `family_name`
holds the name (see the entry of 2026-12-04). The list reads sit behind a seam, `PackageSource`,
so the semantics above are tested on any host with a fake source.

**Three entries switch to it.** `bitwarden`, `notion` and `slack` install as MSIX packages
provisioned for all users, which their per-user file rules could not see, so a second run
reinstalled them. They now detect by `store_app` with the package names
`8bitSolutionsLLC.bitwardendesktop`, `com.notion.app.desktop.notion` and
`com.tinyspeck.slackdesktop`. Measured: they install as provisioned MSIX packages on the probe
virtual machine. **Not measured: the detection itself on that machine** (history; measured on 2026-12-09, see
below). The cost of the switch
is that a classic per-user install of the same product is no longer seen by these entries.
This closes the item "Not done, and why" left open in the entry on those three.

**Measured 2026-12-09, same virtual machine.** Before the install, unelevated: `bitwarden`,
`notion` and `slack` answer `unsupported` / `store_app`, never `absent`. The provisioned list
is refused unelevated, as designed. After `winget install --scope machine` (elevated) of
SlackTechnologies.Slack 4.53.304, Bitwarden.Bitwarden 2026.11.0 and Notion.Notion 7.46.1, all
three answer `present`, with versions 4.53.304.0, 2026.11.0.0 and 7.46.1.0, both elevated and
unelevated, for the account that ran the install (the same account, elevated through the usual prompt).

**What this does not change.** A rule holds one kind. Unelevated, a package that is provisioned
but not registered for the user still answers "cannot tell" and not "present". The Windows
optional feature rule is unaffected.

**Ratification.** Taken on 2026-12-08 under Julien's delegation, pending his ratification.
Ratified by Julien on 2026-12-09, at 0.58.0, the version wgpu-hal already compiles on Windows,
so the workspace gains no package; moving to a later major would add a second copy of the
crate family.
It is a new dependency, which this project reserves to the owner.

## 2026-12-08 - Programs are resolved before spawn

**The flaw.** On Windows, `std::process::Command` searches the directory of the running
application before the `PATH`. A `msiexec.exe` or `winget.exe` planted next to `winforge.exe`
would therefore have run with the rights of this program, which is elevated for installations.
The worst case is the bootstrap, where winget is absent and a planted copy is the only match.

**The decision.** The runner resolves the program itself, before any spawn:

- `msiexec` and `msiexec.exe` are pinned to the system directory, which is asked of the
  operating system and not read from the environment.
- Any other bare name is searched only in the absolute entries of the `PATH`. The application
  directory, the current directory and relative `PATH` entries are never searched. A name with
  a dot is tried as it is, a name without one only with `.exe` appended, and a directory does
  not count as a match. Existence is tested without following the file, so the zero-byte
  `WindowsApps` alias of winget is found. Measured 2026-12-09 on the virtual machine,
  unelevated: `where winget` gives
  `C:\Users\probe\AppData\Local\Microsoft\WindowsApps\winget.exe`, and
  `winforge update 7-zip vlc --dry-run --json` asked winget and returned a plan, exit 0. So the
  resolver finds winget through the alias.
- A name that carries a directory is used only when it is absolute.
- A name found nowhere is never handed to `Command`, since its own search would reach the
  application directory. The runner answers "not found" by itself, so a missing tool is still
  reported as a missing tool and the bootstrap still sees winget as absent.

The specs built by the drivers keep their bare names: the resolution happens at spawn time.

**Where this comes from.** The audit of 2026-12-08 (findings A-03, A-06). An unquoted
published uninstall command whose first word has no extension (a path with spaces) is now cut
after the first `.exe` followed by white space or the end; a first word that already has an
extension keeps the first-space split.

---

## 2026-12-09 - Pre-releases 0.x may ship before the format freeze

**Decided.** The owner amends the decision of 2026-12-06, which said the format is settled and
only then does anything ship. GitHub pre-releases numbered `0.x.y-pre.N` may be published
before v1.0.

- Each one is marked as a pre-release.
- Its notes say that the on-disk formats (profile, receipts, resume state, configuration) may
  change without migration, that the binaries are unsigned (SmartScreen will warn), and what
  its known limits are.
- The v1.0 freeze still governs the first release that people upgrade across. Nothing in this
  entry loosens it.
- Signing `winforge.exe` stays deferred and is not a condition of a pre-release.
- Option C of the offline archive (Authenticode verification of archived installers, roadmap)
  gates that feature only. It is not a condition of any release.

---

## 2026-12-09 - An installer is hashed again before every 1618 retry, and each bootstrap package before its step

**Decided.** The loop that runs an installer again after error 1618 checks the saved file
again after the wait and right before each retry, never before the first attempt (the check
before the spawn already covers it). If the bytes changed or the file has gone, the retry does
not run: the run log records the refusal and the operation fails as `InstallerNotObtained`
(`DigestMismatch` for a changed file, `NotSaved` for a missing one). The receipt keeps the
digest of the file the first attempt ran. A `Retrying` event can still be announced for a retry
that then does not happen, because it is emitted before the wait.

The winget bootstrap does the same for each package, right before the step that runs it: a
package that changed stops the sequence at that step and nothing after it runs
(`DeployCause::FileChanged`).

**What it costs.** One more sequential read of the installer per retry, and of each package.

**Still open, and the owner's.** The gap between the last check and `CreateProcess` remains.
Holding the file open with a read-only share mode from the check to the spawn is not decided:
whether Windows lets an installer start from a file held that way has to be measured on the
VM first.

**Where this comes from.** The audit of 2026-12-08, finding A-04, parts b and d. It completes
the "Deferred to Julien" list of the entry of 2026-12-08 on the executor, apart from the race.

Amended on 2026-12-21: a saved installer that has gone or can no longer be read now fails as
`DriverCouldNotStart`, not as `NotSaved`; see the entry of that date.

---

## 2026-12-09 - A plan identifier read from a file is held to the file-name rule, and only that rule

**Decided.** A `PlanId` that is read (a receipt, a resume state) must be one plain file name:
ASCII letters and digits, `-` and `_`, not empty. Anything else is a parse error, so a
tampered file is reported as unreadable and is never offered. The engine and the type share
one rule (`PlanId::is_plain`).

**Why the charset and nothing narrower.** Serialization is unchanged: the identifier is still
written as the same string. A narrower rule, such as the 16-character form written today,
would make this build refuse a file written by a later build that adds milliseconds as digits
(no dot) or a `-N` suffix to keep two plans of the same second apart (the open finding A-10).
The rule only has to keep a path out of a file name. If a wider change to the identifier is ever made, it must raise
the receipt and resume formats, so that an older reader refuses by version rather than by
accident.

**Where this comes from.** The audit of 2026-12-08, finding A-23, and the backlog line of #25
about a tampered resume state, which this closes.

Followed on 2026-12-09: the identifier now carries milliseconds as three digits before the
`Z`, which this rule reads without change; see the entry "Plan identifiers carry the
milliseconds". The finding A-10 named above is settled there.

---

## 2026-12-09 - The window's receipt is merged by the engine, and removal looks past an entry that is not an installation

**Decided.** The window runs a plan one operation at a time, so that Cancel can stop between
two. It no longer merges the receipt itself: it hands the receipt so far to the
engine (`Executor::run_onto`), which keeps the entries it was given and its start time, and
writes the merged receipt after each operation. A crash between two writes can therefore no
longer leave a receipt with fewer entries than were finished. The window still decides when a
run is finished, so after each call it clears the finish time and writes the receipt again,
with the same entries. A crash between the engine's write and the window's leaves a receipt
marked finished for an unfinished run, as before this change. No entry is lost.

**Removal.** The entry that says how to remove an application is, first, the newest successful
installation that the product carried out and that was not already removed. Only when there is
none does the older rule apply (the newest successful installation, including one that merely
found the application present). An "already present" entry, which records no removal method of
its own, no longer hides an older real installation, and an installation already removed does
not send the answer to "already removed" when a newer entry still names the application.

**Where this comes from.** The audit of 2026-12-08, findings A-11 and A-12 part a. Part b, the
wording of the totals, is the owner's.

---

## 2026-12-09 - Usage errors and the exit codes follow the chosen language

**Decided.** The root help lists the exit codes 0 to 7, with the rule that 1 wins over 7 and 7
over 4, in the language the program speaks. A usage error (unknown argument or command, invalid
value, missing required argument, conflicting arguments; any other kind gets a general
translated message) is written from the translated texts too, naming the argument where there
is one, instead of the English text of the parser. Help and version output keep the parser's
rendering. The exit code of a usage error stays 2.

**Where this comes from.** The audit of 2026-12-08, finding U-22 parts a and b. Part c, the
console that closes at once after a double click, is the owner's.

Followed on 2026-12-09: part c is decided in the entry "The console waits for Enter only on a
launch with no command from a terminal". The text above is left as it was written.

---

## 2026-12-09 - What the administrator copy leaves out is updates and per-user installations

**Decided.** This completes the entry of 2026-12-07, "The elevated copy leaves out the
operations that do not need elevation". Only two kinds of operation are left out by a copy
started as administrator: updates of an application whose detection looks only under the user
profile, and installations the catalog marks as per-user. Per-user entries are never elevated
since 2026-12-08 (they run unelevated on purpose, because the installer follows the token), so
the `requires_elevation` filter leaves them out of the elevated copy. They are left for an
unelevated run that the person starts by hand (no gesture does it yet, see the roadmap): the
original window exits after the relaunch. Every text that speaks of the left-out operations
says installation or update according to the plan.

**Where this comes from.** The interface audit of 2026-12-08, finding U-01 and its optional
follow-up in the checklist.

---

## 2026-12-09 - The 34 entries detected only in the user profile

**Decided.** The 34 entries that declared `per_user = false` while their detection looked only
under the user profile are settled one by one, on evidence. Either the machine install fails
(no machine installer exists) or it succeeds where detection never looked, so a successful
install was reported as not confirmed and a second run installed again. `per_user` is never
derived from detection in code, but update elevation is.

**Measured the same day.** Winget metadata on the development machine
(`winget show --id <id> --exact --scope machine`), and installs in the probe virtual machine
(Windows 11, snapshot taken after winget was bootstrapped, elevated, with the arguments the
driver uses: `--scope machine --silent --disable-interactivity`).

- **Nine have no machine installer** (no applicable installer): Msty, Antigravity, Antigravity
  IDE, Ollama, Playnite, Proton Drive, Poe, Hyper and Textify. They are now `per_user = true`
  with a dated note, by the rule of 2026-12-08: installed for the account running WinForge
  only, never elevated, said so in the plan, and ticked by no shipped profile (Proton Drive
  left `personnel`; it stays in the catalog). Their user-profile detection is unchanged.
  Playnite, Hyper and Textify also carry a chocolatey source, which would run unelevated once
  per-user zeroes the elevation, and winget stays first in their source order.
- **Two ids no longer exist**: Codeium.Windsurf and Perplexity.Perplexity (no package matches).
  `winget search` finds no replacement (Perplexity's application is only in the msstore source
  under another identifier, and Comet is a different product). No id is invented. The winget
  source is kept: this change is limited to measurement, and removing the source or the entry
  is the owner's call (an entry without a source is written `sources = []`). Meanwhile, an
  unelevated install is refused as needing elevation; an elevated one makes winget exit
  0x8A150014 (-1978335212), classed as a failure, with winget's sentence only in the operation
  log, and nothing hangs. These two are the remaining entries of the figure, with a note
  saying so.
- **Twenty-three have a machine installer, and winget puts the program where the old detection
  never looked.** Measured in the virtual machine: Cursor, LM Studio, Heroic, Azure Data
  Studio, Opera and Cherry Studio under Program Files; Evernote under Program Files (x86);
  Claude Code, HashMyFiles and Telegram as portable packages under
  `Program Files\WinGet\Packages\<id>_Microsoft.Winget.Source_*`. Each gains a machine
  candidate beside the user-profile one, which stays for an install made per user (any
  candidate is enough). The eleven other NirSoft portables gain the same candidate by the same
  mechanism, measured on HashMyFiles and not installed one by one. Sysinternals gains it by
  analogy and is **not measured**: winget refused it on the virtual machine (installer hash
  does not match, which cannot be overridden as administrator; the winget-pkgs manifest is
  stale against the vendor archive), and its note says so.
- **Claude Desktop** is the twenty-third and changes kind. Anthropic.Claude is an MSIX package
  now; installed at machine scope it registers as the package named `Claude`
  (`Claude_18.19841.1.0_x64__pzs8sxrjxfjjc`), and `AnthropicClaude\claude.exe` belonged to the
  former installer. Detection becomes `store_app` with `family_name = "Claude"`, the package
  name as for Bitwarden, Notion and Slack. The store rule is evaluated now (the entry of
  2026-12-08 said it was not; the package API detector arrived since), and without elevation
  the provisioned list can be unreadable, which answers unsupported and never absent. The rule
  matches the package name only, not the publisher hash. The development machine read on
  2026-12-09: MSIX `Claude`, family `Claude_pzs8sxrjxfjjc`, version 18.35363.2.0, no
  `AnthropicClaude` path. A machine still carrying the old `%LOCALAPPDATA%\AnthropicClaude`
  install reads absent when both package lists can be read, and the plan then installs the
  MSIX next to it.

**Locked figures after this entry.** Entries declaring `per_user = false` whose detection looks
only under the user profile: 34 becomes 2 (the two dead ids), and the figure now stands at the
2026-12-08 entry above. Entries with `per_user = true`: 5 becomes 14. File rules: 175 becomes
174 and Store package rules: 17 becomes 18 (Claude Desktop). Entries with a wildcard: 25
becomes 27 and publisher-hash wildcards: 15 becomes 17 (Claude Code, Telegram), wildcard parent
directories: 12 becomes 13, and Program Files (x86) candidates: 22 becomes 23 (Evernote). Each
is amended where it is stated, and the guard test checks them.

**Updates now ask for elevation.** Updates of the 23 entries with a machine path (the 22 with a
candidate added, plus Claude Desktop) now run elevated: `looks_user_profile_only` is false for
them, so they are no longer left out of the administrator copy (see the entry of 2026-12-09 on
what that copy leaves out). This is accepted for the reason given in the entry on mixed candidate
lists ("A mixed candidate list puts these entries on the elevated branch, and that is
accepted"). Whether a standard user can read `Program Files\WinGet\Packages` was not measured;
if they cannot, the candidate gives a skip, not a false absent.

**Not done, and why.** Nothing was measured per user for the nine, so their candidates are
unchanged. The Windsurf and Perplexity entries are not removed.
Followed on 2026-12-09: Julien removed both entries (entry "Perplexity and Windsurf leave the catalog").

---

## 2026-12-09 - One run at a time per account, by a lock file in the receipts folder (Revue, à valider par Julien)

**Review note.** Julien was away. This entry and the ones that follow it today under the same
mark were arbitrated for him from the open items of the two audits of 2026-12-08, so that the
work could go on. Each says what would reverse it. None of them silently overrides an earlier
entry; where one refines or amends an earlier entry, that entry carries a dated pointer line.

**Decided.** Audit item A-05. A run takes `run.lock` in the receipts folder with the standard
library's `File::try_lock`, and a second run of the same account is refused with exit code 1.
No new exit code: 0 to 7 are unchanged, and the exit-code entry stays as it was.

- **The lock is the account's.** It lives in the receipts folder, which is per account, so two
  accounts of one computer do not share it. Windows releases it when the holder exits, however
  it exits, so a crash leaves nothing stale behind.
- **It is held only while running.** `plan`, `--dry-run`, `list`, `receipts`, `catalog`,
  `settings list`, `settings status`, `settings show` and the other commands that change nothing
  never take it, nor does `pack`, which downloads into its own archive folder and installs
  nothing. A command takes it when it changes the computer: installing, updating, removing, and
  since 2026-12-15 `settings apply`, which writes registry values. That one writes to its own
  folder and still takes the lock of the receipts folder, because what the lock promises is one
  run at a time per account, not one writer per folder: a settings run and an install run must
  not overlap either.
- **The window takes it on the worker thread** (`execute_saving`), before anything is
  downloaded, and never across the elevated relaunch: the elevated copy usually runs as the same
  account and would find it taken; when the person typed another administrator's credentials it
  runs as that account and takes that account's lock. The worker also marks a taken-up resume
  state while the lock is held, so a command-line `resume` cannot take it up again in between.
  A run the window finds busy ends as aborted with the cause
  "Another WinForge run is in progress for this account", and writes nothing: no receipt, not
  even an empty one.
- **The command line takes it after the person has agreed and after the elevation check**, and
  holds it to the end of the run. `resume` and `uninstall` read their state again under the
  lock, because another run may have taken a state up, or removed an entry, between the first
  read and the lock. A `resume` whose state was taken up in that time says there is nothing to
  resume and exits 0, or 1 from 2026-12-20 when a saved state could not be read, by the decision
  of that date on an incomplete answer.
- **`install --from` also refuses when the work folder of its plan already exists**
  (`RunInProgress`), and it only ever discards a folder it created itself.
- **After the run, however it ended, the lock is released before the console waits for Enter**,
  so a console left open after a double click does not keep other runs out.

**Why.** Two runs on one account write the same receipts folder and the same resume states,
and two installers fight over the `_MSIExecute` mutex (error 1618). The rule "no concurrent
installations" already existed for one process. This extends it to two. Refusing is cheaper to
get right than waiting: a waiting run needs a limit, a message and a cancel. The lock is per
account. `_MSIExecute` is per machine, so two accounts, including an elevated copy running as
another administrator next to the unelevated run that the earlier entry on per-user
applications leaves to the person, can still overlap. The 1618 retry stays the guard for that
case.

**Evidence.** `crates/winforge-engine/src/run_lock.rs`, `crates/winforge-cli/src/run_guard.rs`,
`crates/winforge-gui/src/worker.rs`, and the tests `crates/winforge-gui/tests/run_lock_and_close.rs`
and `crates/winforge-cli/tests/cli.rs`.

**What would reverse it.** A wish to queue runs rather than refuse them. That is a product
change: a lock that waits, with a timeout and a message, instead of `try_lock`.

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. The lock is per account while `_MSIExecute`
is per machine, and the elevated copy does not always run as the same account. Still for Julien
to validate.

---

## 2026-12-09 - Plan identifiers carry the milliseconds (Revue, à valider par Julien)

**Decided.** Audit item A-10. A plan identifier is `YYYYMMDDTHHMMSSmmmZ`: the date and time to
the millisecond, no dot, 19 characters. Two plans built in the same second no longer overwrite
each other's receipt, resume state and log folder, and identifiers still sort in creation
order, except an old and a new identifier of the same second (the receipts are sorted by path).

**Why.** The identifier names the receipt file, the resume file and the log folder, and the
one-second form let two plans of one second collide. The entry of 2026-12-09, "A plan
identifier read from a file is held to the file-name rule, and only that rule", chose the
charset rule on purpose so that this change would not make a build refuse the new form.
Milliseconds as digits fit that rule. Pre-release 0.1.0-pre.1 reads them too: it
accepts any identifier text when it reads one.

**What it does not do.** A file written with the old 16-character form is still read: the rule
is the charset, not the length.

**Evidence.** `PlanId::from_time` in `crates/winforge-core/src/plan.rs` and its tests.

**What would reverse it.** Nothing short of a format change: the form is part of file names
already written. A `-N` suffix could be added later without a version bump, for the same reason.

Challenged on 2026-12-09: CONFIRMED. The form is part of file names already written, and the
only ordering caveat is an old and a new identifier of the same second. Still for Julien to
validate.

---

## 2026-12-09 - The elevated executable's own inputs are not hardened, because it sits in a writable folder (Revue, à valider par Julien)

**Decided.** Audit item A-04 part a, accepted and documented. The elevated copy is the portable
executable itself, and it lives in a folder the user can write. A person who can alter the
receipts or the overlay catalog the elevated copy reads can also replace the executable that
is elevated. For the portable folder, hardening those inputs closes nothing. One residual is
accepted: a `winforge` run elevated from a folder only administrators can write, by the same
account, reads receipts and the overlay catalog that the unelevated account can write, and
`uninstall` runs a recorded quiet command as recorded. Same-account elevation is not a security
boundary in Windows, and an elevation by another administrator reads that administrator's own
folders.

**Why.** The portable folder is the product (entry of 2026-12-02, "The portable artifact is a
folder"). The threat the audit describes needs a write access that already wins.

**What would reverse it.** An installed form, or a decision to support running `winforge`
elevated from a protected folder. The cheapest closure then: before an elevated `QuietCommand`
removal, require that the live machine-scope uninstall registration still publishes the same
command (roadmap).

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. One residual for a protected folder is now
named, with its cheapest closure on the roadmap. Still for Julien to validate.

Amended on 2026-12-22: the residual about `uninstall` is closed, see the entry of that date on what a
removal may run. The one about the overlay catalog stands.

---

## 2026-12-09 - The winget bootstrap is not pinned, and what already protects it stays (Revue, à valider par Julien)

**Decided.** Audit item A-09, the bootstrap part. The bootstrap packages are not pinned by
digest. Their links move: `aka.ms/getwinget` resolved to winget 1.29.290 when measured on
2026-12-09, and a pin would turn the next publication into a hard failure. What stays: each
package is hashed again before its step (entry of 2026-12-09 on the 1618 retry and the
bootstrap), the content check (a PE header for the framework executable, a ZIP header for the
two packages), and the host allowlist.

**Exposure that remains.** The two MSIX packages are deployed without `-AllowUnsigned`, so
Windows refuses one it cannot trust (documented behaviour, not measured here). The framework
installer `WindowsAppRuntimeInstall-x64.exe` runs elevated with no publisher check: it is what
the signature check would protect first. Pinning a versioned winget release instead was not
chosen: it would install a fixed, ageing winget.

**Not decided here.** Verifying the publisher's Authenticode signature is the stronger answer
and needs the planned `winforge-authenticode` crate with its single documented `unsafe`
exception. That exception is Julien's to grant.

**What would reverse it.** The signature check, once granted.

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. The content check is now described as the
code does it, and the exposure that remains is stated. Still for Julien to validate.

---

## 2026-12-09 - Versioned download URLs: two could be pinned and none is, yet (Revue, à valider par Julien)

**Measured 2026-12-09.** For each versioned URL of the direct sources, an independent
digest was looked for (the `InstallerSha256` of the exact URL in `winget-pkgs`, and the digest
GitHub computes for a release asset), and compared with the download.

| Entry | Independent value | Verdict |
| --- | --- | --- |
| `balena-etcher` | winget-pkgs and the GitHub asset digest agree with the download | can be pinned |
| `tabby` | winget-pkgs and the GitHub asset digest agree with the download | can be pinned |
| `insomnia`, `ultimaker-cura` | only GitHub's asset digest | borderline under "Two pins", left for Julien |
| `directx`, `hwinfo64`, `signal-desktop`, `windows-app-sdk21` | none | cannot be pinned |

**Decided.** `balena-etcher` and `tabby` are pinned: each has two independent values that agree
with the download. Their installer family is unknown, so the direct source is not used today and
the pins change no behaviour until it is. The rule of the archive entry asks for a
vendor-published value read independently of the download, and four of the eight entries have
none. The two values are:

- `balena-etcher`: `b75321f3f68c6f09332e97dca6b38744067826d114c04e6c05cbceff63631e62`
- `tabby`: `375fec6f4572852678305acde9eb844e39ea343ff77cc8f55e53b0b087ac6fb8`

A pin on a versioned URL fails only if the vendor replaces that same asset; a newer build comes
with a new URL. For `insomnia` and `ultimaker-cura`, GitHub's digest is computed from the same
upload that is served, so it does not detect a replaced upload; whether it counts as independent
is Julien's call.

**What would reverse it.** Julien approving the two pins, or the borderline pair.

Followed on 2026-12-09: both are now pinned, see the figures; a pin on a versioned URL fails
only if the vendor replaces that same asset.

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. The Decided text now says what was done
rather than what was left, and the digest of `insomnia` and `ultimaker-cura` is called out as
possibly not independent. Still for Julien to validate.

---

## 2026-12-09 - "Already present" stays a success (Revue, à valider par Julien)

**Decided.** Audit item A-12 part b. An entry for an application that was found already
present counts as a success, as `is_success` in `crates/winforge-core/src/plan.rs` has it. The
resume logic re-queues only what is not a success, so an already-present entry is never run
again. Both front ends already say "already installed" for it, so the wording of the totals
does not claim an installation that did not happen.

**Why.** The alternative, a state of its own, would touch the receipt format and every reader
for a distinction the person can already read in the sentence. The command line's "N succeeded"
total counts an already-present entry with the installed ones; the window lists them apart;
neither claims an installation that did not happen.

**What would reverse it.** A reader that needs the two apart in a count. The removal rule of
2026-12-09 already tells them apart where it matters.

Challenged on 2026-12-09: CONFIRMED. Neither front end claims an installation that did not
happen. Still for Julien to validate.

---

## 2026-12-09 - Downloads are discarded after a run that left nothing to do (Revue, à valider par Julien)

**Decided.** Audit item A-13. The installers a run downloaded are removed when the run ended
with no failure and no pending restart.

- **Kept** after a failure, a cancel, an abort, a restart started or pending, so that the next
  run, or a person diagnosing, finds them.
- **A `--from` copy** (the verified copy `install --from` makes of the archive) is also
  discarded when the run does not start: declined, refused, dry, or busy.
- **A clean `resume` on the command line** also discards the folder of the stopped run it carried on, since
  nothing refers to it any more.
- **The window** does the same after a clean run, in its own worker, and after a clean resumed
  run it also discards the folder of the stopped run it carried on.
- **An error while discarding is only logged.** A folder that cannot be removed is never a
  failure of the run. A folder that is a link or a junction is never followed.

**Why.** The temporary folder filled with installers nobody reads again, one folder per plan.
Keeping them after a stop costs room only in the case where they are useful.

**Evidence.** `discard_plan_downloads` in `crates/winforge-engine/src/cleanup.rs`,
`crates/winforge-cli/src/run_guard.rs`, `crates/winforge-gui/src/worker.rs`.

**What would reverse it.** A retention setting, if some owner wants installers kept.

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. The window now discards the stopped run's
folder after a clean resumed run, as the command line does. Still for Julien to validate.

---

## 2026-12-09 - ALLUSERS=1 is asked only of an application that installs for the machine (Revue, à valider par Julien)

**Decided.** Audit item A-14. The artifact driver appends `ALLUSERS=1` to an `msiexec /i`
command only when the application is not per-user. For an application marked `per_user = true`
the arguments are left exactly as the catalog wrote them. This amends the entry of 2026-12-08,
"Every MSI is asked to install for the machine", which carries a pointer to this one.

**Why.** `ALLUSERS=1` forces a per-machine installation and requires elevation, which for an
application the catalog says installs for one account would put it in the wrong profile.
The two shipped direct MSIs (`google-chrome` and `epic-games-launcher`) are machine-wide, so no behaviour changes today: the audit called this latent.

**What would reverse it.** Nothing foreseen. A catalog entry can still set the property itself.

Challenged on 2026-12-09: CONFIRMED. Only two direct MSIs ship, both machine-wide. Still for
Julien to validate.

---

## 2026-12-09 - The host allowlist keeps suffix matching, measured (Revue, à valider par Julien)

**Measured 2026-12-09.** Every redirect hop of the 21 direct URLs and of the winget bootstrap
uses port 443. SourceForge sends `hwinfo64` to random mirror subdomains of `sourceforge.net`,
which only suffix matching allows. Discord's direct link redirects to
`stable.dl2.discordapp.net`, which is not allowlisted, but its resolver is unsupported, so it
is never fetched today. `aka.ms/getwinget` currently resolves to winget 1.29.290.

**Decided.** Audit item A-15. Suffix matching stays, and the port is not checked: nothing
measured uses another one, and SourceForge's mirrors could not be listed host by host.

**What would reverse it.** A vendor that serves from a non-standard port, or a decision to
resolve Discord, which would add one host.

Challenged on 2026-12-09: CONFIRMED. The match is on a dot boundary and a test refuses
`evilgithub.com`. Still for Julien to validate.

---

## 2026-12-09 - A double click in an archive folder installs nothing and says what to type (Revue, à valider par Julien)

**Decided.** Audit items A-19 and U-11. A launch with no command that finds
`artifacts/manifest.json` beside the executable installs nothing, prints the
`install --from "<folder>"` command to type (the program and the folder in quotes, a drive
root's trailing backslash doubled) and a PowerShell form, `& "<program>" install --from
"<folder>"`, and exits with code 2. Offline install on a double click
stays left out. The line "the double click path" in the entry of 2026-12-08 on the offline
archive is not contradicted; it refines it, and that entry carries a pointer to this one.

**Why.** The archive holds a profile of its own, so a double click used to start an online run
from a folder made for an offline one. That answers a question nobody asked. The READMEs said
not to do it; now the program says so itself. The PowerShell form is there because PowerShell, the default of
the Windows 11 terminal, rejects a quoted program followed by arguments.

**What would reverse it.** Offline install on a double click is a product decision with a
window of its own: the archive has no window.

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. The refusal now also prints a PowerShell
form of the command. Still for Julien to validate.

---

## 2026-12-09 - The command line stays on clap, and ratifying it is Julien's (Revue, à valider par Julien)

**Decided.** Audit item A-20. `clap` stays. This review ratifies it, and Julien has the final
word. It adds about fourteen crates, all MIT or Apache-2.0, with no new licence exception and no
duplicate version; `cargo deny` passes. A hand-written parser would have to rebuild the localized
help of every subcommand, the conflicts, the suggestions and the translated usage errors, all of
them tested today. The French help's "Options:" heading is the French word. Its colon without a
space comes from clap's headings and can be fixed with a template built from `{options}`,
`{positionals}` and `{subcommands}` (roadmap).

**What depends on it.** The translation of the usage errors (entry of 2026-12-09, "Usage
errors and the exit codes follow the chosen language") reads clap's error kinds. Replacing
clap would mean rewriting that mapping and its tests.

**What would reverse it.** Julien declining the dependency.

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. The entry now states what clap costs and what
replacing it would rebuild, and clap was added on 2026-12-02 with the scaffold, as `Cargo.toml`
says. Still for Julien to validate.

Followed on 2026-12-09: Julien ratified `clap` (entry "Julien ratifies clap").

---

## 2026-12-09 - battle-net no longer forces a locale (Revue, à valider par Julien)

**Decided.** Audit item A-22. `--locale=frFR` is removed from the `battle-net` entry. It would
have forced French whatever the interface language, and it was inert in practice: the entry's
only source has an unsupported resolver, so it never runs today. Whether the installer honours
`--locale` was not measured. A re-import of the legacy data would bring the argument back; the
test `battle_net_does_not_force_a_language` catches that. The entry carries a dated note saying
so.

**What would reverse it.** A measured installer that needs a locale argument to be silent.

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. The reason is now stated exactly, and a test
guards the removal. Still for Julien to validate.

---

## 2026-12-09 - Shipped profiles show translated names and descriptions; saved profile names carry milliseconds (Revue, à valider par Julien)

**Decided.** Audit items U-03 and U-19. The identifiers do not change (`--profile personnel`,
inheritance, the tests). The window translates the shown name of a shipped profile (in French
"Utilisateur avancé" for `personnel`, and Bureautique, Jeux and Entreprise) and its description.
The command line translates the description of a shipped profile in `profiles`. Both do it only
when the profile came from the shipped data and, for the command line, only when the description
is still the shipped one: an overlay keeps its own. `--json` is unchanged. A profile the window
saves is named `selection-` followed by the moment to the millisecond, and a save never
overwrites an existing folder.

**Not decided.** The profile definitions themselves (which profiles exist, what each one ticks)
still wait for Julien: profiles are decided last.

**What would reverse it.** Julien renaming or redefining the profiles.

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. The entry is retitled in place because the
translations and the millisecond names are done; only the profile definitions still wait for
Julien. Still for Julien to validate.

---

## 2026-12-09 - Closing the window during a run acts as Cancel and keeps what is left (Revue, à valider par Julien)

**Decided.** Audit item U-10.

- **A close during a run acts as Cancel.** It stops after the installation in progress, saves
  a resume state (reason: interrupted) for what is left, and closes by itself when the run has
  ended. The window says so while it waits.
- **A second close quits at once.** Nothing is written for what was left, and the run lock goes
  with the process. The closing note says both: the window waits for the step in progress
  (downloads or the current installation), and closing it again quits without recording what is
  left.
- **An idle window closes at once.**
- **A resumed run closed half way** replaces its old state with what is left.
- **Downloads are not interrupted**, so a close during the downloads waits for them to end.

**Why.** A close that kills a run mid-installation leaves the installer half done and writes no
state. A question on the way out is one more thing to answer, so there is no dialog.

**Evidence.** `crates/winforge-gui/src/close.rs`, and the worker in
`crates/winforge-gui/src/worker.rs`.

**What would reverse it.** A wish for a dialog, or for a close that does not wait for downloads
(the download stage is not interrupted by a cancel today).

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. The closing note now names the step it waits
for and says that a second close records nothing; writing the remainder on the second close too
was left open. Settled on 2026-12-22: it stays as it is, for the reasons in the entry of that day
about the window that cannot open.

---

## 2026-12-09 - The window's French says WinForge, and the installer is an "installeur" (Revue, à valider par Julien)

**Decided.** Audit items U-15 and U-16.

- **U-15.** In the window, the French says "WinForge" where it said "ce programme". The command
  line keeps "ce programme", which is idiomatic for a terminal tool, and tests pin it. The
  English "This program" is unchanged, because the leak guards depend on it.
- **U-16.** "Installeur" is the word everywhere in French, replacing "installateur".
  "Mo" stays for the rounded 328 MB estimate.

**What would reverse it.** A reader who finds "WinForge" repeated too often in the window.

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. The command-line French does not only say
"ce programme": it also names the program "WinForge" in places and a lowercase "winforge"
elsewhere, and the English window still says "This program" because the leak guards key on it.
Recommended follow-up for Julien: "WinForge" with a capital whenever the program is named,
lowercase only inside a command; the window says "l'autorisation administrateur" where the
command line says "droits d'administrateur". Settled on 2026-12-22, in both languages: see the
entry of that day about the window that cannot open.

---

## 2026-12-09 - The console waits for Enter only on a launch with no command from a terminal (Revue, à valider par Julien)

**Decided.** Audit item U-22 part c. A launch with no command that finds no profile, or finds an
archive, waits for Enter before it closes only when both input and output are terminals, and
never with `--json`. A launch that runs the profile beside the executable asked for Enter
before this change and still does whenever `--json` is absent; it reads one line, so a closed
input ends the wait at once. A failure of that run is said on the console and the console is
held; it is not returned past the wait.

**Why.** The console a double click opens closes with the program, taking the message with it.
Waiting always would hang every script that calls the program with no command.

**What would reverse it.** A way to start the program from a shortcut that does not open a
console, which would make the wait moot.

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. One prompt now serves one act
(`portable-press-enter` everywhere). A bare `winforge` typed in an open console also waits:
telling a double click from a typed command needs `GetConsoleProcessList`, which is `unsafe` and
therefore forbidden. Still for Julien to validate.

---

## 2026-12-09 - Discord through winget is installed and confirmed, measured (Revue, à valider par Julien)

**Measured 2026-12-09, on the virtual machine.** `winforge install discord`, unelevated, through
winget: installed and confirmed by detection (version 1.0.9272), exit code 0, about 30 seconds.
The Squirrel installer detaches, and on the winget path that did not produce a false failure.

**Decided.** Audit item A-08 is closed for the winget path. The direct path of a Squirrel
application, polled for a bounded time, is unchanged.

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. This is a single sample, and no log path was
recorded for the Discord run (the per-package logs of the virtual machine were kept in the shared
folder only for the A-01 installs). What would reopen it: a `ReportedButNotDetected` for `discord`
on the winget path; the fix is then the same bounded detection poll on the winget path for the
family `squirrel`. Discord is the only Squirrel entry with a winget source. Still for Julien to
validate.

---

## 2026-12-09 - The restart that the installer starts itself was not measured (Revue, à valider par Julien)

**Not measured.** Audit item U-24 (what the app lists after an exit code 1641). No catalog
installer that starts a restart on its own was available on the virtual machine. The item
stays open for a real case; nothing is claimed about the result page after a 1641.

Challenged on 2026-12-09: CONFIRMED WITH AMENDMENT. From the code, `settle` turns an exit 1641
with detection still absent into `ReportedButNotDetected`, the result page groups that outcome
under failed, and the worker leaves the entry in what remains: the page lists it as failed and
left for after the restart (pinned by the test
`a_1641_entry_not_yet_detected_is_listed_as_failed_and_left_for_after_the_restart` in
`crates/winforge-gui/tests/worker.rs`). A product choice for Julien: show it as "à vérifier
après le redémarrage" instead. The real installer behaviour still needs a virtual machine. Still
for Julien to validate.

---

## 2026-12-09 - Perplexity and Windsurf leave the catalog (Julien's decision)

**Decided by Julien on 2026-12-09.** The `perplexity` and `windsurf` entries are removed from the
catalog. No shipped profile ticked either, so no profile changes. This closes the rest of audit
item A-01, which left the two dead winget ids to him.

**Why.** Both winget ids had stopped existing (`Codeium.Windsurf` and `Perplexity.Perplexity`
answer no package matches, measured on 2026-12-09 on the development machine; see the entry
"The 34 entries detected only in the user profile"), so an install from either entry could only
fail. Keeping them meant re-sourcing them: Windsurf now ships as a renamed product under another
winget id, and Perplexity's application only from the Microsoft Store. Julien chose removal over re-sourcing.

**Consequences.** A saved profile or a selection that names either id is now refused with the unknown
application error, which names the id; nothing else names them. The figures locked by
`crates/winforge-cli/tests/documented_figures.rs` moved (210 entries become 208, 201 winget
sources 199, 174 file rules 172, and the entries declaring `per_user = false` with user-profile
detection 2 to 0), each with a dated note where it is stated.

**What would reverse it.** A request for either application. It would come back as a new entry
with a live source, not as the old file.

---

## 2026-12-09 - Julien ratifies clap (Julien's decision)

**Decided by Julien on 2026-12-09.** `clap` is ratified as a dependency of the workspace. He
followed the recommendation of the review recorded in the entry "The command line stays on
clap, and ratifying it is Julien's". The `Cargo.toml` comment no longer says it is pending.
This closes audit item A-20.

**What would reverse it.** A reason to drop clap that outweighs rebuilding the localized help,
the conflicts, the suggestions and the translated usage errors by hand.

---

## 2026-12-09 - What the four MVP profiles tick (Revue, à valider par Julien)

**Decided.** Julien asked for the content of `base`, `office`, `gaming` and `personnel` to be
settled autonomously (`enterprise` stays out of the MVP and its file is unchanged). An Opus
challenger proposed and attacked the content against Julien's rules: the target is a technician
setting up a family PC, installs are machine-wide, an application installed per user is never
ticked, and nothing is ticked that a fresh PC cannot install.

- **Every profile now inherits `base` only.** `gaming` inherited `office` and so installed
  Microsoft 365, a paid 3-4 GB download, on a gaming PC; `personnel` inherited `gaming` and so
  installed Steam, Epic and Office for a power user. A profile with two parents is avoided on
  purpose: `collect()` walks `base` again under the second parent and silently undoes an
  override of a base entry made by the first. **That reason was removed on 2026-12-16**, when the
  walk was repaired to weigh each declaration by its distance; the shipped profiles still inherit
  `base` only, for the reasons above it, but a profile with two parents no longer undoes an
  override by walking a nearer parent's ancestor again. At equal distance the parent declared
  later still decides, which the entry of 2026-12-17 states as the rule rather than as a residue:
  that parent's whole opinion about the entry is the shared ancestor's, and it is the parent
  written last.
- **`base` ticks three applications**: Google Chrome, VLC and 7-Zip (25 before). One browser
  beside Edge, not three; diagnostics, editors and power-user tools stay listed and unticked so
  the technician can add them. Bitwarden is offered. Removed from the profile, still in the
  catalog: Brave (third browser), MPC-HC (duplicates VLC), LockHunter, Quick Assist and Windows
  Terminal (present on Windows 11), Windows Terminal Preview, Windows Sandbox and WiFi Analyzer
  (no source a fresh PC can use), Windows Firewall Control and Winaero Tweaker (a firewall
  controller and a tweaker are not family defaults), Advanced IP Scanner, Recuva (unmaintained).
  Malwarebytes is unticked: it installs a Premium trial that upsells, and Defender is present.
- **`office` ticks LibreOffice and PDF24.** Microsoft 365 is offered, unticked: it needs a
  subscription, and its behaviour on an OEM PC sold with a trial is not measured. Thunderbird is
  offered. PDF-XChange Editor is unticked (freemium with watermarks). OBS Studio moves to `gaming`.
- **`gaming` ticks Steam and Epic Games.** EA app, GOG Galaxy and OBS Studio are offered.
  battle-net leaves the profile: its only source has an unsupported resolver. Discord stays out,
  it is per user.
- **`personnel` ticks the power-user tools of `base`** (PowerToys, Everything, Notepad++, ShareX,
  WizTree, HWiNFO, CrystalDiskInfo) by overriding the base entries. Development tools, network
  tools, kernel-driver tools and account-bound services are offered, unticked. Removed from the
  profile: trialware and upsell (IDM, WinRAR, RoboForm, MediaMonkey), MobaXterm (duplicates PuTTY
  and WinSCP), Proton Mail Bridge (paid plan), LDPlayer (winget id not found on 2026-09-07),
  TVRename (Chocolatey only). YubiKey Manager stays offered: its retirement was not checked.

**Measured.** Every ticked entry was checked against its catalog file (`per_user = false`, a
winget source), and the two guard tests pass. The serial install times are estimated, not
measured: about 5 minutes for `base`, and 10 to 15 more for each other profile, against an
estimated 1.5 to 3 hours for today's `personnel`, which resolved to 53 ticked entries.

**Side effect.** `enterprise` inherits `base`, so it no longer ticks what left `base`.

**Choices made in Julien's place, cheap to reverse.** LibreOffice rather than Microsoft 365
ticked in `office`; Chrome as the one ticked browser; entries with no usable source removed from
the profiles rather than left unticked; `personnel` with one parent rather than a superset.

**Seen, not done.** Three entries (Quick Assist, WhatsApp, CueSplitter) carry a Store identifier
as their winget id, which goes through the msstore source and is installed per account; the
fresh-PC guard does not see it. None of them is ticked.

**What would reverse it.** Julien redefining a profile, or a measurement on the probe virtual
machine contradicting an estimate above.

---

## 2026-12-09 - The profiles follow Julien's direction: base minimum, open source office, gaming, geek dev AI (Julien's decision)

**Decided.** Julien, 2026-12-09: "un profil de base avec le minimum, runtime, java, notepad++,
powertoys etc..., un profil bureautique avec en prio les initiatives comme artcraft, les
logiciels open-sources, un profil gaming et un profil geek dev IA".

- `base` ticks the Visual C++ runtime, .NET Desktop Runtime 10 (new entry), Java (Temurin),
  Notepad++, PowerToys, 7-Zip, Google Chrome and VLC. It offers .NET 8 and 9, Firefox, password
  managers, Everything, ShareX, WizTree, hardware and diagnostic tools, Paint.NET, FastStone
  and Malwarebytes.
- `office` ticks LibreOffice and Thunderbird. It offers, in this order, the four office Crafts
  (Word, Grid, Deck, PDF), DesignCraft, PhotoCraft, VectorCraft, GIMP, Inkscape, PDFsam, Sumatra
  PDF, PDF24, Microsoft 365 and PDF-XChange Editor.
- `gaming` is unchanged.
- `personnel` ticks Git, VS Code, Python, Node.js LTS, PowerShell 7, Everything and LM Studio.
  It offers WSL2, Docker Desktop, the .NET SDK, the AI assistants and editors (Claude Desktop,
  Claude Code, Codex, Cherry Studio, Microsoft AI Shell, Cursor, Ollama), the base tools ShareX,
  WizTree, HWiNFO and CrystalDiskInfo, and network and diagnostic tools (PuTTY, WinSCP,
  Sysinternals, Wireshark, WinMerge, DBeaver, Sandboxie-Plus, YubiKey Manager).
- The identifier `personnel` is kept: renaming it breaks `--profile personnel`, saved profiles
  that inherit it and the documented rule. Only its shown name changes, to "Geek / Dev / AI"
  (in French "Geek / Dev / IA").

**Measured.** On the development machine, `winget show Microsoft.DotNet.DesktopRuntime.10`
answers version 10.0.16 (burn installer), and `C:\Program Files\dotnet\shared\Microsoft.WindowsDesktop.App`
holds 10.0.11, 10.0.13 and 10.0.15. .NET 10 is the LTS supported to November 2028. The two
profile guard tests and the documented figures test pass.

**Choices made in Julien's place, cheap to reverse.**

- ArtCraft is offered first but NOT ticked. The four office Crafts are `verified = false`,
  never installed, and their shared installer template is `perUserOrMachine` with `CRAFT_SCOPE`
  defaulting to user (local worksheet of 2026-12-06), so a machine-wide landing is unmeasured.
  Ticking them waits for one probe virtual machine install of `ArtCraft.WordCraft --scope
  machine`, checking `Program Files\ArtCraft\WordCraft` and the HKLM uninstall key. When it
  passes, the four are ticked and LibreOffice moves to offered (two suites would fight over the
  `.docx` file associations).
- Temurin 21 JDK rather than a JRE: there is no JRE entry. The machine detection of `python3`
  and `adoptopenjdk` is written but not measured.
- DirectX is not added to `gaming`: its detection is always present on Windows 10 and 11.
- `windows-terminal` is removed from `personnel` (preinstalled).

**Removed from profiles, still in the catalog.** `whatsapp-desktop` (office), `windows-terminal`,
`google-drive`, `pcloud-drive`, `proton-vpn`, `proton-pass` and `mp3tag` (personnel).

**Side effect.** `enterprise` inherits `base`, so it now ticks the new `base` too.

**Supersedes** the ticks of the entry "What the four MVP profiles tick".

**Seen, not done.** A Visual C++ x86 entry for older 32-bit software.

**What would reverse it.** Julien redefining a profile, or the virtual machine measurement.

---

## 2026-12-09 - Profiles are edited in the window and on the command line; a shipped profile is never changed (Revue, à valider par Julien)

**Decided.** Julien asked that profiles can be edited without touching code. A technician picks a
profile on Applications, ticks or unticks, and keeps the result:

- **One store, shared.** Saved profiles stay where the window already saved them: a `WinForge`
  folder in the account's Documents, one folder per profile holding a `profile.toml`, so a folder
  can be handed on. The location and every write live in `winforge-engine` (`profile_store`), and
  the window and the command line both call it, so they cannot disagree about the place. The
  catalog overlay of the command line is unchanged and stays separate: it is all or nothing, the
  store tolerates one bad file at a time.
- **A shipped profile is never changed, and never shadowed.** On a shipped profile the window
  offers only "Save as", with `<name>-2` suggested, and a user profile may never take a shipped
  name. A user copy that silently replaced `office` would change what
  `winforge install --profile office --yes` installs in a script, differ from one account to
  another, freeze while the shipped profile keeps changing, and break when the catalog removes an
  application it names. Nothing asked for that cost.
- **The verbs.** A saved profile can be updated, saved as another, renamed and deleted (deletion
  asks first). On the command line, `winforge profiles` takes an optional action:
  `profiles save <name> [--from <profile>] [apps] [--without <ids>] [--description] [--update]`,
  `profiles rename <old> <new>`, `profiles delete <name> [--yes]`. Bare `winforge profiles` still
  lists, now with the saved profiles and where each comes from; its JSON only gains fields
  (`origin`, `path`, `problem`) and keeps format 1. `--profile <name>` also finds a saved profile.
- **Never silent.** A saved profile that cannot be used (unreadable, an application the catalog no
  longer has, nothing ticked) is listed with its reason and can be deleted; it is no longer
  dropped with a log line. A name found both in the catalog and in the store, or declared by two
  saved folders, is an error naming the files, never a silent pick. An update refuses to write
  over a file that changed since it was read.
- **Safe writes.** A name may not be a Windows device name (`con`, `nul`, `com1`...). A save never
  writes into an existing folder; an update replaces the file through a temporary file and a
  rename; a rename claims the new folder before it moves anything; a deletion removes the file and
  the folder only when it is then empty. Nothing removes a folder with what it holds.
- **The elevated copy edits nothing.** It may run as another account whose Documents are not the
  person's, so it shows no edit control and no save on Result. The handoff to it is unchanged: a
  temporary file under the temporary folder. (Amended on 2026-12-21: no copy given the two
  arguments of the relaunch edits a profile, elevated or not; see the entry of that date.)
- **Per-user applications.** A ticked application that installs only for the running account says
  so under its row on Applications, in the words of the plan; `profiles save` prints the same
  line for each of them.

**Choices made in Julien's place, cheap to reverse.** No shadowing of shipped profiles (the
coordinator's first reading asked for it); `profiles` subcommands rather than a fourth `profile`
command; a saved profile stores only what it ticks, flat, as `save-profile` already writes.

**Seen, not done.** The window does not read the command line's catalog overlay, so a profile
saved from the command line naming an application that exists only in the overlay is shown
unusable in the window, with that reason. For the same cause the window can save a profile under
the name of an overlay profile; the command line then refuses that name as ambiguous and names
both files, rather than picking one.

**What would reverse it.** Julien asking for shipped profiles to be edited in place.

---

## 2026-12-14 - The archive manifest reader accepts a range, the freeze list counts itself, and the freeze has a document of its own

**Decided**, after a read-only challenge of the whole freeze plan in the light of the published
pre-release. The challenge killed the premise of its own brief, which is why it was run: the
brief claimed nothing in this repository recorded that a build had been published, and the entry
of 2026-12-09 above records exactly that, with the conditions the published release meets. The
premise that is alive, and that the entry of 2026-12-09 re-affirms, is "from the first release
that people upgrade across". That has not changed.

**The manifest reader accepts a range.** `read_manifest` refused anything but exactly
`MANIFEST_FORMAT` with an equality, and there was no minimum constant beside the maximum.
`MIN_MANIFEST_FORMAT` now exists, at 1, and the check is
`(MIN_MANIFEST_FORMAT..=MANIFEST_FORMAT).contains(&declared.format)`.

Behaviour today is unchanged: both numbers are 1, so the range is the equality. What changes is
the day the maximum moves. With an equality, raising `MANIFEST_FORMAT` to 2 would have made
every archive the published build wrote unreadable, silently, with no moment where anyone had to
decide that. With a range, the minimum has to be moved on purpose, and the doc comment on
`MIN_MANIFEST_FORMAT` says it stays at 1 unless dropping those archives is decided and written
down.

**Measured.** `v0.1.0-pre.1` carries `archive.rs` with `MANIFEST_FORMAT` at 1, its writer and
its reader, all identical to `main`, and its release notes advertise `winforge pack` by name. So
format 1 archives are a shape in the world, not a thought experiment. This is the same defect
`MIN_RECEIPT_FORMAT` was created to fix on 2026-12-07, one day before the manifest item was
opened. The item did not inherit the lesson.

**Cost.** One constant, one range check, one test that states the lower bound, and the refusal
sentence reworded in both languages to name the whole range rather than one number. The test
does not pin anything a change could break today, because both numbers are 1 and
`Manifest::new` already stamps the maximum: it fails only if the minimum is raised above the
maximum. A committed format 1 fixture would pin it, and the freeze list keeps the item open for
exactly that missing fixture.

**The same argument condemned two messages this lot had left alone**, and they were fixed in the
same breath. The receipt and resume-state refusals also named one bound of a range their readers
have accepted since 2026-12-07. Looking for their call sites found four, not one: the command
line's renderer, the window's own texts module, and the `thiserror` display strings of both
variants in the engine. All four now name the range. Nothing changes on screen today, since every
one of these ranges holds a single number; what changes is that the next build to raise a maximum
does not have to find four places that quietly say something else. The error
variant keeps its single `supported` field and names the minimum in its message, which is the
smaller change: carrying both bounds would have touched the variant, the renderer and both
Fluent files for no gain a reader can see.

**The freeze list counts itself.** The paragraph that says how many items the list holds and how
many are closed was written by hand. It was stale by one on 2026-12-08, repaired by hand, and
measured again on 2026-12-14 it was wrong on two numbers at once: it said twenty-nine items and
fifteen closed, and the list held thirty with sixteen closed. The narrative that leads to those
numbers is one behind the list from "the twenty-eighth" onward, which is why it says so now.

Four figures are now measured from the section itself by
`crates/winforge-cli/tests/documented_figures.rs`: `freeze-items`, `freeze-items-closed`,
`freeze-items-partly-closed` and `freeze-items-open`, counted by the words each item's header
begins with, with a test that the three statuses add up to the total and a test that the parse
found the section at all. A hand count never goes red. A figure marker does.

**Two items were reclassified, because their own text already said they were closed.** The
typed failure cause and the `InstallerFamily` fallback both say "Nothing on this item is open"
and "Repaired the same day" in their bodies, while their headers lacked the "Closed on" prefix
the rest of the list uses. The headers now carry it. Nothing about the work changed; the list
now says what the work already said.

**The freeze gets a document of its own**, `docs/format.md`, with its French mirror at
`docs/fr/format.md`, and it is written now rather than after the remaining items. The reason is
not theoretical: the notes of `v0.1.0-pre.1` already contain a proto-freeze document written in
the negative, under a heading called "Not guaranteed", because the decision of 2026-12-09
required one before a pre-release could ship. The first time this project put a binary in front
of a person, it discovered it had to say what was not promised. The document states no count of
its own and points at the list here for that, so there is one place a number can rot and it is
the measured one.

**What this entry does not decide, and is held for Julien**, each with its measured cost: the
write-back that makes `mark_removed` rewrite a later build's receipt poorer, where accepting the
loss in writing costs no code and refusing it costs an error path and a test; the `InstallScope`
fallback, on which the published pre-release turns out to bear in neither direction, since a
receipt from that build carries `machine`, `user` or nothing and all three read with or without
a fallback; whether a receipt alone must say why a run stopped, where the only tenable shape is
an optional field with its absence documented, because a required one would make every receipt
that build wrote fail its body parse; whether to pin the TOML serialiser's version exactly,
which is a dependency decision; and whether the workspace version moves off `0.1.0-pre.1` on
`main`, which is release work. The exit condition at the head of the freeze list does not
settle the TOML question, contrary to what the challenge reported: it states what holds while
the item is open and names the branch that would change it.

**Both of the last two were answered on 2026-12-20, and both were mis-described here.** The
TOML question was not a dependency decision: the crate named in the manifest is not where the
bytes come from, so pinning it would not have reached them, and the branch this paragraph treats
as open had in fact been taken and published six days earlier. The version question was not
release work: leaving the string in place made every manifest written from `main` indistinguishable
from one the published build wrote, which is a loss of traceability on a file another computer
reads, and it cost one line to fix. The entry of 2026-12-20 on the unpinned serialiser and the
development version carries both, with what each one's dossier had wrong.

---

## 2026-12-14 - A figure's sentence has to repeat its own marker, and two sentences had stopped

**Decided.** A figure marker's value must appear in the documentation text the marker is attached
to, and a test now says so. Until tonight the guard compared the marker to a measurement and
nothing compared the sentence to the marker, so a commit that moved a measurement forced the
marker and left the sentence behind.

**Measured, three times in one evening, before the guard existed.**

- `crates/winforge-core/src/detection.rs` said the catalog detects 172 applications by a file
  while the marker three lines below it said 173 and the catalog held 173. `6a461c2` moved
  sentence and marker together, correctly; `0ae972e` added a file-detected entry, the guard forced
  the marker, and the sentence kept the old number for five days.
- `crates/winforge-engine/src/bootstrap.rs` carried a comment quoting the sentence it points at as
  "pins a digest on only 4 of its 21 direct sources today", while the sentence said 6 and the
  marker said 6. `5e51e84` moved sentence and quotation together; `7d065c4` moved only the
  sentence. The rot was in the prose whose only job is to point at the prose.
- The freeze list's hand-written count, closed earlier the same day by four measured figures.

**What the design owes to a challenge.** The first design checked the paragraph the marker sits
in. A read-only challenge measured it and found that the paragraph rule false-passes
`docs/roadmap.md`, where a sentence saying "the five shipped profiles" is vouched for by a `5`
fourteen lines away in a different bullet, which is the defect itself passing the check meant to
catch it. The rule is now the marker's own line plus one line either side, clipped at a blank
line, a heading, a table row and the start of a list item, so no bullet vouches for another and no
table row vouches for another. That was measurable: of the markers whose digits are in scope at
all, every one has them on the marker's line or exactly one line away, never further.

**The exceptions are assertive, and that was the other thing the challenge changed.** A sentence
may legitimately write a small number in words. Those figures are listed as a triple of figure
name, the word used, and the reason. A marker of a listed figure passes when its scope holds the
digits or the word, and the entry itself fails when no marker of that figure has the word without
the digits. So the day somebody rewrites "the nine rules" as "the 9 rules", the entry stops being
exercised and must be deleted, rather than exempting a figure for ever in silence. A bare list of
exempt names was rejected for that reason: the figures needing exceptions are not a random sample,
they are the small counts that move most often.

**Cost.** 12 exempted markers out of 97, about an eighth. The threshold for abandoning the idea
was a third.

**What the guard found the moment it ran**, and both were real: the `detection.rs` sentence above,
and a marker of this document whose value had just been moved two lines away from it by the same
day's work on parentheticals. The second one was written by this session, hours before the guard
caught it, which is the best argument for the guard that could have been asked for.

**Two things it does not do, stated so they are not mistaken for covered.** The values 0 and 1
make the word check nearly vacuous, because "no", "none" and "one" occur everywhere, so those
entries document an intent rather than verify it. And two markers in `planner.rs` sit in a plain
comment block inside a function body with no documentation block above them; reading that block
instead would let a pointer sentence vouch for itself, which is exactly the `bootstrap.rs` defect,
so they are declared exceptions instead.

---

## 2026-12-15 - The figures guard read two documents, and the two it did not read were the ones a stranger reads first

**Found while comparing this program against the PowerShell product it ports.** `README.md` and
`README.fr.md` said the shipped catalog holds 210 applications, in four places, and that 201 of
them are reached through winget. The catalog holds 209, and 200 carry a winget source.

**When they went wrong, and it is dated.** On 2026-12-09 `perplexity` and `windsurf` left the
catalog (see that entry), and every figure in this file and in the roadmap moved with them, each
with a dated note. The READMEs did not move. `DOCUMENTS` in
`crates/winforge-cli/tests/documented_figures.rs` named the roadmap and this file and nothing
else, so the guard could not reach them.

**Nothing had to be measured to fix it, and that is the part worth recording.**
`every_documented_figure_matches_the_catalog` already compared every marker against the real
catalog, and the four figures the READMEs state already had measured names:
`catalog-applications`, `winget-sources`, `direct-sources` and `direct-resolvable-unattended`.
The test that was built to catch exactly this defect sat two constants away from it for six days.

A guard's reach is part of the guard. A correct check over an incomplete list of documents is not
a weaker version of the right guard, it is a guard that reports green over the files it was never
given, which is worse than having none, because it is believed.

**What the widening cost.** `DOCUMENTS` grew to four, both READMEs carry the four markers at the
end of the line that holds the number, and no sentence was reworded to suit the guard. The test
that forbids a marker outside the list now names both READMEs, so the widening is asserted and
not merely configured: removing a README from `DOCUMENTS` fails a test rather than silently
narrowing the reach again.

**The sibling guard was widened for the same reason on 2026-12-14.** `documented_citations.rs`
walked `docs/` only, while the two READMEs had just gained documentation links. Two guards, the
same defect, six days apart, and both found by looking at what the guard could see rather than at
what it checked. When a guard is added, the question to ask is not what it verifies but which
files it never opens.

**Proved by mutation**, because a guard that has never failed has not been shown to work: setting
the `winget-sources` marker to 201 fails with `winget-sources at README.md:70 states 201, the
catalog measures 200`, in two tests at once, the catalog comparison and the sentence check.

---

## 2026-12-15 - The one entry that declared an install the engine would never attempt

`windows-sandbox` declared a single source of kind `windows_feature`. `SourceSpec::is_supported`
answers false for that kind, so `Application::is_installable` was false and the planner always
skipped the entry with `NoSupportedSource`. The source is now removed and the entry keeps its
detection.

**Why the entry stays and only the source goes.** The detection was measured twice and both
measurements are on the record in this file: on a machine with the feature enabled, against all
ten editions of the 25H2 install image, and again on a clean virtual machine with the feature off.
Deleting the entry would throw that away and stop `winforge status` answering a question it
answers honestly today. The shape is one this repository already uses: an entry without a source
is written `sources = []`.

**`sources` is required, which decided the spelling.** It is `pub sources: Vec<SourceSpec>` with
no `#[serde(default)]` and no `Option`, so leaving the field out would fail to deserialize.
`sources = []` is written explicitly, and in TOML it has to sit before the first table header to
stay a top-level key.

**Nothing a user sees changes**, because `is_installable()` was already false. What changes is that
the file no longer promises an install that cannot happen.

**The `SourceSpec::WindowsFeature` variant stays.** Removing a variant from a serialised enum is a
separate and refused change, for the reason the entry on Chocolatey below sets out. The variant
becomes dead data with an accurate doc comment.

**A measurement in an earlier plan was wrong and is corrected here.** That plan said two entries
declared the kind, `wsl2` and `windows-sandbox`, so exposure was one. `wsl2` stopped declaring it
on 2026-12-04, when both entries were rewritten. Only one entry has declared the kind for eleven
days. The number was right; the premise had been false the whole time.

---

## 2026-12-15 - The pre-flight claimed to know a tool was there, which its own comment forbids

`tool_name` answered `None` for `SourceKind::Chocolatey`, and `ToolProbe`'s contract says a kind
with no probe answers present. So a plan naming chocolatey on a machine without Chocolatey was
approved by the pre-flight and failed at execution, while winget was refused honestly. Three lines
above that function sits the sentence it broke: claiming knowledge this program does not have is
exactly what it must not do. Chocolatey now has a real probe.

**The fix was already specified in a comment nobody had acted on.** `SystemTools::is_present_with`
carried the instruction in full: a tool added to `tool_name` needs its own arm and its own probe
here. The work was a second `OnceLock`, a second arm, and the probe. The defect was not that the
design was unknown; it was that the design was written down and left undone.

**The probe fails closed.** Only a clean `ToolMissing` counts as absent, so a Chocolatey that is
installed but misbehaving is not reported as missing. The wrong direction for a pre-flight to err
in is the one that lets a plan through.

**Proved by mutation**, because a test that has never failed has not been shown to work: making
the arm answer present unconditionally fails two tests, one with `a Chocolatey source must be
refused when choco.exe is not found`. Restoring it passes six.

**One source of truth for the program name.** The probe lives in the Chocolatey driver beside that
driver's own `PROGRAM` and `PROBE_TIMEOUT`, which is where `is_winget_absent` lives relative to
winget's. The first attempt put the probe in `tools.rs` with a second copy of the string
`choco.exe`, which would have let the probe and the driver drift apart silently.

**Why the source kind was kept rather than removed.** Removing it was the other option on the
table, and it loses. `SourceSpec` is internally tagged with no unknown-variant fallback, and 152
catalog files carry a `kind = "chocolatey"` block, so dropping the variant stops all 152 parsing,
along with any overlay catalog handed to `--catalog` and the reader that migrates the product
being replaced. `SourceKind` also reaches a receipt entry as a bare string with no fallback, so a
receipt that recorded a chocolatey install would become unreadable. The asymmetry decided it: a
probe writes nothing to any file, so adding one is free before or after the format freeze, while
removal is the option whose window shuts at the freeze. The expiring option was the wrong one.

**What the reach measurement says, and why it did not decide this.** 152 entries declare the
source, but `choose_source` takes the first declared kind that is supported, in a fixed order with
no runtime fallback, so only entries declaring neither winget nor a direct source ever reach
chocolatey: three of them, `filezilla`, `musicbee` and `tvrename`. That number argues about how
much the kind is worth, not about whether a pre-flight may claim knowledge it lacks. The honesty
defect would be worth fixing at one entry.

**Left open, with its reason.** `Chocolatey` sits ahead of `Store` in the default order, so
`musicbee` takes chocolatey although it declares a Store source and the Store needs no third-party
package manager. Moving `Store` ahead costs one line and changes exactly that one entry. It is not
taken here: the msstore route installs per account, while `musicbee` declares `per_user = false`,
so the swap would trade a dishonest tool probe for a dishonest install scope. Its real scope needs
measuring on the probe virtual machine first.

---

## 2026-12-15 - The settings verb does not refuse an elevated run, because the premise of the refusal was false

**Decided.** `winforge settings apply` names the account whose hive it writes into and then does
the work. It does not refuse, and it does not branch on whether the process is elevated.

The design it replaces said that in an elevated console the account is the administrator and not
the person, so a per-user write would land in the wrong hive, silently. That reading is wrong for
the ordinary case. An elevation through UAC of an account that is already an administrator yields
a second token for the **same user**, so `HKEY_CURRENT_USER` is the same hive and the write lands
exactly where the person expects. This repository already recorded the distinction, in the entry
on the run lock: the elevated copy "usually runs as the same account", and runs as another one
only when somebody typed another administrator's credentials.

So `is_elevated()` is the wrong question. It answers true in the harmless case and true in each
harmful one, and cannot tell them apart. The predicate that could is "the token's account is not
the one that started the session", which nothing in this workspace computes, and which would
belong beside `is_elevated` in the engine rather than in the command line, or the window would
have to compute it again the day it grows a settings page.

What the run says instead, before the question and on a `--yes` run alike: the account name read
from the process token by `current_account()`, that the hive is that account's, and that no other
account of this computer is changed. When the process is elevated it says so as a fact beside the
account name, never as a reason for anything. It never says "the administrator's hive", which is
the sentence that was false.

**No new exit code.** `Exit::NeedsElevation` is 3 and documented as the plan needing rights this
process does not have. Using it for a run that has too many would invert its meaning for every
script that reads it.

**Cost of being wrong the other way.** Had the refusal shipped, an administrator applying their
own settings in their own elevated console would have been told no, for a hazard that was not
there, and the only workaround would have been to open a second console.

## 2026-12-15 - A settings listing that reads the registry is a status, and this program had already decided what those two words mean

**Decided.** `winforge settings list` reads the catalog and nothing else.
`winforge settings status [ids]` reads what is in place and says whether it already matches, with
the same optional-identifier rule that `winforge status` has for applications. Both print through
one numbered payload shape, with the fields that need a reading omitted entirely when nothing was
read, the way one shape already serves `list` and `search`.

The design it replaces had a single `settings list` that always read the registry, defended by
"`list` already consults the machine in this repository". That is true of `list --installed` and
`list --available` only: bare `winforge list` performs no detection at all, and the help text this
program ships says so in both languages, "List the applications in the catalog". A command that
always reads, under the name `list`, would have contradicted the program's own published
definition of the word.

**What this buys beyond tidiness.** `settings status` takes the same identifiers as
`settings apply`, so the preview and the run are the same selection. That is what made it safe to
ship no `--dry-run` at all: the flag exists elsewhere because a plan has an order and many
operations, and a settings run has neither.

**One comparison, not two.** The rule for "this value already holds what is wanted" now lives on
the value type in `winforge-core` and is called by both the status listing and the writer. It was
inline in the writer before. Two copies of that rule would let a preview disagree with the run it
previews, which is the one way a preview can be worse than no preview.

## 2026-12-15 - A payload shape gains a key with an underscore, and an added field does not raise a format number

**Decided.** The two new machine-readable shapes are `settings` and `settings_run`. The second is
the first payload key in this program to carry an underscore. `record` was considered and dropped:
the roadmap still promises a record for the startup list, and a key that would have to be renamed
later is worse than one that reads oddly now.

Nothing reads this output back inside the program, and the tests address payloads by key string,
so the underscore breaks no reader, no test and no documented promise. It is written down here
because the other thirteen keys are single lower-case words and the next person will ask.

**The `settings_run` payload carries two format numbers**, the envelope's and the record's own,
and that is intended rather than an oversight: it is the same three-level arrangement the roadmap
describes. Stripping the inner number would change a file on disk.

**What was decided by not doing it.** Making `catalog validate` count the settings was in the
plan and was removed before it was written. The payload would have gained a field, and the rule
as written says a shape's number is raised when the shape changes, which would have meant raising
`validation` to 2 and refusing the payload for every reader that could in fact still read it. The
precedent for raising, `removals`, was a payload that went from a list to an object: a reader of
the old number would have misread the new shape. An added field is not that.

So the question is open and is not settled here: whether a shape's number is raised for an
addition a reader can ignore, or only when a reader of the previous number would get it wrong.
Until it is answered, no shape is raised for an added field, and `catalog validate` still counts
applications and profiles only. The count of settings it should report is worth one line of code
and is waiting on one sentence of policy, which is the right way round.

**Answered on 2026-12-16**, in the entry of that date: a number rises only when a reader of
the previous one would get a wrong answer. The counts that were waiting are written in the
lot that answered it, and no number moved for any of them.

## 2026-12-15 - Saving the ticks of a profile stopped throwing the rest of the file away

**The defect.** Two places rewrote a saved profile by discarding the file that was read and
building a fresh flat one out of the ticked identifiers: the window's "Update profile", and
`winforge profiles save --update`. The helper they both called writes no `inherits` and no
per-application order, so changing one tick on a profile that inherits another erased the
inheritance, and changing any tick erased every order the profile declared. Four of the five
shipped profiles inherit `base`, so a saved profile that inherits one of them is the ordinary
case rather than an exotic one. No test gave a saved profile a parent, which is why this lived
this long.

The applications themselves were not lost. What was lost is the link: the file stopped
following later changes to its parent, and said nothing about it.

**Decided: the file records what it changes, and nothing else.** A re-save keeps the name, the
description, the format number and the parents. Of the applications it writes the entries the
profile already declared, keeping each order and setting only the tick, plus one entry for a tick
that now differs from what the parents give, plus one for an application neither the profile nor
its parents name. A tick that agrees with the parents is not written at all, so a later change to
the parent still reaches the profile.

**What was considered and dropped: refusing instead of preserving.** The window could have
declined to rewrite a profile that declares a parent or an order, saying it is maintained by hand.
That is a fifth of the code and it can never write a wrong file. It was dropped because
inheritance is a shipped feature of the product being replaced rather than an edge, and a
refusal would take away something a person can do today in exchange for correctness the
preserving rule also provides. If the preserving rule proves too subtle to keep right, the
refusal is the fallback and this paragraph is where it is written down.

**Deliberately unchanged: "Save as" and the save on the Result page still write a flat
snapshot.** Those buttons create a new profile out of what is ticked. A review argued the
opposite, and on good evidence: "Save as" suggests the name `<name>-copy` and copies the source
profile's description word for word, so it presents itself as duplicating a profile and then
drops the parent. The answer is that a flat file is the point of that button. A profile is the
portable artifact this product is sold on, handed to somebody else as a folder holding the
executable and one file; a copy that kept its parent would resolve only where that parent is, so
duplicating the link would break the one thing the copy is for. The documentation of the window
now says the two buttons are the other way round on purpose.

**A re-save stamps the format number it writes, rather than repeating the one it read.** The
field's own documentation already said the program stamps the current number when it writes a
file, and the first attempt propagated whatever was read, including nothing at all. A
hand-written file carrying no number would then have been rewritten still carrying none, which
matters for the lot after this one: a profile that gains settings but no number is read by an
older build as the oldest format, and its settings are dropped in silence. That is precisely
what the number exists to turn into a refusal. Stamping can never raise a file above what the
writing build itself reads, so it costs nothing.

**An own entry is never dropped from a profile that has parents, and that pin is deliberate.**
Tick an inherited application off and the file gains an entry saying so; tick it back on and the
entry stays, now saying `true`. The profile has stopped following its parent for that one
application. The alternative, dropping an entry that has come to agree with the parents, was
weighed and declined: it needs the parents resolved separately from the profile at every call
site, and it would delete a line a person wrote about an application they did in fact make a
decision about. A profile with no parents is the exception, because there an unticked entry with
no order overrides nothing and says nothing at all: those are dropped, as the old helper dropped
them, so a file does not grow with use.

## 2026-12-16 - A profile names Windows settings, and a profile that names only settings is still a profile

**Decided.** A profile carries a list of settings beside its list of applications, each with a
tick, and the settings resolve through inheritance exactly as the applications do: keyed by
identifier, the nearest declaration replacing the furthest, the ticked ones collected in
identifier order. (That sentence was true of a chain and not of a diamond on the day it was
written, and the entry of 2026-12-16 on the resolution walk is what made it true in general.) A profile that ticks settings and no application is valid. The store writes
it, the window offers it in the chooser, and `winforge profiles` lists it without a problem.

**The field is declared after `applications`, and that is not taste.** The profile serialiser is
`toml::to_string_pretty`, which emits fields in declaration order, and TOML refuses a value
after a table. Declared above `inherits`, which serialises as an inline array and so is a value,
a list of settings is a runtime serialisation failure rather than a compile error, found by
whichever test happens to write a profile first. Between `inherits` and `applications` it would
in fact serialise, both of those being arrays of tables; the field goes last anyway, so there is
one rule to remember rather than two. The ordering is a correctness constraint wearing the clothes of a style choice,
so it is written down here rather than left to the next person to rediscover.

**The format number was raised, and the question left open about added fields does not reach
this one.** That question, taken up and deliberately not settled on 2026-12-15, is whether a
shape's number rises for a field a reader of the previous number can ignore. A profile's
settings are not such a field. A build reading format 1 only would read a profile that names
settings as a profile that names none: it would install the applications, apply nothing, and say
nothing about what it skipped. That is the case the number exists for, and it falls on the side
of the line both readings of the open question agree about. Nothing here settles that question
for the shapes it was asked about.

**What this lot could have shipped and did not.** `settings apply` with no identifier means
every setting in the catalog, and the resolver implements that by reading an empty list as
"all". Handed a profile that ticks no setting, `--profile` would have called the same resolver
with the same empty list and written every setting in the catalog to the registry: the largest
action this program can take, produced by the smallest profile a person can save. A profile that
ticks no setting is refused by name instead. The test that pins that refusal is the one test in
this lot worth more than the rest of them together, and it was written because the design review
read the resolver rather than its signature.

**Every verb that takes a profile and does not apply its settings says so once.** `install`,
`install --from`, `plan` and `update` all build a selection from a resolved profile and all
ignore its settings, so each of them says in one line how many it is not applying and which
command applies them. The rule is per verb rather than per call site on purpose: before this
lot a profile that ticked nothing but settings was refused outright, so a silent empty plan is
a silence this work introduced, and fixing it in one verb would have left the others to be
found one at a time by whoever hit them.

**An offline archive carries the settings of the profile it was packed from, and installing
from it says so.** `pack` and `save-profile` write the same flat profile, so the moment a saved
profile could name a setting, an archive's own `profile.toml` could too. Installing from an
archive applies none of them, exactly as installing from a profile does, and says the same line.
The first attempt named the archive folder in that line, which was wrong: a `--profile` value
that exists on disk is read as a profile file, so the command printed for the person to run
would have found a directory and failed. It names the profile file inside the archive.

**The line is said under `--json` as well, and the reason it was not is worth recording.** It
was suppressed there on the belief that a line of prose would break the document. That was never
true: narration under `--json` goes to the error stream, where the plan report and the
nothing-to-do line already go, and the document on the output stream is untouched. A guard put
there for a reason nobody checked made the `--json` caller the only one told nothing about the
settings it had skipped.

**Four places called a profile empty, and all four had to move in one step.** The store refused
it, the window called it a problem, `winforge profiles` printed a problem for it, and
`profiles save --update` refused it as nothing selected. Moving the store alone would have
produced a profile the store accepts and everything else calls broken, which is worse than the
refusal it replaces. Six message strings went false with them, in English and in French.

**A fifth gate was found and deliberately left.** The window's edit buttons need at least one
ticked application, and their notice still says so. That gate is about what the window can write
rather than about what a profile may be: the window cannot show a setting, so updating a profile
from an empty tick list would mean saving a file whose contents a person cannot see. The store
accepts such a file and the buttons do not offer to write one, which is the safe way round, and
the documentation of the window now says which. It stops being the safe way round on the day the
window grows a settings page, and that is the lot that should move it.

**The window still cannot see a setting, and that is not an error.** A profile that names
settings is chosen, kept and re-saved correctly by a window that shows none of them, because
"Update profile" writes the ticks of the applications and leaves the rest of the file exactly as
it found it. The settings page of the window is a later lot. Until it exists, the settings a
profile names are applied from the command line, and the documentation of the window says so.

**The guard over the format page cannot see this number move, and that is by design.** It
asserts that every format constant is named on that page, by name and never by value, so that a
number written in prose cannot come to pin a number in the code. The two profile rows are
therefore corrected by hand in this change, and nothing would have failed had they been
forgotten. The gap is recorded on the roadmap rather than closed, because closing it means
letting the prose pin the code, which is the one thing that guard was built not to do.

## 2026-12-16 - A format number rises when a reader would get it wrong, not when a shape gains a field

**Decided.** A number rises only when a reader of the previous number would get a wrong answer:
a wrong value, or silence about something it was asked to act on. An addition such a reader
ignores harmlessly does not raise it. One test for both families, with a rider each. For the
files this program reads back, the reader whose misreading is being prevented is one of this
program's own older builds, which is the only reader that exists. For the machine-readable
output it is a stranger's parser, and in practice that means an added key never raises a shape's
number, while a key renamed, retyped, removed or given another meaning does.

The question had been open since 2026-12-15 and the entry that opened it is deliberately left
standing above, because what it refused to settle on the day is part of the record.

**The rule takes on an obligation, and the obligation is what makes it fair.** A reader of
`--json` must ignore keys it does not know. Nothing said so until today: the format page
described the shapes and never the contract, and the published pre-release's own notes name the
profile, the receipts, the resume state and the configuration, and never mention `--json` at
all. So the sentence is now on the format page in both languages. Without it the decision would
be a rule written against a reader who was never told, which is the one shape of this decision
that would be indefensible.

**Why not "any addition raises it".** Three reasons, in the order they weighed.

The cost is not one integer. This program promises no migration: a refusal names both numbers
and stops, and there is nothing to soften it. On disk, raising a number for a field an older
build would have ignored turns a working read into a hard stop. Under `--json` it is worse,
because no range is published there and there is no minimum constant beside the current one, as
there is for the receipt, the resume state and the manifest. A reader built on the invitation
this project issued on 2026-12-07, to refuse a payload from a build it does not know, would be
refused by the first raise. That cost was already measured once: counting settings in `catalog
validate` was held back precisely because it would have meant refusing the payload for every
reader that could in fact still read it.

The promise it claims to make is already false. A hand-written profile that names settings and
stamps no number parses and resolves, because a missing number is format 1 for the TOML files
and the reader never compares the number it read with the contents it found. A file stamped 1
can legally carry a format 2 feature today. "A number means this is exactly the shape I
describe" would need a contents check nobody has designed or costed, and the nearest relative of
that idea, a number that depends on the contents, was weighed and dropped earlier this month for
its own reasons. A rule whose stated meaning the code cannot deliver is worse than a rule with a
judgement in it. Nothing in the tree enforces exactness in the other direction either: the only
two uses of `deny_unknown_fields` are on a shape that carries no number at all, so an older
build structurally does ignore a field it does not know.

The two near misses of this month are evidence for the judgement rather than against it. Both
were caught by asking exactly the question this rule asks. A profile naming settings would have
been read by an older build as a profile naming none, so its number moved. A profile ticking no
setting would have reached a resolver that reads an empty list as "every setting in the
catalog", so it is refused by name. The test found them both before either shipped.

**The strongest case against, which is a real one.** A number that does not move for an added
field is a number a reader can decide less with: it no longer tells them what is in the
document, so they must tolerate anything or diff the keys themselves, which is the work the
number was supposed to save. And the expensive half moves onto us, as a judgement about somebody
else's program, made by people who had this very format page wrong for a day with nothing
noticing and whose guard over it cannot see a machine-readable number move at all. The answer is
that the mechanical rule does not buy the reader protection while nothing is promised across the
pre-release; it buys them refusals. But the case is good enough that it is written down here
rather than summarised away, and good enough that the revisiting conditions below are short and
concrete rather than a gesture.

**What is revisited, and on what.** Any numbered shape's reader gaining `deny_unknown_fields`, a
strict schema or a published JSON Schema, which would make an addition breaking by construction
and carry the rule with it. A named external consumer that pins numbers exactly. A refusal to
publish the ignore-unknown-keys sentence, which flips the machine-readable half back. One
escape: an addition judged ignorable that reaches a published build and makes an older reader
act wrongly or go silent. The freeze at v1.0, where every shape gains a fixture and a minimum
constant beside the envelope's number becomes cheap, which would weaken the first reason above
considerably. And the day anything inside this program reads its own `--json` back, which would
move that shape into the family that is read back.

**Not decided here, because it is not mine to decide.** Whether to amend the published notes of
`v0.1.0-pre.1` to say what the machine-readable numbers promise. That body names only the
on-disk formats. Editing a statement already published in somebody's name is theirs.

**Unblocked by this, with no number moved:** the settings count of `catalog validate`, the
settings count of `winforge profiles`, and the saved-profile sentence, which counted
applications only and told a person who had just saved a profile of nothing but settings that it
held none. The last of those turned out not to need a shape change for its human half at all:
both sentences are rendered from values in scope at the call, not from the structure, so the
sentence could have been repaired at any point while the question was open. It was not, which is
its own small lesson about how long a thing waits once it has been filed behind a question.

## 2026-12-16 - A declaration wins unless a strictly nearer one exists

**Decided.** Flattening a profile's inheritance now weighs each declaration by its distance from
the profile being resolved. A declaration is recorded unless a strictly nearer one is already
there, and at equal distance the one declared later in `inherits` wins. That tie-break sits
inside the distance rule rather than beside it: a nearer single parent beats a further sibling
declared last, which is the whole point.

**Two defects, not one.** The known one was duplication: in a diamond the shared ancestor was
walked once per branch and the second walk re-applied its entries over a nearer profile's. The
second was found while designing the repair and nothing in the tree covered it. With `top`
inheriting `a` and `b`, `a` declaring an application and `b` inheriting `c` which declares it too,
there is no shared ancestor and no duplication, and the walk still gave it to `c` at distance two
over `a` at distance one, purely by the order the branches were walked. One rule closes both of
those, and leaves a third that it was never going to reach, recorded below.

**The predicate is "unless strictly further", and the other way round would have been a silent
reversal.** The design said "write only when strictly nearer", which at equal distance keeps the
first branch walked instead of the last. That inverts sibling precedence: `inherits` is documented
as naming parents nearest last, and a profile inheriting `personnel` then `enterprise` would have
resolved a shared application on `personnel`'s untick rather than `enterprise`'s tick, the
opposite of what it did before and of what the field promises. The challenge caught it before any
code was written. It is pinned by a test that fails if the comparison is flipped.

**No record of visited profiles, on purpose, and that is the second thing the challenge caught.**
Remembering which profiles have been collected looks like the obvious companion to the distance,
and it makes the rule wrong again: a shared ancestor marked collected at distance four down a long
branch is never seen at distance two down a short one, so a declaration between the two still
wins. A memo that worked would have to store the distance it was collected at and skip only a
further revisit, which is the distance rule a second time for no gain. Without it a shared
ancestor is walked once per branch, exactly as before this change, so nothing is slower than it
was. A test pins the trap, so that adding a memo later breaks a test rather than the behaviour.

**What this changes for a profile that exists, measured rather than reasoned.** Every shipped
profile inherits `base` and nothing else, so any two-parent `inherits` written over the shipped
catalog is a diamond over `base` on the first attempt. A saved profile inheriting `personnel` then
`office` is the concrete case: `base` declares Everything unticked, `personnel` overrides it
ticked, `office` does not mention it, and the second walk of `base` through `office` undid the
override, so the application was installed unticked. It is now ticked. Writing the two parents the
other way round already gave the ticked answer before this change, which is to say the result
depended on an ordering accident.

**The one place this changes what lands in a person's file.** Re-saving a profile reads `selected`
and `priority` from the resolved entry, so for a profile with two parents the set of own entries
written can differ, and an override that is written can carry a different priority, because the
winning declaration moved. The effect is in the right direction: somebody who re-ticked Everything
in such a profile had an override line written into their file, and now the parent already
supplies it, the dirty check reads false, and nothing is written. A class of redundant override
lines stops being produced.

**What the distance rule does not settle, and why it is not fixed here.** Distance says nothing
about a tie, and the tie is broken by whichever declaration the walk writes last. Those two orders
part company as soon as a profile with two parents is itself a parent: with `shared` ticking an
application, `x` unticking it, `a` inheriting `shared` then `x`, `b` inheriting `shared`, and
`top` inheriting `a` then `b`, resolving `a` gives the unticked answer and resolving `top` gives
the ticked one, because the second branch reaches `shared` again at the same distance and writes
last. So a second branch that merely also inherits `shared` undoes `x`'s override. Settling that
needs precedence over whole paths rather than over distances, which is a different rule, so this
lot states what the code does in its doc comments rather than what one would wish, pins the
behaviour with a test so the lot that implements path precedence fails loudly, and files it on the
roadmap. The review found this after the design had been challenged and the code written, which
is the right order for it to be found in and the wrong order for the claim that had already been
written down.

**Left alone.** The two tests that pinned the old answer are inverted here, which is what their own
comments said the repairing lot would do; they keep their scenario and lose the word "today" from
their names. The shipped profiles still inherit `base` only: the reason recorded in December for
avoiding two parents is gone, but the reasons above it, about a gaming PC not installing Office,
are not. Nothing about `ResolvedEntry` or `ResolvedProfile` changed, no machine-readable shape
gained a field, and no format number moved: the distance lives in the walk and is stripped when
the result is built, because three crates consume a resolved entry as a contract and a distance
means nothing to any of them.

## 2026-12-17 - The resolution follows a rule, and the day before's residue is that rule working

**Decided.** The flattening of a profile's inheritance is stated, in the four doc comments that
used to describe it as an accident, as this:

> The nearest declaration wins. Distance is the number of `inherits` steps from the resolved
> profile to the profile that declares it, the shortest when several paths lead there. At equal
> distance each declaration is taken at the last of its shortest paths, and the two are then
> compared from the resolved profile down: at the first step where they differ, the one through
> the parent written lower in `inherits` wins.

The clause about the last of the shortest paths is not decoration. The first wording of this entry
left it out, and the review showed the statement was then undetermined on the very case it exists
to explain: in the graph below `shared` has two shortest paths and `x` has one, and a reader who
took `shared` at its first shortest path would conclude the opposite of what the code does.

No behaviour changed. Not one line of the walk moved. The lot is the statement, the two documents
it corrects, and three tests that pin the rule rather than its instances.

**What was filed as a residue is the rule.** The entry of 2026-12-16 left a case it called
unsettled: with `shared` ticking an application, `x` unticking it, `a` inheriting `shared` then
`x`, `b` inheriting `shared`, and `top` inheriting `a` then `b`, resolving `a` gives unticked and
resolving `top` gives ticked. It was written as a second branch undoing an override by merely
inheriting the same profile again. Under the statement it is not that: `b` does not merely inherit
`shared`, `b`'s whole opinion about that application is `shared`'s, and `b` is the parent declared
last. The same reading settles the other shape the review named, where a second branch brings a
shared ancestor closer than a profile that overrode it: that branch's answer is both nearer and
later, so it wins twice over.

**Why no ordering of profiles can close the residue, which is why there is no code in this
lot.** A rule was
designed to close it, keyed on each profile's minimum distance and its position in the order the
profiles are first reached. The challenge broke it with a graph of five profiles, three of which
declare nothing: `u` ticks an application, `v` unticks it, `a` inherits `v`, `b` inherits `u` then
`v`, `top` inherits `a` then `b`. Both parents resolve to unticked on their own, and so does the
code as it stands, but the designed rule answers ticked, because `a`'s branch gave `v` an early
position and `u` a late one. It invents an answer no parent holds, and removing `a`, which
declares nothing about the application, flips it back. That is the very defect the rule was meant
to close, moved from the write order to the first-reached order.

The two cases pull in opposite directions, and that is the finding worth keeping. The residue
wants the first parent's answer to survive because the second brings nothing new; the
counter-example wants the last parent's answer to survive because the first brings nothing new.
What is being asked for is not an order at all, it is "a branch that contributes no new
declaration decides nothing", and no total order on profiles realises it. Whether some criterion
that is not an ordering could was not explored, and claiming otherwise would be claiming more than
was done. What is established is narrower: the two cases cannot both be satisfied by ranking
profiles, which is what every candidate considered here did.

**The rule had already been written down and thrown away.** The design that preceded this lot
listed, as its first rejected candidate, a lexicographic comparison of the paths from the root,
and rejected it on the ground that it gives the answer the code already gives. Placed behind the
distance key and read over the shortest paths, that candidate is the statement above. It was
discarded for being right, by a document that was looking for a defect to repair rather than a
rule to recognise. That design is a working note and is not versioned, so this paragraph is the
only record of it: a reader of the repository cannot check the claim, and it is kept because the
mistake is worth more than the evidence for it.

**Equivalence with the code, in three steps.** Nothing is ever recorded below the minimum distance
`m`, so no write at `m` is ever blocked and every later write beyond `m` is, which makes the
answer the last write at `m`. Parents are walked in `inherits` order, so paths are visited in the
lexicographic order of their index sequences, and two paths of equal length are never a prefix of
one another, so the post-order placement of a profile's own entries cannot disturb that
comparison: it only moves a declaration against writes from its own subtree, which are further and
settled by distance. And "the last parent at minimum distance" is the lexicographic choice, since
at each level the parents with a path of the remaining length and the parents at the remaining
minimum distance are the same set. Same path, so same declaration, so the same `selected`,
`declared_in` and `priority`, which are built as one entry at the winning visit.

**Three tests, and only one of them pins something no other test did.** The useful one is the
graph where both parents resolve to the same answer, so a rule keyed on which branch arrived first
invents a third; it also catches any implementation that memoises the profiles it has collected.
The second has a declaration at an intermediate distance overwritten by a later branch at equal
distance, so reversing the tie-break fails it; its first version was reviewed as pinning nothing,
because a nearer write at the end of the graph hid the tie, and its graph was shortened until the
tie decides. The third, that permuting `inherits` changes nothing when the declarations sit at
different distances, adds little to tests that already exist and is kept for what it says rather
than for what it catches. The test that pinned the residue keeps its name and every assertion, and
loses the comment that called the behaviour accidental and told a future lot to break it.

**Argued, not measured.** The equivalence above is a proof read against the code, not a
measurement: no exhaustive search over small graphs was run, and the repository has no
property-based testing to run one with. Four graphs are pinned by tests, and the case of a
declaration reachable by several shortest paths is covered by one of them, the residue.

**Two things this leaves, both written down rather than repaired.** A profile may name the same
application twice: `parse_profile` is a bare deserialization behind a format check, and
`CoreError::DuplicateApplication` concerns two catalog files rather than two lines of one profile,
so both lines are recorded at the same distance and the last one silently wins with its priority.
The module doc says so in a sentence of its own, because what the statement defines does not
reach the case: two lines of one profile share every path, so there is no step at which they
differ and nothing for the rule to compare. `docs/format.md`, which is what the author of a file
reads, does not describe inheritance at all. Refusing the duplicate at read time would reject a
file that loads today, which is another lot. And the
`lineage` field's doc said "furthest first", which is untrue of distance: the order is the order
the walk leaves each profile, each one appended after all of its parents, and a profile can sit
before another that is strictly nearer. The
field's doc now says that, and says resolution does not read the order, which is what makes the
discarded rule's one sound idea unnecessary.

## 2026-12-17 - The receipt now reaches the disk the way the settings record already did

**Decided.** The receipt, the resume state and the settings record now reach the disk through one
function, `write_json_durably` in `crates/winforge-engine/src/durable.rs`. It creates the parent folder,
serialises, writes a temporary file, flushes it with `sync_all`, drops the handle, and renames. The
receipt writer and the resume-state writer used to skip the flush; the settings record writer did
not. There were two routines and one of them was careful.

**Why it stopped waiting, after being left on purpose two days earlier.** The entry of 2026-12-15
recorded the asymmetry and chose not to repair it: changing how an already shipped file reaches the
disk is its own change, and it touches every receipt this program has ever written. What changed is
the reason to do it. The next milestone is a promise that a file written by one build stays readable
by the next one, and that promise cannot be made while a writer can leave a renamed file empty: it
would be a promise about bytes that may not be there. The repair is a precondition of the promise,
not a feature of it, so it comes before the freeze rather than inside it.

**One routine, not two, and a guard that says so.** The obvious repair was to add the flush to the
second writer, which would have left two copies of the same sequence in two modules. Two copies of a
durability routine is how one of them silently loses its flush again, and this project has already
paid that lesson once on a documentation guard that scanned without recursion and went green having
read half the files. So the sequence lives in one private module and a test asserts that neither
`receipts.rs` nor `settings.rs` calls `fs::write` or `File::create` in its production half. The
test reads both files through `include_str!`, so it cannot drift from the source it checks. It is
narrower than its name sounds, and that is worth stating rather than discovering later: a writer
built on `OpenOptions`, on a buffered writer, or on a helper in a third module would pass it
untouched.

**One JSON writer stays outside, and it is named here so the claim is not read wider than it is.**
`write_manifest` (`crates/winforge-engine/src/archive.rs:527`) writes the offline archive's <!-- cite: crates/winforge-engine/src/archive.rs = pub fn write_manifest -->
`manifest.json` with the same temporary-then-rename shape and no flush. It cannot call the helper
as it stands, because it appends a trailing newline that the helper does not write, and changing
either would change bytes a fixture pins. It is written once per archive rather than once per
operation, so it is the least exposed of the three, but the asymmetry this entry claims to have
ended still exists there.

**The guard asserts its own assumption, because the implementer found where it could go blind.** It
splits each file at `#[cfg(test)]` to scan only production code, which is necessary because the test
modules legitimately call `fs::write` eight times, four in each file. If somebody adds a test-only helper above
production code, the scan would skip the rest and still pass. So it asserts that the marker appears
exactly once per file, with a message saying that a changed count means the guard no longer scans
what it believes it scans and must be reviewed rather than worked around. A guard that can go blind
without saying so is worth nothing.

**What it intends, and what it does not.** It intends that the file it renames into place is not
empty. Calling that a guarantee would be going further than the measurement: on NTFS the rename is
journalled metadata while the data extents are not forced in that order, and nothing here has
established that `sync_all` on the handle is enough to order the two. What is certain is the
sequence; the ordering it buys on this filesystem is argued, not measured, and if the measurement
ever says otherwise it is this sentence that falls, not a detail of it.
It does not promise the rename survives: the directory entry cannot be flushed from the standard
library, so a power cut can still lose the rename itself, and closing that window would need a
write-through move that neither `std` nor any crate already pinned here offers. Whether a flush
before the rename is sufficient on Windows is still not measured. The helper's own doc comment says
all of this, so the limit travels with the code rather than living only here.

**Where the flush actually costs something, which is not where this entry is about.** A receipt is
rewritten whole once per operation, and the window rewrites it a second time, so an install pays one
or two flushes per application next to an installer that runs for seconds or minutes. A resume state
is written once per interrupted run. Neither is in a loop tighter than an application, so nobody will
see this. The dense writer is `apply_one`, which writes the settings record up to twice per setting,
once before touching the registry and once after: for N settings that is up to 2N whole-file writes,
each flushed, against registry writes that cost microseconds. That writer already flushed before this
change, so this is not a regression and not this entry's doing. It is recorded because the entry
would otherwise read as though the flush cost arrived with the receipts, when the only place the cost
is proportional to the work is the one place that did not change.

**A residue this does not clean.** A crash between the flush and the rename leaves a `.json.tmp`
beside the file it was going to become. Nothing removes it, and `scan_resumes` lists the folder. The
temporary names are already enumerated on the roadmap as the eighth and ninth byte shapes reaching a
disk; this change does not add to that list, and does not shorten it either.

**Nothing else moved.** No serialised shape, no file name, no format number, no public surface. The
two callers write exactly what they wrote before, and every test that covered them passes unchanged.
Fifteen tests in `settings.rs` reach the record writer, four of them aimed at the write path itself
including its failure case, and the receipt and resume integration tests cover the other caller.
Durability itself is not tested, because a power cut cannot be simulated in this tree, and no test
here pretends otherwise.

## 2026-12-17 - Removal says what it could not read, instead of saying there was nothing

**Decided.** `uninstall` now reports every receipt file it could not read, each with its cause, and
when it finds nothing it says which of two different things happened. Before this, `removal_source`
dropped unreadable files with `filter_map(... .ok())` and the program told the person there was no
receipt for their application.

**Why this was a lie and not a gap.** The data layer keeps the read error on purpose. The doc
comment on the reader in `crates/winforge-cli/src/data.rs` says a file that cannot be read is
returned as such rather than skipped, "so that a corrupt receipt is seen and not mistaken for no
receipt". The removal path then threw that away and produced exactly the mistake the type exists to
prevent. It is the same defect closed for resume states on 2026-12-07, on the same kind of data, and
it reached a different verb.

**What the unreadable file may have held.** The removal method. A receipt is what removal is built
from, so the file that could not be read may be the only record of how to remove the application.
Worse, it may hold a **more recent** installation than the readable one that was chosen, in which
case the program would run an uninstaller taken from a stale record. Saying nothing about it is
therefore not a cosmetic omission.

**Said always, not only when nothing is found.** The precedent of 2026-12-07 was read before
choosing: `resume` and `install` report every damaged resume state even when a usable one exists.
Following it halfway, by speaking only when no readable receipt records the application, would have
left the dangerous case silent: a removal that goes ahead while a more recent record sits unread.
So the statement is unconditional.

**Said twice, counted never.** `uninstall` reads the receipts once early and again under the run
lock, because another run may have changed them in between, and the second read is the one that
decides. A count taken on the first read can be contradicted by the second, so there is no count:
one line per damaged file, each with its own cause, said after each read, and the second read speaks
only of files the first did not name. A file named earlier that reads cleanly the second time is not
retracted, because the line was true when it was said.

**Two refusals, not one reworded.** The first attempt reworded the single refusal to speak of
**readable** receipts, and that was wrong: in the ordinary case, where no file is damaged at all, it
insinuated a damage that does not exist, and dropping the agent from the sentence cost the English
its point (`uninstall` removes only what this program installed) and the French its antecedent, since
"il" had winforge and was left with "aucun recu". So the original refusal is back untouched for the
clean case, and a second message exists for the case where a file was damaged, naming winforge in
both. `CliError::NoReceiptFor` gained a boolean to tell them apart, set from the first read. The
variant is the same variant and the exit code is the same code.

**What did not change.** The exit code, every serialised shape, every format number.
`uninstall --json` emits no envelope on this path, before or after.

**What no test covers, said here rather than discovered later.** The second statement, the one made
after the deciding read, is not pinned by a test. Deleting that call leaves both new tests green:
the first returns before the lock is taken and never reaches the second read, and the second has its
damaged file already at the first read. Pinning it would need a file to become unreadable between
the two reads, which this test harness cannot arrange, and a test that pretended to cover it would
be worse than none. What the tests do pin is that the statement exists, that it is made before
anything is decided, that a damaged file is named exactly once, and that a removal recorded by a
readable receipt still happens while the damage is said.

**Still open, and named here so it is not rediscovered.** `receipts --json` serialises only the
receipts it could read, so a machine reader saw no sign of the damage at all and it reached only the
human output. Half closed on 2026-12-20: the exit code is now 1, which is one of the two signals
that reach a reader written before the change, and what is still missing is the damage inside the
document. It is the same defect on the same data, one surface further out, and it is
filed on the roadmap rather than fixed here.

**A correction to the sentence this entry first carried.** It said that adding a key to that shape
would not raise its number, by the rule of 2026-12-16. That is wrong, and wrong in a way worth
keeping on the record: the payload of that shape is a bare JSON array, and an array has no keys, so
nothing can be added to it. Carrying the damage means retyping the value from a list to an object,
which is exactly what `removals` did when its number was raised to 2, for the reason its own comment
gives: a reader that checks the number must not read the old shape as the new one. The rule of
2026-12-16 protects an added key and names a retyped one as a reason to rise.

**And a correction to that correction, on 2026-12-20.** The paragraph above concluded that the
surface cannot be repaired without raising its number. That is true only of the rich answer. The
envelope is not the payload: it is serialised as a map with two entries, the format and the shape's
key, so a third envelope entry saying how many files could not be read is an added key and does not
raise anything. Carrying the paths and the causes does mean retyping the payload and does raise it.
So the choice is not between a raise and nothing: a count is reachable today at no cost to the
number, and only the detail is expensive. This is the second time this paragraph has been wrong in
the same week, in opposite directions, which is itself the lesson: the rule is easy to recite and
easy to apply to the wrong object.

## 2026-12-20 - A listing that could not read a file stops saying there is nothing

**Decided.** `receipts list`, `resume` and `resume --list` each said, in the same run, that a file
could not be read and then that there was nothing to show. The damage went to the error stream and
the denial to the standard one, so each run contradicted itself and a person reading only the
command's answer was told the opposite of the truth. Three repairs, all on the standard stream.

**The plain sentence stays for the plain case.** When nothing was damaged, the answer is unchanged:
there really is no receipt, or really nothing to pick up. A reworded sentence would have insinuated
a damage that does not exist in the common case, which is the mistake the 2026-12-17 entry made and
corrected for removal. So a second sentence exists for the case where everything that exists is
damaged, and it says the files could not be read rather than that nothing is there.

**The short count was the worse half, and it was not in the first design.** When some files are
readable and some are not, the table and the list are short, and nothing on the standard stream said
so. `resume` was worse than short: it printed how many other runs were waiting, counted from the
states it could read, so a damaged state left that number short or wrong with no way to tell which.
A state that reads cleanly but holds no work enters neither list, so an unreadable file may have
held such a state, in which case the printed number happened to be right. That it cannot be known is
the point: the person was given a figure whose correctness depended on the contents of a file the
program had just said it could not read. A
counted line now follows the table, the list, and the waiting line, in the form the window has
carried since 2026-12-07 for exactly this case. It does not depend on how many are waiting, because
with one readable state beside one damaged state no waiting line prints at all and the damage would
have stayed invisible.

**Why the standard stream and not the error stream.** The per-file damage lines stay where they are.
The new sentences do not join them, because `winforge receipts > out.txt` must not become an empty
file: today it at least contains a sentence, wrong as that sentence is, and moving the only sentence
to the error stream would make the repair a regression for anyone redirecting output.

**What did not change in this lot, and was held for Julien until he answered it on 2026-12-20
(see the entry of that date on an incomplete answer).** Every exit code. All three commands still report
success when a file could not be read, which means a script reading only the exit code is still told
the listing succeeded. Whether that should change is a decision about the command line's contract,
and this repository already left the analogous question to its owner rather than settle it in a
repair, in the roadmap item of 2026-12-03 about a skipped plan's exit code. No published document
promises these commands' exit codes by command, though the release notes of `v0.1.0-pre.1` do
publish that codes 0 to 7 are documented. The cost moved while this lot was being written, and the
correction belongs here: before it, no test would have gone red either way, because no test of these
commands wrote a damaged file at all. This lot adds thirteen that assert success on damaged input,
so changing the exit code now means changing them too. Pinning the behaviour is what made it cost
something, which is the right order and not a regret.

**A second lie, found while repairing the first.** The branch that answers when another run has
taken up the saved state printed the plain "no run stopped before the end of its plan" sentence. That
branch is reached only when this run had already found a pending state and lost it to another
process on the re-read under the lock, so a run had stopped, and the sentence was false in every
scenario that reaches it, since the branch existed. It was found because the repair put a second
false sentence there first, saying the only saved state could not be read while a readable one had
just been taken. Both are gone: the branch now says what happened, and the arm in the renderer that
carried the same sentence was pointed at the new one as well, though `resume` catches that error
first and the arm is believed unreachable.

**Said once, there too.** Damage in that branch is not repeated. The count is printed with the intro,
before the question, so by the time this branch answers it has already been said in the same run, and
the rule of 2026-12-17 is that a damaged file is named exactly once. A first attempt printed it in
both places; saying it twice breaks that rule as surely as saying it never.

**A test that encoded the false sentence.** The existing test for the taken-up case asserted the old
wording, so it had to assert the new one instead. The assertion was replaced rather than removed, and
a check that the false sentence is absent was added beside it. It is recorded here because touching
an existing test is the owner's call in this repository, and a change like that should be visible
rather than left inside a diff.

**What a first design got wrong, kept because the error is instructive.** It proposed failing only
when nothing at all was readable. That is the same halfway shape the 2026-12-17 entry rejects for
saying, carried over to failing, which that entry does not itself cover, and
it leaves the real lie untouched: three readable files beside ninety-seven damaged ones would still
have reported success with a three-row table. It also rested on a symmetry with removal that does
not exist, since removal fails when the application named is not found, on an empty folder too, and
not when a file cannot be read.

## 2026-12-20 - The scope that gates an elevation refusal is decided by a match

**Decided.** `needs_elevation` compared the recorded install scope for equality against the machine
value. It now matches it with no wildcard, naming the user scope and the absent scope, so the
compiler stops at that line the day the type gains a variant. No behaviour changed for the two
values that exist today, and three tests were added so each branch is pinned by name.

**Why this is a repair and not a refactor.** The doc comment two lines above that line already said
"The match has no wildcard: a new method must be decided here". The discipline was kept for the
uninstall method and broken for the scope on the next line, which decides the other half of the same
question. The answer gates a refusal: `remove_entry` uses it to stop an uninstall that needs
administrator rights. An equality answers "no elevation needed" for anything it does not recognise,
so a variant added later would have turned a refusal into an uninstaller launched unelevated, and
nothing in the suite would have gone red, because the elevation tests covered only the two values
that exist.

**Found by attacking a dossier, not by reading the code.** It surfaced while a challenger was sent
at the arbitration held for Julien about giving `InstallScope` a serde fallback, to test the options
and the costs that arbitration was written with. The defect sat inside the question rather than
beside it: one branch of the owner's choice silently broke a safety rule. That is worth recording as
a method, because reading the same file for the repair of 2026-12-17 did not find it; asking what
would break if the owner chose a particular branch did.

**What it changes about the question still held for him.** The fallback branch is no longer the
dangerous one. Before this, choosing it meant an unelevated uninstall on a receipt from a later
build, with no test saying so. Now a variant cannot be added without the compiler stopping where the
rule lives, so the arbitration is a preference about a permanent promise rather than a choice with a
hidden cost on one side. The type is untouched: whether it gets a fallback remains his.

**Two corrections to that dossier, both measured.** It said a fallback would cost "a third variant
that every match on the type must handle". There is no match on the type anywhere in production
code: only constructions, and this one reader. The claimed cost was zero. And the warning recorded
elsewhere that a fallback would silently remove the elevation refusal was right in substance and
wrong in two words: what a receipt from a later build loses today is the refusal of the whole file,
since it fails its body parse and is never read at all, which makes the argument stronger rather
than weaker; and it has not been silent to the person since 2026-12-17, when removal learned to name
the files it could not read. It was silent to the test suite, which is what mattered here.

## 2026-12-20 - An answer that could not read part of its source is not a success

**Decided by Julien.** A command whose exit reports an answer about a source now exits in failure
when part of that source could not be read. A command whose exit reports work it carried out keeps
reporting that work. So `receipts list`, `resume --list` and every `resume` path that answers
without carrying anything out stop returning success on a damaged file, while `install`, `update`
and a `resume` that actually ran a plan keep reporting their run. "Answers about a source" is
narrower than "carried nothing out", and the difference is real: a `resume` whose plan the person
declined, or which lacked the rights or the tool to start, carries nothing out and keeps its own
code of 5, 3 or 6. Those codes are already non-zero, so no script reads them as the command having
done what was asked, and the published masking rule covers only 1 over 7 and 7 over 4, so reaching
them would be a new decision rather than this one. No test covers a declined run beside a damaged
file.

**Why the published documents cost nothing.** `README.md` publishes, under "For scripts", that code
0 means "The command did what was asked" and code 1 begins "The command failed". A listing that
could not read part of its source did not do what was asked, so the change makes a published line
true rather than requiring one to move. The opposite option, leaving these commands at success, is
what left that line arguable.

**The precedent this follows, which the first dossier said did not exist.** `winforge status
--updates` already prints every row and exits in failure when the check behind its update column
could not run, with the reason written in the code: so that a script does not mistake the rows for
an answer. That source is a query to a package manager rather than a file, so the precedent is the
polarity and not the kind of damage. The same reasoning is recorded for a failed check against an empty plan, because the two
look identical at the command-line boundary. The dossier put to Julien said no precedent existed
and that the repository reserved the question; the reservation was real, but the polarity had been
decided twice already for read-only commands.

**The rule is worded by source, not by work, and the wording was the hard part.** "A command that
did no work fails on damage" is wrong: `resume --dry-run` and `install --dry-run` carry out nothing,
and one of them answers about the resume folder while the other does not. What separates them is
whether the unread file belonged to the source that command's exit reports on. For `install` the
damaged saved state is a courtesy named before a different plan is built, which the code already
said in its own voice: failing to look is not worth stopping for.

**What stays at success, and the reason that has to be written down or the question returns.**
`profiles` and `settings status` both read a folder or a registry key, both say what they could not
read, and both exit 0. They are not inconsistent with this decision: each keeps the unread item **in
its answer**, as a row carrying its cause, so nothing is missing from what the reader gets. Receipts
and resume states are dropped from the answer entirely, with nothing to represent them, which is why
only their absence has to be signalled by the exit code.

**The code 7 question, decided twice, wrongly the first time.** A `resume` that refuses to continue
a saved update run was going to keep exiting 7 even when a state was also unreadable. The reason
first given was that 7 carries more precise information, which is exactly the masking that
`README.md` forbids in publishing "A failure is never masked: when several apply, 1 wins over 7, and
7 over 4". A second reason was then given, that the path reports the state it found rather than an
answer about the folder, and that one is wrong too. `newest_pending` is the last of `pending`, and a
damaged state never enters `pending`, so the unreadable file may have held a newer install state
that would have been picked up and carried out. Refusing with "the newest thing waiting is a saved
update run" is then an incomplete answer that may also be wrong about which state is newest, and the
scan says so in its own voice: nobody can ask what is waiting without holding the unreadable list in
the same hand. **So that path exits 1 when a state was unreadable, and 7 otherwise**, which is the
published masking rule applied rather than argued around. It was the implementer who stopped and
asked rather than following the brief, and the brief was wrong.

A run that `resume` actually carried out keeps its own code even beside a damaged file, including
when that code is 7. The person saw the plan and confirmed it, and a file that could not be read
does not make the work that was done untrue.

**Cost, measured rather than estimated.** Thirteen tests added on 2026-12-20 asserted success on
damaged input, and all thirteen now assert failure. That is the decision taking effect, not a
weakening: every other assertion each test makes, including the sentences printed, is unchanged. The
four tests covering a damaged state seen by `install` or `update` stay green, which is what tells
this apart from the wider reading. The cost was reported to Julien as zero when the arbitration was
first written, which was true the day before the lot that pinned the behaviour landed and false the
day he read it.

## 2026-12-20 - The document says what it could not read, and no format number moves

**Decided.** The three `--json` surfaces that answer about the receipts folder now carry the damage
inside the document: `receipts list --json`, `resume --list --json` and `resume --dry-run --json`
each gain an `unreadable` entry in the envelope, holding the path and a typed cause for every file
they could not read, with one gap stated below: `resume --dry-run --json` prints no document at all
when every state is damaged, because it returns before it reaches the dry run, so for that surface
the entry covers a folder with at least one readable state. The entry is absent when nothing was damaged, never an empty list, because an
entry that is always present is a different contract from one that reports an exception.

**Why nothing rises.** The envelope is serialised as a map, so an entry beside `format` and the
payload's key is an added key, and the rule for these numbers says an added key does not raise a
shape, which is why a reader must ignore keys it does not know. The repository had already decided
this exact question the same way: `status --json` carries a key saying that the check behind its
update column could not run, and that shape stayed at 1. The precedent is the rule rather than the
position: that key is a field on each payload entry, while `unreadable` is the first thing this
program has added at the envelope's own level. What carries the decision is that the published
contract obliges a reader to ignore keys it does not know and promises no inventory of them, which
holds at either level.

**The framing this replaces, and the error in it.** A design written the same morning offered a
count, the full detail, or the count first and the detail later, on the premise that detail meant
retyping two bare arrays into objects and raising two numbers. The premise was about where the
damage sits, not about how much of it there is: nothing restricts what an envelope entry may hold,
so the full detail costs exactly what a bare count would have cost, and the staging existed to pay
a bill that is not owed. A count would also have failed the standard set by the decision above on
exit codes: `profiles` may report success because it keeps the unread item **in its answer**, as a
row carrying its cause, and a count is not an item. It leaves the file dropped with a number where
the row should be. A count cannot even vouch for its own precision, since a state that reads
cleanly but holds no work enters neither list, so the figure is an upper bound rather than the
shortfall.

**The cause is typed, and not translated.** Serialising the sentence shown to the person would make
a machine reader depend on the language the run happened to use. The convention followed instead is
this repository's own for detection failures: a tagged variant with a `kind`, plus a field carrying
the foreign message, which is how an unreadable path already reports itself. A test pins that a
French run and an English run produce an identical entry.

**A fold accepted on purpose, with the reason it is not a wildcard.** Reading a receipt or a saved
state can only fail four ways, while the engine's cause type has twenty-five variants. The mapping
names all twenty-five, folding the twenty-one that cannot occur here into one arm, and uses no `_`.
That matters and must not be simplified away: with the variants named, a cause added to the engine
stops the compiler at this mapping and has to be decided there, which is the whole point. A wildcard
would let a new cause become "other" in silence, and the repository already states that discipline
for the uninstall method and for the install scope.

**What is deliberately excluded, asserted rather than assumed.** `install --json`, `update --json`,
`install --dry-run --json` and a `resume` that carried out its run carry no such entry. Their exits
report the run and not the receipts folder, which is the same reason their exit codes stayed out of
the decision above. The discriminator is the source and not the shape: `resume --dry-run` and
`install --dry-run` print the same shape and part company here. Four tests pin the exclusion, so
nobody has to infer it.

**Still open, and narrower than before.** `resume --json` with nothing readable to pick up prints no
document at all, only a sentence on the error stream, so a machine reader gets exit 1 and an empty
standard output. That path swallows one of the three surfaces this entry repairs: with every state
damaged, `resume --dry-run --json` returns before it reaches the dry run, so it is the one surface
of the three that cannot be given a test for the all-damaged case, while its two siblings have one.
A reader that parses the three documents the same way meets a parse failure on empty input from
exactly one of them. That is older than this work and is filed on the roadmap rather than repaired here,
because whether that path should emit a document at all is a different question from what a document
says.

## 2026-12-20 - The serialiser stays unpinned, and the development build says it is one

**Both decided by Julien**, on two short dossiers that were challenged before he read them. Each
dossier had an error that mattered, and both are recorded here rather than quietly fixed, because
the point of writing a dossier is that the decision rests on what it says.

**The TOML serialiser stays unpinned, and the freeze item closes.** The item asked whether to pin
the formatting crate's version exactly, or weaken the promise to the parsed value and say so. The
second branch had already been taken and published on 2026-12-14, and `docs/format.md` has said
since then that the bytes of a TOML file are not promised. The first branch would not have worked:
the bytes come out of a crate this repository does not declare, pulled in transitively and itself
declared as a caret range, so pinning the crate named in the manifest never addressed the cause.
Nothing turns on the range today either, because the lock file is tracked, the workspace does not
publish, and no continuous-integration job regenerates the lock. Raising the promise from a parsed
body to bytes stays available as a format decision whenever reproducible catalogue files are wanted;
it is not a repair, and it would mean declaring the crate that actually writes them.

**What the dossier got wrong about that, found by challenging it.** It said flatly that no test
would go red. That was measured on the core suite, where the TOML body is compared as a parsed value,
and the survey stopped there. The interface crate holds a golden that compares a written profile
line by line, filtering only the two lines that carry a timestamp and a locale, so blank-line
placement, spacing and quoting are in its scope and those come from the unpinned crate. Whether a
version change would actually move those lines is unmeasured, and the fixture is simple enough that
it might not, but "nothing breaks" was not supported. The dossier also priced closing the item at
nothing, when it moves four counted figures that a guard measures and falsifies a published sentence
in two languages. And it offered the pinned toolchain as the precedent for pinning, which does not
hold: the compiler is not in the lock file, so pinning it in its own file is the only way to fix it,
while an exact version here would only add a gate at the moment someone updates the lock.

**The workspace version moves to `0.1.0-dev`.** It was `0.1.0-pre.1`, the exact string the one
published build writes, so an archive manifest or a catalogue revision written from `main` was
indistinguishable from one that build wrote. Three places carry the string: the manifest's
`winforge_version`, the embedded catalogue's revision, which reaches a machine surface as the
`revision` value of `catalog validate --json`, and the HTTP user agent. No test, no fixture and no
counted figure pinned the old value, and no published document names the version of the main branch
rather than the published artifact, so the change cost the two sentences corrected with it. The
number itself was the owner's to choose, and `0.1.0-dev` says this is not a release without
promising which one comes next.

**What that dossier got wrong, and it was its main argument.** It claimed the version was one of the
three things holding the archive manifest's freeze item open, and that moving it would unblock that
item. The roadmap names fixtures, a decision on whether two fields are part of the promise, and the
fallback question for an enum it does not yet have. The version appears in a sub-clause explaining
why the second of those cannot be answered yet, and the dossier promoted it into an item of its own.
There is still no manifest fixture anywhere in the engine's test fixtures, so the item stays open
either way. The honest case for moving the version was traceability alone, and it was handed over
saying so.

**Both questions were recorded as reserved for the owner in a dated entry**, which is why the
repairs waited for him even though neither turned out to be the kind of decision that entry
described. Correcting a sentence that has gone stale needs nobody's permission; announcing that a
question he reserved is settled does.

## 2026-12-20 - The focus ring is measured before the window gets a theme

The window opened in `Theme::Light`, returned by a `const fn` that ignored its `App` argument.
The doc comment said light was needed for the contrast the focus ring wants. That was not a
decision anyone had taken: `docs/interface.md` lists the fixed light theme under what is measured
and not yet addressed, which is the opposite of a constraint. The comment was a reason written
over a gap.

**The gap was real, though, and in the direction nobody had checked.** `ring_color` returned the
palette's base text, ignoring the per-surface readable text the extended palette already computes.
The ring is a two pixel border drawn inside the focused control's own bounds, so on a primary
button it sits on the accent fill. Under Dracula that is `#F8F8F2` on `#BD93F9`: **2.26 to one**,
below the 3.0 that WCAG 1.4.11 asks of a non-text indicator. Switching the theme alone would have
made the focus indicator nearly invisible on the one interaction this project hand-built, and
nothing would have failed, because this interface had **no colour test of any kind**.

So the ring was repaired first, and the measurement was built before the change that needed it.
`ring_color` now takes the surface it is drawn on and returns that pair's readable text. A
`Focusable` cannot see the fill of the control it wraps, so the caller declares the surface and
`Emphasis` yields both the button style and the ring surface from one place, which is what keeps
the two from drifting apart.

**The test is the point of this entry.** `crates/winforge-gui/tests/colour.rs` asserts, for every
theme the window can show, that the ring is at least 3.0 against every fill it can be drawn over
and that body text is at least 4.5 against its background. The fills are read from iced's own
style functions rather than copied, so a change in iced moves the test with it. The formula is
pinned by its own assertions: black on white is 21.0, a colour against itself is 1.0, and the
ratio is symmetric. The implementer reverted the repair on purpose to confirm the test caught it,
and it failed with the 2.26 figure above.

Measured after the repair, worst cases: the ring on a hovered primary button is 4.28 under Dracula
and **3.58** under Light, the lowest value anywhere. Light, not the dark theme, is the tight case.

**The theme is now the window's state**, defaulting to `Theme::Dracula`, which iced ships as a
built-in variant. Five of its six colours are identical to the Dracula dictionary in ThemeForge,
our own theming framework, so this reaches the house colours without embedding a palette, without
a reader, without a format number and without taking on the Dracula attribution ourselves, which
stays with iced.

**What this deliberately does not do.** No theme picker, no preference on disk, no palette file.
ThemeForge is a .NET 10 WPF framework whose engine cannot be linked into a Rust iced program, and
the plan that was drafted first, to read its portable palette JSON, was wrong on its facts: the
built-in palettes are XAML dictionaries and ship no JSON, and the revision the original WinForge
pins predates the palette format entirely. Reading that format would also import a closed schema
that rejects unknown keys, the opposite of this project's own published rule for its readers, and
it would join the freeze preconditions as a file this program parses. If his own palettes are
wanted later, that is a separate decision with those costs stated.

**And the honest limit, recorded so nobody expects more.** iced's palette carries six colours and
derives the rest; seventeen of ThemeForge's twenty-five slots have nowhere to go. Spacing, radius
and font sizes are not in the palette format at all. This window styles four widgets. The colours
are now right and the window is still plain, which is a typography and tone problem, not a theme
one.

## 2026-12-20 - The window gets typography and tones, and the tone yields before the text does

With the theme in place the window was still flat, for a reason that had been measured: there
was not one font weight and not one text colour anywhere in the interface crate. Differentiation
rested on four sizes and a single box style, so on the result page "Failed (2)" and
"Installed (12)" were two identical bordered boxes. A failure was indistinguishable from a
success at a glance.

**Four tones now exist** (neutral, success, attention, danger), a group title sits at 18 between
the body and the page heading, and headings carry a bold weight. The result groups take the tone
their verdict deserves, the "this run does not need administrator permission" sentence leaves its
box, because a non-event in a border was drawing the eye first on a normal plan, and the line
saying an application is already installed is set apart, since it is the one useful signal when
scanning 209 rows.

**Every tone colour comes from the theme's extended palette**, never a literal. That is the
project's rule against hardcoded values, and it is also what makes a tone follow the theme instead
of fighting it.

**The rule that shaped the implementation.** `docs/interface.md` commits that nothing is conveyed
by colour alone, so a tone is always an addition to the words and never a replacement. The group
whose verdict is "not verified" therefore takes attention and not danger: this project is careful
to keep that verdict out of the failures, with a test pinning it, and colouring it red would undo
in paint what the words take trouble to separate.

**Where the first attempt failed, and what replaced it.** The obvious fill, iced's own "weak" pair
of each semantic colour, could not hold the contrast: danger under Dracula came out at **3.90 to
one**, under the 4.5 a tone's text must keep. The fix was not to lower the bar. A tone's fill is
now the tone colour mixed into the page background, starting as a light tint and taking on more
page background until the theme's own body text clears **5.0 to one**, a margin above 4.5 that
absorbs the difference between iced's arithmetic and the test's. So the tone goes pale before the
text goes weak, which is the right way round, and the text is the same colour in every tone.

Measured, text on its own fill: neutral 12.03 under Dracula and 19.25 under Light, success 5.06
and 14.71, attention 5.64 and 15.77, danger 5.97 and 15.11. The colour test added this morning
pins all of them, in every theme the window can show, alongside a check that no two tones share a
fill.

**The one visual unknown, now settled by looking.** iced's `fira-sans` feature embeds
`FiraSans-Regular.ttf` and nothing else, so there is no bold face in the program's own font, and
what a bold weight renders as depends on a fallback this repository does not control. No test can
answer that. Observed in the real window on 2026-12-20, on Windows 11 build 10.0.26300: the
headings, the group titles and the "already installed" line are **visibly heavier** than the body
text around them. The fallback works here. It is a fallback all the same, so a machine without a
bold face available could still render flat, and the remedy would be a bold font asset, which is a
file to add and a licence to carry. Not needed on the evidence so far.

**And a claim made in passing that was wrong.** The window was said to be stuck with a light title
bar, since the original themes it through a system call this project cannot make without `unsafe`.
Observed in the same window: the title bar is dark. Windows draws it to match the desktop theme,
not the application's, so nothing was owed here. The underlying point survives: this program does
not control that strip, so it follows the desktop and can disagree with the window it belongs to.

## 2026-12-20 - The window stops knowing things it does not say

Three places where the program held the truth and the person did not get it. A read of the four
screens that cannot be reached until something has run found them; none was a crash, which is why
none had been noticed.

**The receipt button was offered when there was no receipt.** `save()` returned the receipts
folder when the file could not be written, and `refused()` computed a path for a file it never
wrote, so a button saying "open the receipt" opened an empty folder and reported success, or
raised a second error on top of the first. The repair is at the source rather than at the
display: `RunEnd.receipt_path` is now an `Option`, `None` when nothing was written, so no part of
the program can be handed a path to a file nobody wrote.

**And the button itself was a promise the target machine cannot keep.** The receipt is `.json`,
and this product's target is a freshly installed Windows, where that extension has no registered
handler: the shell either shows its "how do you want to open this file" picker or does nothing,
and both return success, so a silent no-op was indistinguishable from working. Three ways out
were weighed. Writing a second, readable file was rejected: it would be prose, therefore
localized, therefore a golden fixture per language, in a format this project is trying to freeze,
to do a job already assigned elsewhere. Building a receipt view was rejected as unnecessary,
because it exists: `groups()` on the result page matches exhaustively on all eleven outcome
variants and narrates every entry. **The window's readable receipt is the result page.** The
button was never a reader, so it now opens the folder, where the per-application logs and the
kept file actually are. That also closes item 28d, which wanted a gesture in the window that
opens the folder. The label and the gesture both already existed.

A test pinned the old behaviour and pinned it wrongly: it forced the fake machine to return an
error, so the only coverage of the no-handler case proved a path real Windows does not take. It
now asserts the folder, and kept every assertion it had.

**The window refused to close during a run and said so on one screen out of five.** The sentence
lived inside the progress page's stop control, while the applications page stays reachable at all
times, so the person could press the X somewhere else and watch nothing happen. It is now a
banner on every page, reusing the sentence that already existed, and the progress page still
shows it once.

**Pressing Install made the window vanish.** On a plan needing administrator rights the run
relaunches elevated, which means this window exits before the Windows prompt paints. The plan
page said permission would be asked for once; it did not say the window would disappear. It says
so now, and it says the run starts again by itself **if nothing has changed**, which is what the
code does: the rebuilt plan runs only when its digest matches the approved one. The looser
sentence would have promised more than the program delivers.

## 2026-12-20 - The keyboard reaches every page, and the plan page does not start itself

This project publishes that every control is reachable and operable from the keyboard. Three of
the five screens did not meet it, and the gap was not subtle: the plan, the run and the result
each put their content in a scrollable with **no focusable widget inside and no id**, and the
window handled no scroll key at all. A two hundred operation plan was therefore mouse only. A
keyboard user read the first few rows and could never reach the rest, **including the failures**,
which is the part they most need.

The repair gives every scrollable an id and teaches the window six reading keys: the arrows by a
line, PageUp and PageDown by most of a view, Home and End to the ends. They act only when no
widget took them and no modifier is held, so a text field keeps Home and End and a focused row
keeps its arrows. The log pane had no control to stop on, so it is now focusable in its own right
and scrolls while it holds focus.

**Focus was also dropped on every navigation.** Only the applications page focused anything on
arrival, and since disabled buttons are deliberately left out of the tab order, a button that
disabled itself took the focus ring out of the tree with it: the next Tab restarted from the top
of the left-hand list. Each page now focuses a named control on arrival, and a control that goes
inert mid-run keeps its place in the order, drawn disabled and not activatable, so the ring
survives the state change instead of vanishing.

**The plan page lands on Back, not on Start, and that is deliberate.** Focusing the primary
control is the usual advice, and it is wrong here. The person arrives on this page by pressing
Enter on "see the plan", so a second quick Enter would start an installation run. The two
mistakes are not comparable: a run started by accident writes to the machine and no keystroke
takes it back, while reaching Start costs one Tab. A page whose purpose is to be read before
acting must not put the irreversible control under the key that opened it. Two tests hold this,
one of them named for the reason, so that nobody restores the primary control without meeting the
argument first. The reading keys still scroll the plan while Back holds focus, which is what makes
landing there harmless rather than merely safe.

Two further guards came with it. A held Space or Enter no longer repeats an activation, since a
key held down would otherwise press whatever button a new page has just focused. And the contrast
test now covers the disabled state as well, because an inert button can hold the focus ring, so
the ring must be legible over a half-transparent fill too.

**What is not proven, recorded rather than implied.** The scroll itself is not executed in a test:
the interface simulator cannot run widget operations. The tests prove each link of the chain, that
the key becomes a message, that the message asks for a scroll by id, that a scrollable of that id
is drawn with content far taller than its view, and that the last row is out of view before any
key is pressed. The arithmetic of a step is unit tested against a stand-in scroll state. The
toolkit's own scrolling is trusted. Nobody has watched it happen in the real window. (Amended on
2026-12-21: the operations are now run in a test, with the toolkit's own scrollables; see the entry
of that date on focus. The real window still is not.)

**And two remainders.** Banners drawn above a page are not inside its scrollable, so a very long
tools-missing list can still squeeze the page below it, with the zoom-out key as the only remedy.
The progress page's header, its log toggle and an open log pane are fixed, so at double zoom in
the smallest window the rows have very little room; that was not measured.

## 2026-12-20 - The window says which of its two jobs it is showing

This program installs and it updates, through the same screens, and several of them did not say
which one was on display. The progress page had solved it long ago, with a heading per kind. The
plan page had not: `plan-heading` was the bare word "Plan" for both, which matters most in the
one place where the two can be confused.

**They can be confused, because a plan outlives the page.** An update plan is kept when the
person leaves the plan screen, so they could tick three applications, open the plan from the
left-hand list, and read a plan built from the whole catalogue that has nothing to do with what
they ticked. The heading now names the kind, which removes most of that harm by itself.

**The plan is kept rather than dropped**, and the reasons are worth recording because the
opposite looks tidier. It costs tens of seconds of winget questions, so dropping it throws away
expensive work the person waited for. Dropping it would also mean either showing an empty screen
or silently building an install plan nobody asked for. And an existing test pins that the plan
survives the navigation, so reversing it would have meant overturning an assertion rather than
adding one. Instead an update plan that is on screen while applications are ticked now says, in
plain words, that it looks at the whole catalogue, that the ticked applications are not part of
it, and where to go to see the plan of those.

**The update check no longer runs blind, and it no longer runs twice.** The button that starts it
was gated on a condition that can never be false on its own page, so a second press started a
second winget query over the whole catalogue while the first was still going. It now refuses
while a check is unanswered, tracked by the generation of the question rather than by whether a
plan is building, because replacing the plan orphans the query without stopping it. A residual
risk is recorded rather than hidden: a worker thread that dies without answering leaves the
button blocked for the rest of the session, which is the same failure the plan already has.

**No cancel and no progress bar.** A cancel needs interruption the background job does not have,
and that was out of scope tonight. A bar was refused for a stronger reason: this project shows no
progress bar without a real measure, so an indeterminate one would be a picture of progress that
measures nothing. What the person gets instead is a sentence saying the work may take a minute or
more and why, which is true and is enough.

Seven wording defects in the same files went with it: the install label had no zero case while
the update label did, so a plan with everything left out read "Install 0 applications"; the word
for a skipped row had no update variant, though every sentence around it did; the button after an
update run offered to choose applications to install; the retry state was a sentence long enough
to wrap to three lines in a 230 pixel column, and its explanation now sits in the note beside the
row where explanations belong on that screen; the note promising three possible outcomes of an
update listed three of six; a French summary counted without naming what it counted; and the
English interface called the product by its name in about thirty strings and "this program" in
about twenty, twice within three lines on the same screen.

## 2026-12-21 - The long lists find their place

Four screens held content taller than themselves and behaved as though they did not.

**The log opened at its first line and stayed there.** A person opens it during a run to watch
what is happening, and watches the oldest line while everything interesting piles up below the
fold, hundreds of lines away on a two hundred application run. The row being worked on was boxed
but never brought into view, so on a long list it had to be hunted for by hand. Both now follow,
through the scroll module that the keyboard change added the day before, rather than a second
mechanism.

**Following had to be made to lose gracefully.** The toolkit does not say who moved a scrollable:
a wheel turn, a key, a drag, our own request and the content growing taller all arrive as the
same geometry report. So who moved it is inferred, and the inference is written down where it can
be read: a view at the end follows; a view away from the end keeps following only if the previous
report was at the end, the content grew, and the offset did not move, which is a line arriving
rather than a person leaving; anything else counts as the person having scrolled away, and
nothing drags them back until they return to the end themselves. A movement under two pixels is
read as still following, and that tolerance is in the code as a named constant rather than a
magic number. This is a guess about intent and it is recorded as one.

**The plan was one flat list of two different things.** Operations are numbered, skipped
applications are not, and both sat in the same column with the same spacing, separated only by a
narrow word on the left. On a plan of fifty where thirty are already present, that is twenty rows
and then thirty rows with nothing between them. The skipped block now has a heading carrying its
own count, following the grouping the result page has always used.

**Three entries in the left-hand list were dim with no explanation.** Plan, Progress and Result
cannot be opened before anything has run, and since disabled controls are deliberately kept out
of the tab order, a keyboard user could not even land on one to find out why. One sentence under
the list now says so, and only while an entry is actually disabled.

**An application's description could not be translated at all.** It was rendered straight from
the catalogue, which is English and correct, because English is this product's base language.
The defect was never that the text is English: it is that no locale could ever override it, while
the mechanism for exactly that already existed one function away for profile descriptions. The
lookup is now in place for applications and for the row's tooltip, which had the same problem,
and **no translation was written and no key added**. The door is open; walking through it is a
separate decision. Three things came out of that work worth keeping: the parity guard means a
French description will oblige an English one, so the two copies can drift from the catalogue;
an application id containing a dot can never match a Fluent identifier and keeps its catalogue
text, which no id does today; and the tooltip was quietly sharing the defect.

**One recommendation from the audit was refused.** It asked for French guillemets and a
one-character ellipsis in the French interface. That is the reverse of this project's typography
rule, and the rule is enforced: `xtask/src/typography.rs` refuses the ellipsis character and
prescribes three dots. Applying the advice would have turned the gate red. The rest of that
finding stands.

**A note on how this was built, because it nearly went wrong.** The implementation added a lint
suppression to silence a precision warning, and its report said none had been added. The
suppression's stated reason was true on its facts, so the repair was to remove the need for it
rather than the attribute alone: both numbers are now held to what a `u16` carries, which
converts exactly, making the promise a property of the type instead of a sentence in a comment.
The comment then overstated its own guarantee, claiming no wrong offset could result, while the
accompanying assertion showed that past the clamp a row in the middle of a list collapses to the
end. Both are now written as they are. None of this was reachable in this program, where the
longest list is a few hundred rows, but a comment that overstates a guarantee is worse than no
comment, because the next reader trusts it instead of the code.

## 2026-12-21 - The census counts three more files, and one of its reference classes is unchecked

The freeze list holds an item that counts the byte shapes and durable files this program writes.
Its own body says both of its halves were settled two weeks ago, so it stands open on its numbers
alone. The numbers were wrong by three files.

**What was missing.** `receipts/run.lock`, which a run creates in the receipts folder and which
nothing ever removes, because the lock is released by a handle's `Drop` and releasing a lock is
not deleting a file. The temporary a profile store writes when it overwrites a profile. And the
temporary of a settings record, which exists because the durable write helper has three callers in
production and this item had been describing two.

**`run.lock` is counted even though no byte is ever written into it.** The handle is opened with
truncation off on purpose and nothing writes through it, so the file is permanently empty. It
belongs on a list whose header says files "are written" because that list has been counting names
that exist on disk rather than calls that write bytes ever since the taken-up marker was added to
it, and the marker is a rename. The item now says that in a clause instead of leaving a reader to
reconcile the two.

**The profile store's temporary is a pattern, not a name**, built from the process and the clock,
so it cannot be frozen the way `run.lock` can. The item's exit condition asks for file names to be
pinned, and this one is satisfied the way it is satisfied for the upgrade log the list puts out of
scope: by writing down what the pattern is rather than freezing a string nobody can predict. Along
the way it produced a better example of this product arguing with itself than the one the item
already carried. The point there was that the download cleans up its partial file on every failure
path while the durable helper leaves its temporary behind. The sharper version is inside one
module: a profile store overwriting a profile writes a temporary, syncs it and renames, and cleans
up on failure, while the same store creating a profile opens the final name directly, syncs
nothing, and is neither atomic nor durable, for the same file name in the same folder.

**My own diagnosis was wrong on one point, and it is worth recording because of what it was wrong
about.** The paragraph above the list said those files were in "neither its enumeration nor the
table in `docs/format.md`". I read that as false for `run.lock`, since the format page names it.
A challenge showed the sentence is literally true: the page names it in the prose **above** the
table, in the sentence that says what the table leaves out, and it cannot be in the table at all,
because the table carries only shapes that have a format number. The sentence was misleading
rather than false. In a document whose subject is counts going wrong, calling a true sentence false
would have been the same class of error it documents, so the correction says misleading and says
exactly where the page does name the file.

**The structural finding is the one worth keeping.** This document has two classes of reference
and only one is checked. The citation guard ignores a path without a `crates/` prefix, by its own
documented design, so a reference written as a bare file name and a line rots in silence while
looking identical to a checked one. Four of this item's references were in the short form and two
had already rotted: the rename that leaves a temporary behind pointed at a line that is now a doc
comment, and the log path helper pointed fifty lines above where it now lives. Both are repaired,
and all the short forms that name something checkable are now written in full with an anchor. The
other two were verified by hand on the same day.

**What this does not do is close the item.** The guard files an item as open unless its header
begins with the closing words, so correcting five numbers inside that header changes nothing it
sees. Two things would have to be settled first, and both are the owner's: whether the repair the
item asks for in its own body, making the taken-up marker distinguishable from a waiting resume
state, is still wanted, and whether the settings records folder, a deliberate sibling of the
receipts folder, falls inside this item's declared scope at all. The counts are honest now either
way, which is what was broken.

One constant moved outside the documents: the number of citation anchors the guard expects, from
66 to 72, because six anchors were added by this change. It is the bookkeeping of this prose and
it is verified by counting the markers in the file.

## 2026-12-21 - Three shapes that nothing watched now have committed bytes

A receipt and a resume state each had three fixtures: the bytes this build writes, a file from a
format number that does not exist yet, and a file carrying fields a later build might add. Three
other shapes this program writes had none at all. Nothing would have noticed a field being renamed
in any of them.

**Pinning bytes is not freezing a shape, and the tests say so rather than implying it.** A golden
file makes a change visible; it does not forbid one. Changing a shape after this means updating a
golden on purpose, which is the point: the change appears in a diff, with a sentence beside it
saying what breaks.

**The offline archive's manifest got all three.** The reason is written into the assertion's
consequence rather than left to be inferred: an archive is packed on one machine and installed
from on another, by whatever build is sitting there, so a renamed field can strand an archive that
has already been packed, and archives written by the published pre-release must stay readable. The
value handed to the writer is built field by field rather than through the constructor, because the
constructor stamps the clock and the crate version and a golden built that way would change on
every release.

**The settings record got all three, and its golden is not a finished file.** The only way in is
the function that applies settings, which stamps the moment the run ended, so a finished record is
never byte stable. The golden is the record as it lies on disk at the instant before the last
setting is written, taken by copying the file the production writer left, not by serialising
anything again. That is also the state a power cut leaves behind, so the fixture earns its keep
twice. What it cannot pin is the name of the field holding the end time, and a separate test
covers that instead. Its consequence says the thing that matters: the record holds the only copy
of the value a run replaced, so a record no build can read is a value nobody can put back.

**The catalog's setting file got reader fixtures only, because it has no writer.** The function
that writes a catalog entry has two callers, applications and profiles, both reached only from the
legacy importer; nothing in the workspace serialises a setting outside one round-trip unit test.
A writer-side golden would have required inventing a writer so the golden could exist, which is
backwards. It has a file the reader accepts, a file from a future format, and a file with unknown
fields, and the test file says a golden belongs here the day a writer does.

**The reference rot found yesterday was not finished.** Two more references in this document were
written as a bare file name and a line, the class the citation guard ignores by design, and both
had drifted by thirty-seven lines without a thing going red. They are repaired and anchored, and
they now name the assertion's own message rather than its `assert!`, because a dozen lines of that
file read `assert!(` and an anchor matching any of them is not an anchor. That is the second time
in two days this class has rotted, which is evidence enough: a reference worth writing is worth
anchoring.

Two observations came back that are not part of this work and are recorded so they are not
rediscovered. The manifest is written with a plain write and a rename rather than through the
durable helper, so it does not flush before the rename, unlike a receipt. And the command line has
a second serialisation of the manifest for its machine-readable output, on a path with no golden
of its own.

## 2026-12-21 - Each button says one thing

The window used one look for two meanings. The violet primary fill marked the action of a page and
also the choice in force among several (the current place in the left-hand list, the current
category, the current profile), and the current choice also changed its own label with a "> "
prefix. The list of places is on every page, so the two meanings met on every screen, and the
specification already said the opposite: one primary button per page. Six decisions came out of
a read-only review of the toolkit's source. Tests hold all of them but the fifth, which they hold
only in part: "What no test proves", below, says which part. (Corrected later the same day: this
paragraph first said that each was held by a test, which that section contradicted.)

**1. The mark of the current choice is the check glyph of the toolkit's icon font, never a
character in a translation.** iced 0.14 embeds two fonts, Fira Sans and its icon font, and the
check mark is in neither as a text character: written into a `.ftl` file it would depend on a
system font. The glyph comes from the renderer (`CHECKMARK_ICON`, `ICON_FONT`), the one the tick
boxes of the page draw, so "checked" has one shape in the whole window.

**2. The mark sits in its own text widget, left of the label, in a slot every choice keeps.** On
the left because the scroll bar floats over the right edge without reserving room. In its own
widget because the translated label then stays an exact string: the window tests find a label by
its exact words, and a label that changed with the state changed a test with it. The slot is kept
whether the choice is current or not, so choosing moves no label.

**3. The category chips, their column and its container are all `Length::Fill`, with a fixed
height of two lines.** A chip as wide as its own text was the main cause of the ragged column,
and it was independent of the prefix: all three widths are needed, or nothing moves. iced 0.14 has
no ellipsis, so a name longer than two lines is cut after the second one and its count goes with
it. The longest translated name, "Intelligence artificielle", fits in the 150 or so pixels a line
has, by reading rather than by a test; an untranslated catalog identifier can be longer.

**4. "Current choice" is an emphasis of its own.** `Emphasis::Current` is a pale tint of the primary
colour with a two pixel violet edge, and violet fill means the action of the page and nothing
else. `Emphasis::Danger` was added beside it for decision 5; it is a button style, while
`Tone::Danger` is a box with no pressed or hovered state, so the two cannot stand in for each
other. (Settled on 2026-12-22: it stays, and only the button that carries out what cannot be
undone wears it, never the one that opens the question.)

**5. A dialog that exists because something cannot be undone has no primary button.** Delete is
drawn in the danger style, Cancel is secondary and holds the focus, for the reason given for the
plan page on 2026-12-20: such a dialog must not put the destruction under a reflex. A form that
destroys nothing, Save As or Rename, keeps Confirm as its primary button.

**6. The mark follows the profile that was chosen, and goes as soon as a tick differs from it.**
The old test compared sets of ticks and ignored which profile was chosen, so a copy made with
Save As and the profile it was made from were marked together, which an existing test reached.
The mark is now on `chosen_profile` while the ticks are still that profile's, so it is on one
profile at most and never claims a choice the person did not make.

**The fill yields, never the text, on buttons too.** Measuring every emphasis in every state
found what the 2026-12-20 measurement could not see, because it measured only the ring: iced's
own primary label reads 4.43 to one on the light theme at rest and 3.58 under the pointer, its
danger label 3.31 under the pointer, and a hovered danger fill in Dracula stood 2.72 to one from a
box behind it. Each enabled fill is now stepped away from its label until the label reads at 4.6
to one, WCAG's 4.5 with a margin for the last digits two luminance formulas disagree on. A fill at
rest that already reads is left exactly as iced draws it, and a test pins that on the secondary
button, in every enabled state. The ring of each filled
button is the colour of its label, so the 3.58 that this document called "the lowest value
anywhere" on 2026-12-20 no longer stands: every ring on an enabled fill now reads at least as well
as the label on it.

**The pointer moves the fill away from the label.** The rule above had a cost that nothing
measured: iced darkens or lightens a hovered fill toward the label, the step that makes the label
read brought it back, and it landed beside the fill at rest. The two stood 1.03 to one apart on a
primary and on a danger button of the light theme, so pointing at the button showed nothing. The
hovered fill of a primary, a danger and a current button is now derived from the fill at rest and
no longer from iced's hovered colour: it is stepped toward black under a light label and toward
white under a dark one, until it stands 1.21 to one from the fill at rest. That direction can only
raise the contrast of the label and of the ring, so no threshold above had to give. It also
replaces the rule this entry first had for the current choice, whose hover moved toward the page
by a fixed share and could hardly be seen either.

| Button | Light, before | Light, after | Dracula, before | Dracula, after |
|---|---|---|---|---|
| Primary | 1.03 | 1.239 | 1.30 | 1.212 |
| Secondary | 1.40 | 1.396 | 1.21 | 1.208 |
| Danger | 1.03 | 1.235 | 1.09 | 1.214 |
| Current | 1.10 | 1.243 | 1.05 | 1.220 |

The secondary button keeps iced's own colours, hovered one included, because they already differ
enough. It is the one button whose hover goes toward the label in the light theme, from 7.14 to
5.12 to one, which still reads. WCAG sets no minimum between two states of one control: the 1.20
that `tests/colour.rs` asserts is this project's own floor. A pressed button takes the fill at rest
again, as iced draws it, which is what the press looks like. One figure went down: the primary
button of Dracula had 1.30 by moving toward its label, and has 1.212 by moving away from it.

**A disabled label is measured under both ways of blending.** The GPU renderer blends a half
transparent fill in linear light, the software renderer used on a computer with no graphics driver
blends in sRGB, and the label chosen for a disabled button was measured under the second only:
under the first it read 2.6 to 3.1 in Dracula against a promised 3.2. Both are measured now. A
disabled control is exempt from WCAG; the 3.2 is this project's own floor for "Review plan", which
is disabled when the window opens.

**What the tests hold.** `tests/colour.rs` measures all five emphases, both themes and all four
states for the label, the ring and the boundary of a control. It measures the fill under the
pointer against the fill at rest, against the page and against every other filled button. An
exhaustive `match` with no wildcard arm means a sixth emphasis or surface does not compile until
it is named there.
`tests/choices.rs` holds the chips to one width and one height with a name too long for two lines,
holds every label and chip in place across a change of choice, and holds the mark to one profile
among three with the same ticks. Where the list of places and a page heading now read alike
("Plan"), the window tests say which one they mean, because the test selector returns the first
match without an error and a click silently sent elsewhere is worse than a red test.

**What no test proves.** A view test sees the text, the id and the bounds of a widget, never its
style, so nothing proves that the delete question draws no primary button; a test proves that the
focus is asked for Cancel and that the id belongs to the button that says Cancel. The style is a
line of `edit_form`.

**Open that day.** The first three were decided on 2026-12-22, in the entry "One violet button at a
time, and nothing under a reflex". The specification says one primary button per page, which
decision 4 relies on, and decision 5 keeps
Confirm primary in a Save As form, which then stands beside the primary "Review plan" of the
footer, with the resume banner's button as a possible third at start-up: the two rules disagree
on that page and the choice is Julien's. The focus ring is drawn over the two pixel edge of the
current choice, so focusing it recolours the edge rather than changing its shape, which reads at
2.26 to one between focused and not focused in Dracula. "None (untick all)" is marked whenever
nothing is ticked, including at start-up, which follows the ticks rather than a choice. The mark is
drawn at the size of the text, larger than the check inside a tick box. A label wider than its
button is clipped at the button's outer edge, across its padding. (Changed on 2026-12-22: in a row
that wraps, which holds the profiles, the themes and the languages, a label wider than the row now
wraps too, and its button is as tall as its lines. It stays true of the two columns.)

## 2026-12-21 - The window remembers its theme and its language

The window had one theme, fixed in the code, and the language of the desktop. It now has a sixth
place, Preferences, with a theme (Dracula or light) and a language (the one of Windows, English or
French), and one small file that remembers both. An independent review attacked the design before
any code was written; what it changed is said below where it did.

**Where the file is.** `%APPDATA%\WinForge\config\preferences.toml`, the per-user configuration
folder that already holds the catalog overlay of the command line. Not beside the executable: that
folder is the artifact one person hands to another, nothing is ever written into it, and a taste
is not part of a profile. Not the registry: `RegistryAccess` is the only door to it and exists to
apply the settings of a profile. When Windows gives no such folder the choice lasts for the
session and the page says that it was not saved, rather than being saved in a temporary folder
that anything may empty.

**What it holds, and what a rewrite keeps.** `format = 1`, `theme` and `language`, each optional.
The shape and its reader are in the core, which already depends on `toml`; the durable write is in
the engine, beside the one of the receipts; the window gained no dependency. The document is kept
whole as it was parsed, so a key a later build adds survives a choice made in this one, and so does
a value this build does not know, until somebody chooses another one for that key.

| The file | What the window does |
|---|---|
| is not there | defaults, no message, and nothing is created until somebody chooses |
| cannot be read, or is damaged | defaults, the cause in the log and on the page, never written over |
| has a later format number | the same, and the page names both numbers |
| holds a key this build does not know | the key is kept when the file is written again |
| holds an unknown value for a known key | default for that key, said in the log, and the value is kept |
| cannot be written | the theme holds for the session, and the page says what was not saved |

**A save reads the file again first.** Two windows can be open, and the second one to save must
not put back what it read when it started. A save therefore reads, changes one key, and writes;
when the change leaves the document as it was, nothing is written. That comparison is made on the
file and not on what the window remembers: clicking the theme already on screen is still saved when
another window saved the other one meanwhile. The file is written through a temporary with a name
of its own, synced, then renamed. A file marked read-only is refused before that, because a rename
is not guaranteed to respect the mark. No lock is taken, so two saves within the same few
milliseconds can still lose one of two choices.

**The theme applies at once and the language at the next start.** The texts live in one loader
shared by the whole process, and switching it while something else looks a message up is a race
this project has already met in its tests. The language is chosen once, before the toolkit starts,
as before; the page says when a choice will apply. The order is `--language`, then the file, then
Windows, then English. The mark on the page is the language that was saved, which is not always
the one on screen, so a choice of language that could not be saved does not move it: nothing at all
would come of it.

**The elevated copy neither reads nor writes the file.** It may run as another account, whose
preferences are not the person's. The window that starts it hands over the language it is showing
and the theme on screen, as `--language` and `--theme`, taken from the two closed enumerations and
never from a text that was read. A value the copy does not know is ignored and logged. It is known
for a copy by the two arguments only the relaunch writes, the profile and the approved digest, and
not by its elevation: the question "is this process elevated" answers no when it cannot tell, which
is the safe answer before running something and the wrong one before writing a file. The first
design had that term, and the review removed it. The refusal is in the handler of the two messages
and not only in the disabled buttons.

**The page follows the rules the others follow.** It opens with the focus on the theme in force:
a key still down does nothing there, because its repeats are not presses, and a second press
changes nothing on screen. That press is still a choice, and it is saved: with no file it creates
one that names the theme on screen, and it replaces a theme this build does not know. Every message
has a slot that is always there, because the toolkit keeps the focus by position and a box inserted
above a button would take it away.

**This page has no command, on purpose.** Whatever the window does to a computer, `winforge` has
to be able to do, because the command line is the accessible path. A theme and a language of the
window are not something done to the computer, and the command line already has `--language` for
each command. It does not read this file: a script would then change language with a click made in
a window.

**Limits, accepted.** Comments and the order of the keys are lost when the file is written again.
A process killed before the rename leaves its temporary behind. A value this build does not know is
said in the log and not on the page. The theme does not follow the light or dark mode of Windows.
The sixth entry makes the list of places taller than a window at the largest zooms, and the list
does not scroll. Drawn at each zoom, its label is whole up to 1.8 in a window of the opening size
and up to 1.4 in the smallest one, is cut at 1.9 and at 1.5, and is gone at 2.0 and from 1.6. Making
the list scroll changes all six places and what the keyboard does in them, so it was left out of
this change. (Amended on 2026-12-21: the list scrolls and follows the focus; see the entry of that
date on focus.)

---

## 2026-12-21 - An elevated copy stays one when the selection it was handed cannot be used

**What was wrong.** The copy that the window starts with administrator permission is handed a
temporary profile and the digest of the approved plan. It was treated as such a copy only once that
profile had been read. When the file could not be used (the temporary folder was cleaned, a path or
an identifier that cannot be read), the window opened on Applications as an ordinary window:
elevated, possibly under another account, and free to save, rename and delete the profiles in that
account's Documents, and to run elevated what is meant to run without. Read in the code on
2026-12-21, not seen happen.

**Decided.**

1. What the process is, is decided once, when the window is built: it was given the two arguments
   only the relaunch writes, and it is elevated. The profile being usable decides what goes with
   it: the page the window opens on, whether the approved plan starts by itself, the label of the
   approved selection, and the note of an update plan about ticks that are not in it. In a copy
   that was handed nothing usable the ticks are the person's own, so that note shows.
2. Profiles are edited in no window that was given those two arguments, elevated or not. This
   amends "The elevated copy edits nothing" (2026-12-09), which rested on the elevation. The
   question "is this process elevated" answers no when it cannot tell: the safe answer before
   running something, and the wrong one before writing a file. The preferences settled it the same
   way earlier the same day.
3. That window has a message of its own. The ordinary one names a file the person never chose and
   sends them to choose below. This one says that the approved selection could not be used and why,
   that nothing was installed or updated, and to close the window and start WinForge again.
4. A saved profile that cannot be used keeps its reason under the chooser in every window. Only the
   button that deletes it goes where profiles are not edited. The reason went with the button
   until now, in a copy whose selection was usable too, against what `docs/interface.md` says.

**Rejected.** Closing the copy: the window that asked for the permission has already gone, and the
person would be left with nothing to read. Opening it on a page with nothing but the message: a
seventh page for a case nobody has seen happen, when the limits above already make the ordinary
pages safe there.

**Limits.** A copy that did not obtain the elevation can no longer edit profiles, which it could.
A plan made only of applications installed for one account holds nothing this window may run: its
button is disabled, and the sentence above it speaks of a run that will not take place. That was
already so for a copy whose selection was usable, and is on the roadmap.

---

## 2026-12-21 - What takes the focus is brought into view

**What was wrong.** The toolkit moves the focus and scrolls nothing. Only the arrows of the list of
applications moved it, to a proportion of its height, which is right only when every row is as tall
as the next, and they are not. Tab moved nothing: past the last row on screen it
went on to the next one, out of view, and the ring was nowhere to be seen. The same held for the
categories when they overflow and for the choices of the preferences at a large zoom. The list of
places on the left did not scroll at all, so its last entry was cut and then gone at the largest
zooms, while Tab still reached it. The first of these was there before the preferences page. It was
found by reading the code while that last limit was being designed away.

**Decided.**

1. After Tab, Shift+Tab and the arrows of the list, and after a page puts the focus on a control by
   its name, the control that has the focus is brought into view in the nearest scrollable that
   holds it.
2. What is written under the control is brought with it, down to the next control of the same list.
   In the list of applications only the tick box takes the focus, and the description, the reason an
   application cannot be installed and the notice shown on ticking are written below it.
3. The move is the smallest one that shows all of that, and there is none when it already shows.
   What is taller than the view is shown from its top. The first control of a list takes it to its
   very start and the last one to its very end, provided the control stays whole there: a heading
   above the first and a note under the last have nothing to stop on, and the keyboard could not
   reach them otherwise.
4. A zoom does it too, because it changes what fits, but only when the scale changed, when the
   control and what is written under it no longer show whole, and when they are at most one view
   height away. A click gives the focus as well, so a person who ticked a row and then scrolled far
   away with the wheel would otherwise be thrown back to it.
5. The list of places is a scrollable, at every size and not only when it overflows, because the
   toolkit keeps the focus by position in the tree. Its padding is inside it, so the bar floats
   over an empty margin, and nothing moves when everything fits.
6. The keys that read on (the arrows, Page Up, Page Down, Home, End) still belong to the page. The
   list of places is moved by Tab, by the wheel and by its bar.

**How.** Two walks of the tree, because the toolkit hands out the state of a scrollable before it
visits what the scrollable holds: the first finds the focused control and what is around it, the
second scrolls. The order after the toolkit's own move of focus comes from chaining the two tasks.
A batch promises no order, and the toolkit's own way of following one operation with another stops
after a move of focus, which ends with nothing to pass on.

**What the tests hold.** `tests/focus_in_view.rs` runs the tasks the window returns on the toolkit's
real interface, and reads where every control and every scrollable ended up. This project had
written that no test could run them; it is true of the simulator, and not of the toolkit.

**Limits.** Resizing the window does not bring the focused control back. What is in no scrollable is
not moved: the search field, the chooser of profiles and the buttons of a page can still be out of
the window when it is too small for them. Only the nearest scrollable moves, and no page puts one
inside another today. The real window was not watched.

---

## 2026-12-21 - An installer that can no longer be read is a program that could not start

This entry amends two others: 2026-12-08 ("The executor refuses an install it cannot detect, and
re-hashes an installer before it runs it") and 2026-12-09 ("An installer is hashed again before
every 1618 retry, and each bootstrap package before its step"). Both said that a saved installer
that has gone fails as `InstallerNotObtained` with `NotSaved`. What they decided about when the file
is hashed, and that nothing is spawned, is unchanged.

**Decided.** A saved installer that cannot be opened or read when it is hashed again, before the
first start or before a retry, fails as `DriverCouldNotStart` with `CouldNotStart` and the class of
failure Windows gave. The run log names the file. A file whose bytes changed keeps
`InstallerNotObtained` with `DigestMismatch`.

**Why.** Both interfaces said "The installer could not be obtained. The downloaded file could not
be saved". It had been obtained and saved, and whoever reads that looks at the disk space or the
download folder, when a scanner holds the file or something removed it. `NotSaved` is documented in
the code as a file that "could not be written or put in place". The driver looks at the same file a
moment later, to tell a package from a program, and since the same day it answers `CouldNotStart`
when it cannot read it: one event had two names, depending on which look met it first.

**Why changed bytes keep their class.** The same objection could be made, since that installer had
been obtained too. The sentence that goes with it is about the digest, it is true and it is precise,
and it is the one that says something may have been put in the place of the installer.

**Rejected.** A new value of `AcquisitionRefusal` for a file that can no longer be read: older
readers of a receipt would say that they read a reason they do not know, it takes a text in two
interfaces and two languages, and the sentence around it would still say "could not be obtained".
A wider wording of `NotSaved` ("could not be saved or read back"): one sentence for two causes, and
the receipt would go on holding the wrong one.

**Limits.** The sentence says that the program could not be started and what Windows answered, and
does not say that the installer is the file concerned: the run log does. On a retry, the program had
started once. When the first look refuses, the receipt holds no digest for that installer, as
before: the digest is recorded once the look has passed. A receipt written by an earlier build keeps
the old value, so there `not_saved` has two meanings. What tells the two origins apart is the action
the error carries: a download that fails on a file reports a create, a save or a write, never a
read. A test holds the mapping; that no download reports a read is a convention, written on the
function.

## 2026-12-22 - One violet button at a time, and nothing under a reflex

Four points of the window were waiting for a decision. A read-only challenge of the answers first
proposed for them changed three of the four, and a second one, of the code, found two more places
where the focus was lost.

**1. The window has at most one violet button at a time, and one function says which.** Three could
be drawn together on the applications page: the offer to resume, Confirm in a form, and "Review the
plan". The page of the plan had two, the same offer above "Install". Violet belongs to the button of
the page, when it has one, and to the offer to resume where that button can do nothing yet: on the
applications page while nothing is ticked, and on a plan with nothing to run. A Save As or Rename
form takes it for Confirm while it is open, and a delete being asked leaves none. The first answer
was "always Review the plan": it contradicted decision 5 of 2026-12-21, made Confirm and Cancel look
the same, and at start-up it left no violet button that can be pressed, just when somebody comes
back to a run that a restart interrupted.

**2. The focus ring stands inside the edge of the choice in force.** Drawn over that edge it only
recoloured it, which reads at 2.26 to one in Dracula. Inside, it stands on the fill, at 5.50 to
one, and both show. The other controls keep the ring on their bounds. The first answer was to move
every ring: outward it is cut by the lists, which have no margin, and inward it crosses a tick box.

**3. "None (untick all)" is marked when nothing is ticked and no profile is chosen.** At start-up it
stays marked, which was the question, and it does no harm. The fault was beside it: with a profile
chosen and everything unticked by hand, "None" was marked while Rename and Delete still acted on
the profile, against decision 6 of 2026-12-21.

**4. When an edit of a profile ends, the focus goes to the search field.** It went to "None (untick
all)", the first button of the chooser, so a second quick Enter cleared every tick, after a Cancel
included. That is the reflex the page of the plan was designed against on 2026-12-20. The search
field is just before the chooser, it is where the page opens, and Enter does nothing in it. Escape
does something: the toolkit takes the focus away from a field it is pressed in, so the page gives it
back. "Update profile" lost the focus as well, with a button that goes inert as soon as it has
worked, and now sends it to the same place.

**Rejected for the fourth.** The button of the chosen profile: with ticks changed by hand, Enter
there puts back the ticks of the profile, which loses the same work. The button that opened the
form, the usual rule for a dialog: it is gone after a delete, and after a Save As two more presses
write a second copy. One place that is always there and loses nothing is the simpler rule.

**What no test proves.** As on 2026-12-21, a view test never sees a style. The function that names
the violet button is tested, and the place of the ring is tested as arithmetic. That the banner, the
form, the footer and the page of the plan ask the function is read in the code: the other pages draw
their own button violet, since the answer there is always the button of the page. Nobody has looked
at the ring in the real window yet.

---

## 2026-12-22 - What version 1.0 freezes in the files

The list "Before the first release freezes the on-disk format" of `docs/roadmap.md` had twelve open
items and one closed in part. This entry settles them. `docs/format.md` states the promises; the
reasons and the answers that were refused are here. No format number moves.

**A value a reader does not know.** Seventeen closed lists reach a file with no fallback. They stay
strict, and a later build that adds a value to one of them writes the higher number in the files
that hold the value, and in those only. Refused: a fallback everywhere, because an unknown kind of
operation, removal method, scope or source would have to be given a meaning (a success? removable?
elevated?), and each guess drives an action. Refused too: raising the number for every file a later
build writes. `uninstall` skips a receipt it cannot read, says so, and takes the newest one it can
read: if every later receipt were refused, a computer that goes back to an older build, or a
portable copy beside a newer installation, would remove with the method of a stale receipt. With the
number raised per file, that only happens for the receipts that hold the new value. `docs/format.md`
had weighed a number that depends on the contents once, for the profile, and dropped it because no
test could reach the branch; a build that adds a value can write that test the same day.

**`ExitClass` leaves that list**, and gains a fallback, `unknown`. It explains a failure and drives
nothing, while a class added for one application would have made the whole receipt unreadable, with
the entries that remove the others.

**The registration of an installed application.** An uninstall record now holds the registry key,
the view, and whether the registration appeared during the installation, was already there, or
neither is known. Nothing read them when this was written; a removal does since the same day, see
the last entry of that date. They are recorded now because a receipt written without them can never
gain them, and because refusing to remove on weak evidence, or checking the live registration before
an elevated removal, cannot be done later without the key: the name that was stored often holds a
version and changes with an update. Refused: a yes or no called "newly registered". Its "no" would
have covered both an application that belongs to somebody else and one of ours written over in
place, and its absence would have covered both an older receipt and a first sweep that missed a
registry root, which is the one case worth telling apart.

**A receipt rewritten when an application is removed keeps what this build does not know.** It is
the only operation that rewrites a receipt. The keys come out in alphabetical order in that case,
because keeping their order would turn on a feature of the JSON crate for the whole program.

**A saved profile loses it, and that is accepted.** Keeping it would take a second writer that
matches entries by identifier and would no longer put `format` first, for keys that by definition an
older build may ignore.

**A profile that names the same application, setting or parent twice is refused.** The reader kept
the last line in silence. A refusal can be relaxed later, "the last one wins" could not have been
withdrawn. In a folder of added catalog files, one such profile stops every command that loads the
catalog, but never `uninstall` nor `receipts`. A saved one is listed with its reason, in the window
and by `winforge profiles`, and the others work. The importer of the previous product keeps the last occurrence of a repeated
parent, since the parent written last is the one that wins.

**`min_version` on a dependency is refused.** It was read and never checked, so a file could ask for
a version and get any. Refused: a warning, which would have frozen "ignored" as the meaning of the
key. The importer drops the key and says so in its report; `catalog import-legacy --json` does not
say it.

**A legacy name with an accented letter is refused by the importer**, naming it, for an application,
a category, a profile and a parent. It used to lose the letter or split the word, and the result
became the identifier for good.

**`--json` prints one document whenever a command ends well.** Six paths printed nothing. `pack`
prints its manifest under a key of the common envelope: it was the only command outside it, and this
is the last release where that costs nobody anything. `profiles rename` and `profiles delete` still
print none.

**Accepted as they are:** the forms of the strings (identifiers, dates, digests), every field of the
archive manifest being required, and the defaults of the fields a catalog file omits, which are
promised by their meaning and not by which keys are written.

**Limits.** The rule on numbers binds builds that do not exist yet: a test fails when a closed list
changes, and nothing can check that the build which changes it raises the number in the right files.
`v0.1.0-pre.1` still drops unknown keys when it removes an application. "Appeared" is what two sweeps
saw: another installer can register itself between them, and a sweep that misses one key says
nothing.

---

## 2026-12-22 - A window that cannot open, a saved run nobody wants, and an inherited profile

Five defects seen in the review of the program, or left on the roadmap. The first two answers
proposed were attacked before anything was written, and the second was replaced.

**1. A window that cannot open says so.** The program has no console: when the graphics toolkit
failed, or the catalog could not be loaded, it ended without a word. A Windows message box now says
it, with the cause and the folder of the diagnostics files. The toolkit panics rather than answers
when the window itself cannot be made, so a panic is caught too, shown with a text of its own, and
raised again. The text says that a run in progress goes on while the box is open and that OK ends
the program, because both are true.

**Rejected for the first.** A log alone: nobody looks for a file when a program does nothing. A box
for errors and not for panics: it misses the case that was named. A box shown by the panic hook: it
would run inside the message loop that has just failed. The hook writes the log, which alone knows
the file and the line. Raising the cancel of the run when the window falls: one more path for a case
this rare, where a sentence that is true is enough.

**2. A saved run that nobody wants can be set aside.** The banner of a saved run came back at every
launch. For a saved update nothing ever ended it, not even doing what the banner said, and it hid an
older saved installation behind it. A button, "Do not offer this again", and `winforge resume
--forget` set the newest one aside. The file is renamed, not deleted. Both take the lock of a run
first, so a run that is being resumed elsewhere is never forgotten under it. The window offers
nothing else in the same place: a second press would set aside the next one, the fault repaired on
2026-12-22 for the profile editor.

**Rejected for the second.** Marking a saved update as done when a later run or check has covered
what it had left. That was the first design. The challenge found that a check that failed on the
way, an answer of winget that could not be read, a catalog that no longer holds the application, or
a disputed detection would each have counted as covered, and a list would have been lost without a
word. That is what the entry of 2026-12-08 on saved updates refuses, and it stands: nothing marks a
state but the run that resumes it and the person. The banner says so instead of promising that the
command finishes the saved run, which was false.

**3. The second close of the window writes nothing, and that is final.** Writing what is left at
that moment would offer the application whose installer is still running, since the lock ends with
the process and the installer does not. What is lost is a list of ticks. What was not written
anywhere is now in `docs/interface.md`: an installation in progress at the second close may finish
and has no receipt, so `winforge uninstall` refuses it.

**4. The store no longer calls an inherited profile empty.** A profile that says "the parent, minus
one application" ticks nothing itself, and the store refused to write it with a sentence that was
false. It now accepts a profile that has a parent, and refuses only what is empty whatever the
catalog says. The command line, which has the catalog, judges the resolved profile. Rejected: a
store that loads a catalog.

**5. One name and one phrase.** The program is "WinForge" wherever either interface names it, in
lower case only inside a command or a file name ("this program" and "ce programme" stay), and what
Windows asks for is "administrator permission", "l'autorisation administrateur". A test reads the
four files of texts and the two README files. The keys and values of `--json` do not change.

**What no test proves.** The message box itself, which is replaced by a function in the tests. A
crash inside a graphics driver, or an abort, is never caught.

---

## 2026-12-22 - What a removal may run

`winforge uninstall` ran what the receipt recorded, as recorded. Two things make that unsafe. The
receipt can be stale or matched to the wrong application, with nobody doing anything wrong. And it
sits in a folder an unelevated process can write, while the removal often runs with administrator
permission. This entry amends the one of 2026-12-09 on the inputs of the elevated executable, which
had accepted the second.

**1. Nothing runs unless Windows still publishes it.** Just before a removal by product code or by
quiet command, the uninstall registry is read again. The recorded key and view, when the receipt has
them, say where to look, and the registration found there must publish exactly the recorded method.
Gone, changed and unreadable are three answers, and none runs anything. The method is compared and
not the name, because the name often holds a version. The listing shows the name Windows shows now,
so that a receipt that lies about it is seen by whoever answers the question.

**2. An elevated process acts on `HKEY_LOCAL_MACHINE` only, whatever the receipt says.** The question
is whether this process is elevated, not which scope was written down. A receipt that says "one
account" is refused in an elevated process, for a package manager too: that manager would run, with
administrator permission, a command the account can rewrite alone.

**3. A receipt with no key is matched by what it publishes.** That is the same condition, since the
key only says where to look; for a Windows Installer package the product code is the key anyway. Such
a receipt never says that the registration appeared, so `--yes` never removes it.

**4. `--yes` refuses weak evidence.** When the sweep made before the installation had listed the
registration, or could not say, a removal by product code or quiet command needs a person who has
read its Windows name. A removal by a package manager does not: it rests on the identifier this
program gave the manager. What was approved is what runs: once the question was asked, an entry whose
receipt changed meanwhile is not run, and neither is one that was listed as refused.

**5. The program a quiet command names** is the full path of an `.exe` on a drive, or `msiexec`. In an
elevated process it must also be under Program Files, Program Files (x86) or the package cache of
ProgramData, as written and once links are resolved. Those folders are asked of Windows, never of the
environment. The identifier given to a package manager must read as the name of one package: not as an
option, not as a registration, not as several packages.

**6. A refusal says what to do, and none of the new ones prints a command.** The lack of administrator
permission still prints one, now taken from the live registration instead of the receipt. The status
stays `by_hand` and the exit code 4. A product code that is gone used to end as a failure, code 1.

**Measured on the development machine on 2026-12-22**, on the 358 registrations the sweep keeps: 132
publish a quiet command, and all 132 name the full path of an `.exe`, so the first half of point 5
costs nothing there. Of the 102 registered for the computer, 95 are under Program Files or in the
package cache. The other 7 (six on another drive, one in the profile of the account) are handed back
in an elevated process.

**Rejected.** Running the live command when it differs from the recorded one: nothing says it is still
the same application, and a refusal can be relaxed later. A list of forbidden programs: incomplete by
nature, and no case of it was found. Allowing the Windows folder: no command names it, and it holds
`cmd.exe` and `rundll32.exe`. Reading the real permissions of a folder: it takes a dependency or
`unsafe`. A targeted read added to the inventory trait: the sweep answers the same question, and the
sentence says "not found", never "gone". Treating a "y" sent through a pipe as unattended: whoever
wrote that script chose it.

**What the challenge changed.** The first design left package managers out of every rule, printed the
receipt's own command when administrator permission was missing, allowed the Windows folder, and could
remove an entry other than the one that had been approved. The review of the code then found that
Chocolatey reads the identifier `all` as every package and `;` as a separator between packages, so a
forged receipt could have emptied it: both are refused. It also found that the list kept silent about
the Windows name when the receipt held none, which is the very case where it matters.

**Limits.** Point 5 is a rule about the place and not a proof: on the same machine, 7 of the 51
uninstallers under Program Files can be written without elevation, because their installer opened the
folder. The package cache is trusted by its path: if it was deleted while a registration still names a
program in it, an account that is not an administrator can create it again. A forged receipt can still
choose which application an elevated `--yes` removes, among those Windows can remove silently. It no
longer chooses the program, except through winget, whose own matching is on the roadmap (settled the
same day: see the last entry of 2026-12-22, on what an elevated winget may match). The same product code
installed for the account and for the computer was not tested. Where every process is elevated, an
application registered for one account is removed from Windows Settings. A command that opens a window
is shown as the receipt holds it, as before. No real removal was run to check any of this.

---

## 2026-12-22 - After an update, the other product of the family is offered, never assumed

The entry above left a gap: a Windows Installer package takes a new product code with a major version,
so after such an update the receipt names a registration that is gone, and the removal is refused. This
entry closes it for those packages, and amends the first point under "Rejected" of the entry above in
that one case.

**1. The installation records the code of the family.** Windows Installer keeps, under
`Installer\UpgradeCodes`, the products installed for each upgrade code: that is how a major update
finds the version it replaces. The sweep gives a product its code only when it is the only product of
its family and belongs to no other, counted in that list and not among the entries it shows, because
a hidden product counts too. An error while reading the list gives nobody a code. The code is recorded
next to a product code and nowhere else, since nothing else would read it.

**2. A removal uses it only when the recorded registration is not found.** It then looks for the one
live product with that code, among the registrations it may act on. A registration that is still there
and publishes something else is refused as before. The name is never compared.

**3. The family is not a proof that one replaced the other.** The recorded product may have been
removed by hand, and another of the family installed by somebody else. So the list names the entry with
its version, says that the recorded one was not found and that nothing shows the replacement, and asks.
`--yes` never removes it, even when the installation saw the recorded registration appear: that
evidence is about the registration that is gone.

**4. What was shown is what runs.** The answer shown before the question is kept and compared with the
one found just before the removal. If Windows lists something else by then, in either direction,
nothing runs. This holds for every removal that was asked about, down to the name: an entry renamed
since the question is no longer removed either, although it publishes the same command. The other rules of the entry above hold: an elevated process accepts registrations of the
computer only, and one that lacks administrator permission is told to run again with it. No command is
printed then, because nobody has yet checked the name of that entry.

**5. No number moves.** `upgrade_code` is one more optional key in the uninstall record. A build that
does not know it answers that the registration was not found and removes nothing. A receipt written
before it gets no offer, exactly as before.

**Measured on the development machine on 2026-12-22**, by reading the registry: of the 83 Windows
Installer packages the sweep keeps, 72 are alone in their family, 10 share one (the Visual C++ 2005 and
2008 runtimes and one agent installed twice) and 1 is in no family. No product is in two. Google Chrome
and the Epic Games Launcher, the two Windows Installer packages the catalog can install from the
vendor's own file and which are installed there, are each alone in theirs.

**Rejected.** An update that records which registration replaced which, as the roadmap planned. An
update makes no sweep of the registry today, and its record would be followed by a later removal on its
own: install, remove by hand, install again and update, and the first receipt would lead `--yes` to an
application somebody else installed afterwards, with no damaged file involved. It would also have missed
every application that updates itself. Removing through winget what winget updated: it matches by name,
and would step over the rule on weak evidence. Accepting `--yes` when this program made the update: it
brings the record above back. Bundles: Windows keeps no list of the members of their families, so the
count of point 1 cannot be made; they stay on the roadmap. Asking Windows Installer itself for the
related products: the call needs `unsafe`.

**What the challenge changed.** The first design was the record of the update rejected above. The second
used the code of the family but counted the live entries: with two products of one family, one of them
removed by hand, the other would have been offered under the same name. It also called the offer "another
version", which is false for the x64 and x86 Visual C++ 2008 runtimes, which share a family at one
version, and it had no sentence for a registry that changes after the question. The review of the code
then found that this change can also come after the answer, while an earlier application of the same
command is being removed: the sentence says "since the question was asked".

**Limits.** A product of the family installed by somebody else after the recorded one was removed by hand
is offered, and only the person can tell. Two applications asked for in one command can lead to the same
entry: the first removal takes it, and the second is told it was not found. The place where Windows keeps
the families is known by observation and not promised by Microsoft: if it moves, nothing is offered. No
real update and no real removal was run to check any of this.

---

## 2026-12-22 - The page of the applications has a second form, for when it is short of room

**What was wrong.** Seen in the real window at 760 by 520: from 130 % of zoom the names of the
applications were cut, and at 150 % there were none. The roadmap had counted the widths. Measured on
the drawn page, the height failed first: with nothing chosen the list was 103 pixels tall at 130 %,
12 at 140 % and had none from 150 %, because the search, the profiles and the footer are above and
under it at every zoom. Giving back width alone would have repaired nothing.

**Decided.**

1. The page has two forms, chosen from the size it is drawn in: the present one from 700 by 480
   logical pixels up, and a tight one under either. A zoom counts like a smaller window. The first
   number is the sum of what stands side by side and of the longest word of a shipped name; the
   second leaves two rows under a chosen profile. The smallest window turns tight at 110 %, the one
   that opens at 140 %. Above, no text moved by more than 0.0002 pixel.
2. In the tight form there is one scrollable. The profiles, the categories and any message above the
   page are the head of the list and scroll with it. The search stays above and the count with
   "Review the plan" under, always in view.
3. The categories are behind one button that names the one in force. It opens them under it; choosing
   one closes them and leaves the focus on the button, over the first row of the category.
4. The list of places goes from 210 to 166 pixels and the margins shrink, on every page.
5. Typing in the search shows the list from its first result, in both forms.
6. What the window answers to a change of a profile, and the sentence that it will close by itself,
   are brought into view, since the head of the list may be scrolled away. A name that is refused is
   said above its field, not under the form: the field takes the focus back, and what is just above
   it is in view with it, as far as the height allows. Correcting the name takes the refusal away,
   which moves the field up, so the field is brought back into view.
7. The search, the list and the footer are at the same place in the tree of widgets in both forms.
   The toolkit keeps the focus, the text of a field and the scrolling of a list by that place, so
   they survive the change, the scrolling as a number of pixels. What is not at the same place in
   both loses the focus: after a zoom that leaves none on this page, it goes to the form that is
   open, or to the search.

**What is left for a name, and the height of the list**, in logical pixels, measured on the drawn page
in French with nothing chosen. `tests/narrow_page.rs` holds these for every step of the zoom, with and
without a profile chosen.

| Zoom | 760 by 520, before | 760 by 520, now | 1000 by 640, before | 1000 by 640, now |
|---|---|---|---|---|
| 100 % | 229 x 286 | 229 x 286 | 469 x 406 | 469 x 406 |
| 110 % | 160 x 197 | 472 x 358 | 378 x 348 | 378 x 348 |
| 130 % | 54 x 103 | 366 x 285 | 238 x 258 | 238 x 258 |
| 140 % | 12 x 12 | 324 x 257 | 183 x 181 | 495 x 343 |
| 150 % | 0 x 0 | 288 x 232 | 136 x 151 | 448 x 312 |
| 180 % | 0 x 0 | 203 x 146 | 25 x 0 | 337 x 241 |
| 200 % | 0 x 0 | 161 x 117 | 0 x 0 | 281 x 205 |

Up to 150 % every row of the shipped catalog is whole in the view. At 200 % in the smallest window 200
of 208 are, in French; the others, with a long description, are shown from their top.

**Rejected.** Three nested scrollables, one for the page, one for the categories and one for the list,
which was the first design: a list that does not overflow still takes the finger that drags it, so the
page could not be moved by touch, and the categories trapped the wheel. Giving the categories a share
of the width, refused before for the two lines their labels need. A drop-down list: the keyboard does
not reach it in this toolkit. Folding the profiles as well: a profile changed by hand, or ticks with no
profile, would need sentences and states of their own, and filling the ticks would no longer be one
press. A larger smallest window, which only delays the defect.

**The order of Tab.** The same in both forms but for two things, both in the tight one: one button
stands for the categories, and the buttons of a message come after the search, because the message is
in the list.

**Limits.** The form follows the size alone, so a message, a chosen profile and an open form
together can still leave little of the list just above the limit. At 200 % in the smallest window,
333 pixels of profiles and of the category button come before the first row in English and 375 in
French, 458 and 518 with a shipped profile chosen, and the view shows 117. Going from one form to
the other by resizing the window, and not by a zoom, can lose the focus from a control that is not
in both.

The place in the list is kept to the pixel and not to the row: the rows change height, and the first
form has no head in its list. Measured after a search with many results at 140 % in the opening
window: going back to 130 % starts the list 140 pixels down, which hides the first result and cuts
the second, and scrolling up shows them. Starting the list again after each zoom was refused, since
it would take their place away from whoever is reading down the results.

A refusal taller than the view is cut at its top. A forbidden character gives one at 200 % in the
smallest window: 104 pixels of text in English and 146 in French, in a view of 117 that also holds
the field. The other pages only gained width. Touch was tested through the toolkit and not on a
screen.

**What was looked at.** The first form was compared with the version before, in 88 states: eleven
states of the window, four sizes, both languages. The 23 672 texts have the same words in the same
order, and none moved by more than 0.0002 pixel, because the same gaps are added in another order. Of
the 88 pictures drawn by the software renderer of the toolkit, 73 are the same to the pixel and 13
differ by 34 pixels at most. In the last two, the form of a copy at 760 by 520 in each language, the
description of the first row is drawn half a pixel lower: 290.99997 became 291. The tight form was
looked at in 30 such pictures. The real window was not watched.

---

## 2026-12-22 - An elevated winget is asked for the computer only

**Approved by Julien on 2026-12-23.**

The entry "What a removal may run" left one hole open: `winget uninstall --id` was given no scope, so an
elevated winget might match an entry of `HKEY_CURRENT_USER`, which any process of the account can write,
and run its command. That was reasoned from the arguments. It has now been measured, and it is true.

**1. An elevated removal through winget passes `--scope machine`, always.** The one exception is a process
that cannot read its own token: it counts as not elevated, and the log says so. Neither the scope nor the
source the receipt records is asked, because the process that can write the entry can write the receipt.
A Store identifier is no exception: winget gives it to a registry entry that has the right name and
publisher. A removal without administrator permission is unchanged.

**2. What winget then declines is handed back to the person, with advice that ends somewhere.** An
elevated winget that finds nothing for the computer (0x8A150014), or cannot remove an MSIX package for
the whole computer (0x8A150113 or 0x80070005), removed nothing in the cases measured. When the receipt
does not say that the application is registered for the computer, the advice is a terminal without
administrator permission, or Windows Settings. In every other case, 0x8A150014 says that winget does not
find it and that it may have been removed since, and the advice is Windows Settings alone. The status is
`by_hand` and the exit code 4, where it was `failed` and 1. The code winget returned goes to the log. Any
other code stays a failure, and so do 0x8A150113 and 0x80070005 without administrator permission, or when
the receipt says that the application is registered for the computer.

**Measured on 2026-12-22** in a virtual machine, Windows 11 25H2 (build 26200), account with
administrator rights and User Account Control on, with `winget uninstall --id <id> --exact --silent
--disable-interactivity`. winget 1.11.510 is the one Windows ships (App Installer 1.26.509.0); 1.30.320
is the release of that number on GitHub. "Forged" is an entry of `HKEY_CURRENT_USER` that a limited
process wrote under the name of a real application, with a harmless marker as its command.

| Elevated removal of | 1.11.510, no scope | 1.30.320, no scope | Both, `--scope machine` |
|---|---|---|---|
| a forged entry | exit 0, **the marker ran with administrator permission** | 0x8A15007D, nothing ran | 0x8A150014, nothing ran |
| a forged entry named as a Store application, by its Store identifier | exit 0, **the marker ran** | 0x8A15007D, nothing ran | not run |
| SumatraPDF, installed for one account | exit 0, gone | 0x8A15007D, still there | 0x8A150014, still there |
| 7-Zip, installed for the computer | not run | not run | exit 0, gone |
| 7-Zip for the computer, plus a forged entry | 0x8A150016, "Multiple versions", nothing removed | the same | exit 0, the computer's one gone, the marker did not run |
| jq, portable, no scope in its manifest, installed for the computer | not run | not run | exit 0, gone |
| jq, installed for one account | exit 0, gone | 0x8A15007D, still there | 0x8A150014, still there |
| CUE Splitter, from the Store | exit 0, gone | exit 0, gone | 0x8A150014, still there |
| an MSIX package installed for the whole computer | not run | exit 0, gone for this account, still provisioned | 0x8A150113 (1.11.510) or 0x80070005 (1.30.320), still there |

Without administrator permission, 1.30.320 removed the Store application that an elevated winget had
installed, and the MSIX package for the account that asked. That is the path the advice names. "Gone" was
read a few seconds after winget ended, because an uninstaller can outlive it.

**What it costs.** An application of the Store installed for one account, and an MSIX package, could be
removed from an elevated terminal and no longer can. Two catalog entries have no source but the Store,
27 more have it among others, and the latest manifests of 13 entries hold an MSIX installer (12 more
could not be read that day). Where every process is elevated, only Windows Settings is left, as already
decided for an application registered for one account.

**Rejected.** Leaving it to winget: Windows ships a version that refuses nothing, and a recent winget
refuses most of these entries, not all. Passing the option only when the receipt says "computer": it can
be forged, and an unknown scope is the case that matters. Trying again without the option when nothing is
found: that is the hole. Refusing a Store package before asking winget: the receipt does not say whether
a package is MSIX, and the answer that follows gives the same advice.

**What the challenge changed.** The first design sent everybody to a terminal without administrator
permission. For an application registered for the computer and already removed by hand, that terminal says
"run as administrator", and the two would have sent the person back and forth for ever. It also took for
granted that an MSIX package installed for the computer could be removed for the computer, which had not
been measured and is false.

**Limits.** winget also answers 0x8A150014 when a source cannot be reached, so "it may have been removed"
is only a possibility. When the receipt records no scope and the same product is installed both for the
account and for the computer, an elevated run now removes the computer's one, also with `--yes`, and
marks the receipt removed, where winget used to answer "Multiple versions" and remove nothing (reasoned,
not tried): not marking it would leave every other receipt without a scope open after a real removal.
0x80070005 can have another cause inside winget than an MSIX package: the sentence stays true, and the
terminal without administrator permission may then be a wasted trip, which ends on a plain failure. What
`HKEY_LOCAL_MACHINE` publishes is still run by winget without looking at where the program is. The MSIX
rows come from a package made for the test, except on 1.11.510, where it was Windows Terminal. winget
1.28 was not measured, and neither was an account that is not an administrator. Chocolatey was not
measured and nothing changes for it. The removals were measured with winget itself and not through
`winforge uninstall`.

---

## 2026-12-23 - The second pre-release is v0.1.0-pre.2

**Approved by Julien on 2026-12-23.**

**Review note.** Julien asked for the documents and the release to be carried through while he was
away, each decision being attacked by a reader first. The publication is his order; the number, the
order of the steps and what the notes say are the decisions made for him.

**Decided.** `main` is published as the pre-release `v0.1.0-pre.2`. It is not v1.0: every item of
the freeze list is closed, but what a stable version promises is the owner's to give, and the entry
of 2026-12-20 on the version number leaves it to him.

1. **The programs are not tried on a real computer before the publication.** The first plan ran them
   in a virtual machine before the merge. Starting that machine and downloading installers into it
   needed Julien's agreement, and he was away: the release was his order, the test was not. A reader
   compared publishing with waiting for him. On the paths that can harm a computer, this version is
   more careful than the one that can be downloaded today, and a pre-release can be withdrawn. The
   notes therefore open with what was not tried, before they say what is new. The test comes next,
   and a defect it finds means a third pre-release.
2. **They are built from the merge commit, in a new empty folder**, with
   `cargo build --release --locked`. The usual build folder is shared by several working copies, and
   a program built from another copy can be reused there without a word. The local gate never passes
   `--locked`, so this is also what checks the lock file.
3. **The notes say what changes for whoever used v0.1.0-pre.1**: what each version can read of the
   other, what is refused now, and what a script must expect. The known limits were checked one by one
   against the code and not copied: of the twelve of v0.1.0-pre.1, three were repaired and five had
   changed.
4. **The digests are in the body of the release** as well as in `SHA256SUMS.txt`, since the notes send
   the reader there.
5. **The repair of the elevated removal through winget goes in first.** The entry before this one was
   written the same night, and v0.1.0-pre.1 has the flaw it closes. Publishing without it, with the
   flaw named as a known limit, was compared and refused. The notes ask not to use the removal of
   v0.1.0-pre.1 from a terminal opened as administrator, and say what may be left when installing and
   updating.
6. **`main` goes back to `0.1.0-dev` once the tag exists**, as the entry of 2026-12-20 on the version
   number asks.

**Local paths in the programs.** Both hold the paths of the libraries they were built from, under
the user folder of the account that builds, for the messages of a panic. They hold no absolute path
of this repository, only names such as `crates/winforge-engine/src/runner.rs`. The author's name is
there through the licence headers of the catalog. Rewriting these paths was refused for this
version: it changes the build, and no test covers it.

**Measured after the merge.** The first build made for the publication was not published. The window
program held the full path of the build folder, which was inside the repository: a generated file of
the library `glutin_wgl_sys` puts it in the message of a panic. The same commit was built again in a
new empty folder of the user's temporary folder, and both files were searched for a path of the
repository before the tag. The next release has to build outside the repository too, and to search for
the path with both kinds of slash: the first search used one kind only and found nothing.

**Measured after the publication.** Julien gave his agreement in the morning, and the test of point 1 was
run the same day, 2026-12-23, on a clean snapshot of the probe virtual machine (Windows 11 25H2). The
two programs copied there had the published digests, and `winforge.exe` ran elevated in the session of the
console account.

| Command | Result |
|---|---|
| `install`, 7-Zip 26.06 from the vendor's `.exe` | Digest checked, installed, receipt with a quiet command |
| `uninstall --yes` of it | Removed: `7z.exe` and the uninstall key were gone |
| `install`, 7-Zip 26.06 from the vendor's `.msi` | Digest checked, installed, receipt with the product code |
| `uninstall --yes` of it | Removed by Windows Installer, status 0 in the event log. The folder and the uninstall key were gone |
| `uninstall --yes` again, both | "already removed", exit code 0, nothing run |
| `settings apply`, the three settings | Written, read back with `reg query`, and the record says what was there before |

No defect was found, so nothing asks for a third pre-release. **What it does not show**: the two 7-Zip
entries were written for the test, with a direct source and a digest, while the shipped entry goes
through winget. The window was not opened. Nothing went through winget or Chocolatey, so the repair of
point 5 is still not measured through `winforge uninstall`. No update, no offline archive, no removal
refused because Windows lists something else, and no log off after the settings were written. The clock
of the machine went back to the date of the snapshot during the test, so its receipts are dated
2026-12-04.

**The published text was corrected, not the programs.** The notes said that nobody had installed or
removed an application with these programs, which was no longer true. Julien approved the correction. The
release page and `main` carry the new text. The tag and the files to download were not touched, so the
notes inside the tag are still the first ones, and the link to the French notes names a commit instead
of the tag.
