# The on-disk format

[Francais](fr/format.md)

This page says what shape each file this program writes has, which numbers each reader accepts,
and what is deliberately not promised about them. It is a reference, not a migration guide:
nothing here converts a file from one of these formats to another, and nothing is planned before
v1.0.

## Where the freeze stands today

The format is **not frozen yet**: it freezes the day v1.0 is published. The conditions that had to
be met first are the list under "Before the first release freezes the on-disk format" in
`docs/roadmap.md`. That list says how many of its items are still open; this page does not
repeat the count, because a count written in two places drifts in one of them.

Two builds are published, both pre-releases: `v0.1.0-pre.1`, of 2026-12-09, and `v0.1.0-pre.2`, of
2026-12-23. Neither promises anything about these formats: they may change in a later version
without any migration, and no upgrade path is promised to the next version. The notes of
`v0.1.0-pre.1` say so in the published release body, not only in this repository. They name the
profile, the receipts, the resume state and the configuration; the archive manifest is not in their
list, although that build writes one, and that build wrote no configuration file at all: the
window's preferences, in the table below, are the first one, and `v0.1.0-pre.2` is the first
published build that writes them. So a file written by a published build is read by a later build
when the numbers below allow it, and nothing promises that it will be. The other way round,
`v0.1.0-pre.1` reads profiles in format 1 only, so it refuses a profile stamped 2.

## Every numbered shape, and what its reader accepts

This table covers the shapes that **carry a format number**. It is not every file this program
writes: the temporary beside each file written through the durable helper, which is a receipt, a resume
state and a settings record, the taken-up marker that supersedes a resume state or sets it aside, `run.lock` in the
receipts folder, the temporary a profile store writes when it overwrites a profile, and the
per-application log files carry no number and have no reader, and the log files' paths are frozen
as paths rather than as a shape. The temporary of the window's preferences is on that list too, and
so are the temporary of an archive manifest (`artifacts/manifest.json.tmp`), the `.part` file a
download is written to, and the diagnostics files of the window and the command line, under `logs`
in the per-user data folder, at most one per process. Several of those are named by a pattern rather
than by a name: a diagnostics file is `<front>-<UTC stamp>-<pid>.log`, a `.part` file takes the name
of the file being downloaded, the profile store's is `profile.toml.<pid>-<millis>.tmp`, built from
the process and the clock, the preferences' is `preferences.toml.<pid>-<millis>.tmp`, built the same
way, and the per-application log files carry the plan and the application. A pattern can be frozen,
but not the way a name is, and this page says so rather than listing a name nobody can predict.

Every format constant declared under `crates/*/src` is named on this page, and a guard asserts that
rather than a reader believing it: `crates/winforge-cli/tests/documented_formats.rs` fails when a
constant is added to the code and not named on this page, and fails on its own count when it is not
named in the French mirror. What it checks is that the name appears, not that the row is right: a
row saying the wrong thing about a constant it names is a defect no guard here catches.

That guard was written on 2026-12-15 because this page had been wrong for a day without anything
noticing. The settings work landed three constants and two shapes with no row at all, while the
sentence that stood here claimed no other constant existed. The page was in fact further from
true than that: it had never named any of the eleven constants, so the guard failed on all eleven
the first time it ran, and naming them is part of what fixed it. A sentence of the shape that
stood here can only ever be true on the day somebody writes it.

A format number is the first thing read, before the body, so a file from a build this one does
not understand is refused for its number rather than for its contents: the JSON readers answer a
format refusal naming the numbers, the TOML reader of the catalog and the profiles answers one too,
and the reader of the window's preferences answers a refusal of its own, because the window words
that case differently from a damaged file.

| Shape | File | Number it writes | What the reader accepts | Where the check is |
|---|---|---|---|---|
| Receipt | `receipts/<plan id>.json` | 2 (`RECEIPT_FORMAT`) | 2 only, read as `MIN_RECEIPT_FORMAT..=RECEIPT_FORMAT`, both 2 | `winforge-engine/src/receipts.rs`, `read_receipt` |
| Resume state | `receipts/<plan id>.resume.json` | 1 (`RESUME_FORMAT`) | 1 only, read as `MIN_RESUME_FORMAT..=RESUME_FORMAT`, both 1 | `winforge-engine/src/receipts.rs`, `read_resume` |
| Catalog application | `<catalog root>/apps/<id>.toml` | 1 (`APPLICATION_FORMAT`), and the field is optional | 1 only, or no field at all; 0 and anything above 1 are refused | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Catalog profile | `<catalog root>/profiles/<name>.toml`, keyed by the name the file declares | 2 (`PROFILE_FORMAT`), and the field is optional | 1 and 2, or no field at all; 0 and anything above 2 are refused | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Saved or portable profile | `profile.toml`, beside the executable, in an archive and in each folder of the saved-profile store; `save-profile` writes it to the file it is given, or as `profile.toml` in the folder it is given | 2 (`PROFILE_FORMAT` again, the same constant) | the same two numbers, and this file carries no header | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Catalog setting | `<catalog root>/settings/<id>.toml` | 1 (`SETTING_FORMAT`), and the field is optional | same rule as an application file | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Settings record | `settings-records/<plan id>.json` | 1 (`SETTINGS_RECORD_FORMAT`) | 1 only, read as `MIN_SETTINGS_RECORD_FORMAT..=SETTINGS_RECORD_FORMAT`, both 1 | `winforge-engine/src/settings.rs`, `read_settings_record` |
| Window preferences | `%APPDATA%\WinForge\config\preferences.toml` | 1 (`PREFERENCES_FORMAT`), and the field is optional | 1 only, or no field at all; 0 and anything above 1 are refused | `winforge-core/src/preferences.rs`, `read_preferences` |
| Archive manifest | `artifacts/manifest.json` | 1 (`MANIFEST_FORMAT`) | 1 only, read as `MIN_MANIFEST_FORMAT..=MANIFEST_FORMAT`, both 1 | `winforge-engine/src/archive.rs`, `read_manifest` |
| Machine-readable output | standard output, under `--json` | 1 for every shape but one, 2 for `removals` | nothing in this program reads it back | `winforge-cli/src/session.rs`, `JsonShape::format` |

These are worth reading twice.

**A missing number is format 1 (`OLDEST_FILE_FORMAT`), for the TOML files only.** A person writing a catalog file or a
profile by hand does not have to stamp it, and the program stamps it when it creates or updates one.
The JSON files have no such leniency: a receipt, a resume state or a manifest with no `format` field
is refused.

**The receipt's floor is 2, not 1.** The number had already been raised once before anything was
published, so no receipt in format 1 can exist. Every other shape still has 1 as its floor.

**The machine-readable output is the only numbered shape this program never reads back.** Its
number is for whoever parses it, and one of its fifteen shapes has already been raised:
`removals` went to 2 when its payload changed from a list to an object while keeping its key,
so that a reader checking the number could not read the old shape as the new one. Three numbers in
the whole table have ever moved: the receipt's, that one, and the profile's.

**The profile's number went to 2 because a profile can name settings.** A profile this build
writes can carry a list of settings, and a build that reads format 1 only would read such a file
as a profile that names none: it would install the applications, apply nothing, and say nothing
about it. The number turns that silence into a refusal. It was raised in one step rather than per
file, so every profile this build creates or updates is stamped 2 whether it names a setting or not.
A rename is the exception: it keeps the number the file had, or its absence. A number that depended
on the contents was weighed and dropped for that change: on the day it would have been written,
nothing in the program could produce a profile naming a setting, so the branch that writes 2 had no
test that could reach it. It is the rule for a new value, below.

**What a number promises, decided on 2026-12-16.** It promises that a reader who knows the
number will not get a wrong answer: not a wrong value, and not silence about something it was
asked to act on. It does not promise an inventory of keys. A shape that gains a field which a
reader of the previous number ignores harmlessly therefore keeps its number, while a key that
is renamed, retyped, removed or given another meaning raises it, and so does a field an older
reader would have had to act on, which is why the profile's number moved. For the
machine-readable output this puts an obligation on the reader, and it is written here because
nothing else states it: **a reader of `--json` must ignore keys it does not know.** The number
tells it what the keys it recognises mean, and nothing at all about whether others are there.

**A value a reader does not know, decided on 2026-12-22.** Seventeen of the closed lists a file can
hold (what an entry did, how an application is removed, which registry view, which kind of source)
have no fallback: a reader refuses the whole file when it meets a value it does not know, because
most of them drive an action, and an action chosen on a guess is worse than a refusal. So that the
refusal names the format rather than a parsing detail, a build that adds a value to such a list
writes the higher number, **and only in a file that holds the new value**. Every other file keeps
the number older builds read, and a rewrite never lowers a number. A list that has a fallback is
read whatever it holds, and a new value there raises nothing.
`crates/winforge-core/tests/frozen_variants.rs` holds the seventeen with the numbers they depend on,
and fails when one changes. The refusal has a cost, which is known: a build that cannot read the
newest receipt of an application says so on a line of its own, then works from the newest one it can
read.

**What `--json` promises.** A command that ends well prints exactly one document, in an envelope of
two keys: `format`, and one key that names the payload. `profiles rename` and `profiles delete`
print none today. `install` and `update` answer `run`, or `plan` when nothing was run, and `resume`
answers `run`, `plan` or `states` according to what it found, so a script looks at which key is
there. A third key, `unreadable`, names the files of the receipts folder that could not be read, on
the commands whose answer is about that folder. Each entry holds a `path` and a `cause`, whose
`kind` is `io`, `json`, `receipt_format`, `resume_format` or `other`. An `io` cause also holds
`io_kind`: `not_found`, `permission_denied`, `in_use` when another program holds the file,
`invalid_data` when it is not text, or `other`. A `detail`, where a cause has one, is a message to
show and not something to branch on. A receipt, a resume state, a settings record and a manifest
carry their own `format` inside the envelope: that one is the number of the file, and the two move
separately. **A known key can hold a value the reader does not know**, and no number says so: a
script treats it as unknown, which for the outcome of an operation means neither a success nor a
failure.

**A receipt records what the registry showed of an installation.** An uninstall record holds the key
the registration was read from (`registry_key`), the registry view it is in (`registry_view`), and
`registration`: `already_there` when the sweep made before the installation listed it; `appeared`
when that sweep did not list it, the sweep after it did, and the first one had listed at least one
registration in every registry place where the second listed one; `not_known` otherwise, which is
also what an absent key or an unknown value means. It is what two sweeps saw, never a claim about
who made the registration. Since 2026-12-22 a removal by product code or by quiet command reads all
three: it runs only when Windows still lists a registration at that key and in that view which
publishes the recorded method, and with `--yes` only when `registration` is `appeared`. The one
exception is in the next paragraph, and it always asks somebody. For a receipt written before these
keys existed, any registration of the recorded scope that publishes the recorded method will do (an
elevated run accepts those of the computer only), and `--yes` never removes the application. A
removal by a package manager reads none of the three. They came without raising the number, because
a build that does not know them ignores them without harm.

**A receipt records the family of a Windows Installer product.** The successive versions of one
product share an upgrade code, while a major version takes a new product code. When the removal goes
by a product code, and Windows listed that product as the only one of its family after the
installation, `upgrade_code` holds the shared code. It is absent when the families could not all be
read. A removal reads it only when the recorded registration is not found. It then offers the one
other product of that family, if Windows lists it and it is alone in the family, to somebody who is
shown its name and its version. `--yes` never removes it. Without the key nothing is offered, which
is what every receipt written before it gets. It came without raising the number either: a build
that does not know it never offers the other product. `v0.1.0-pre.1` removes by the recorded product
code without looking at the registry first, and reports a failure when the Windows Installer
refuses.

**A receipt keeps what this build does not know, and a profile does not.** Marking an application
removed rewrites its receipt. A receipt that holds a key or a value this build does not know is
rewritten with it, and only the date of the removal changes; the keys then come out in alphabetical
order. The one exception is a value nested deeper than the parser can hold, or a number it cannot:
the removal is still written down, and what is unknown is lost. The first pre-release,
`v0.1.0-pre.1`, drops all of it. A saved profile that is updated or renamed is written from what
this build knows, so a key added by a later build is lost. That loss is accepted: a key that
mattered to an older build would have raised the number, and the file would have been refused rather
than rewritten.

**A profile names each application, each setting and each parent once.** One that names any of them
twice is refused, with a sentence that says which: the reader used to keep the last line without a
word. A catalog application that asks for a minimum version of a dependency (`min_version`) is
refused too, because nothing checks it, and a build that ignored it would install against the
request in silence.

**The window's preferences keep what this program does not know.** The file holds `theme`
(`dracula` or `light`) and `language` (`en` or `fr`), each optional: an absent theme is Dracula,
and an absent language is the language of Windows, which is also how that choice is saved. A key this build does not know, at any depth, is kept when the file is written
again. A value it does not know for a key it does know counts as absent, and stays in the file
until somebody chooses another one. A file it cannot read or parse, or whose number is above 1, is
never written over. What a rewrite does lose is the comments and the order of the keys, because the
file is parsed to a value and written from it, and a link by that name is replaced by a file. Two
windows saving in the same few milliseconds can lose one of two choices, and a process killed
before the rename leaves its temporary behind: nothing reads it and nothing removes it. A file
marked read-only is left alone, and the page says that the choice was not saved.

**A settings record is named like a receipt and is not one.** Both are `<plan id>.json`, and the
two folders are what tells them apart: a record lives in `settings-records` and a receipt in
`receipts`. The folders are separate on purpose and not by taste. The receipt lister keeps every
file in its folder whose extension is `json` and whose name does not end in `.resume.json`, so a
settings record dropped there would be read as a corrupt receipt. Whoever reads these files by
hand has to read the folder, not the file name.

## What "what it writes" means

The freeze requires fixtures outside the code that pin, for every file this program parses and
every file it writes: what it writes from a fixed value, the file and directory names it depends
on, and what its reader does with a file a later build could have written. That is a condition for
v1.0. The last items still open on the list were settled on 2026-12-22, some by a repair and the
others by writing down as a property what the program already did. Three carve-outs stand even once
that condition is met, each because the plain reading of it would promise something this project
does not promise.

1. **The JSON files are pinned byte for byte.** Their formatter is settled in shape and neither
   tree holds a float. One case is left out: a receipt from a later build that this one rewrites,
   whose keys come out in alphabetical order.
2. **The TOML files are pinned as the body parsed to a value, and the header byte for byte.** The
   crate that formats them is declared as a caret range, and its document serialiser was
   rewritten rather than adjusted inside that range. A promise of byte stability for those files
   would be a promise about somebody else's output. Whether to pin that version exactly was an
   open item on the freeze list, closed on 2026-12-20 by leaving it unpinned: the declared crate
   is not where the bytes come from, so pinning it would not have reached them. Raising this half
   to bytes stays possible as a format decision, and would take pinning the crate that writes
   them. A portable profile carries no header at all, and a test pins that absence.
3. **What a reader does with a value it does not know is recorded by fixtures where a fallback
   exists, and by one table where none does.** Until 2026-12-22 the refusal was an open question,
   and a fixture would have frozen it by accident. It is the answer now, and
   `crates/winforge-core/tests/frozen_variants.rs` holds it for every such type at once.

## What is not promised

- **No migration.** Nothing converts a file written by one build into the shape another build
  wants. A refusal names both numbers and stops.
- **No upgrade path across the pre-releases.** A pre-release promises nothing to the version after
  it. `v0.1.0-pre.1` says so in its own notes.
- **No self-update.** This program does not check whether a newer version of itself exists. The
  next build is downloaded by hand.
- **Not the bytes of a TOML file**, for the reason in carve-out 2 above.
- **Not which fields a file omits at their default value.** What is promised is what an absent key
  means: its documented default, which never changes under the same number. Whether the writer
  leaves the key out or writes the default is not.
- **Not a wider form of the strings.** A plan identifier is made of ASCII letters, digits, `-` and
  `_`. The identifier of an application, a category or a setting and the name of a profile are at
  most 64 bytes of lower-case ASCII letters, digits, `-` and `.`, with no separator at either end.
  A priority goes from 1 to 1000, a digest is SHA-256 and its key says so, and dates and
  timestamps have the form this program writes today. A build that widens one of them raises the
  number of the files that hold it.
- **Nothing about a file this program did not write.** The tree the previous PowerShell product
  left behind is an input to `winforge catalog import-legacy`, not a format this project
  controls. That command converts another product's files into the shapes above; nothing converts
  one of these shapes into another.

## Where the reasoning is

Every decision behind the table is dated in `docs/decisions.md`. What had to be settled before the
freeze, item by item, with how each one was closed, is in `docs/roadmap.md`.
