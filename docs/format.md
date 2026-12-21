# The on-disk format

[Francais](fr/format.md)

This page says what shape each file this program writes has, which numbers each reader accepts,
and what is deliberately not promised about them. It is a reference, not a migration guide:
nothing here converts a file from one of these formats to another, and nothing is planned before
v1.0.

## Where the freeze stands today

The format is **not frozen yet**. The release it freezes at is v1.0, and the conditions that
have to be met first are the list under "Before the first release freezes the on-disk format"
in `docs/roadmap.md`. That list says how many of its items are still open; this page does not
repeat the count, because a count written in two places drifts in one of them.

One build is published: the pre-release `v0.1.0-pre.1`, of 2026-12-09. Its own notes say that
the on-disk formats may change in a later version without any migration, and that no upgrade
path is promised to the next version. That disclaimer is in the published release body, not
only in this repository. It names the profile, the receipts, the resume state and the
configuration; the archive manifest is not in its list, although that build writes one, and
that build wrote no configuration file at all: the window's preferences, in the table below, are
the first one, and came after it. So a file written by that build is read by a later build when
the numbers below allow it, and nothing promises that it will be.

## Every numbered shape, and what its reader accepts

This table covers the shapes that **carry a format number**. It is not every file this program
writes: the temporary beside each file written through the durable helper, which is a receipt, a resume
state and a settings record, the taken-up marker that supersedes a resume state, `run.lock` in the
receipts folder, the temporary a profile store writes when it overwrites a profile, and the
per-application log files carry no number and have no reader, and the log files' paths are frozen
as paths rather than as a shape. The temporary of the window's preferences is on that list too.
Three of those are named by a pattern rather than by a name: the profile store's is
`profile.toml.<pid>-<millis>.tmp`, built from the process and the clock, the preferences' is
`preferences.toml.<pid>-<millis>.tmp`, built the same way, and the log files carry the plan and
the application. A pattern can be frozen, but not the way a name is, and this page says so rather
than listing a name nobody can predict.

Every format constant declared under `crates/*/src` is named in the table below, and a guard
asserts that rather than a reader believing it: `crates/winforge-cli/tests/documented_formats.rs`
fails when a constant is added to the code and not named on this page, and fails on its own count
when it is not named in the French mirror. What it checks is that the name appears, not that the
row is right: a row saying the wrong thing about a constant it names is a defect no guard here
catches.

That guard was written on 2026-12-15 because this page had been wrong for a day without anything
noticing. The settings work landed three constants and two shapes with no row at all, while the
sentence that stood here claimed no other constant existed. The page was in fact further from
true than that: it had never named any of the eleven constants, so the guard failed on all eleven
the first time it ran, and naming them is part of what fixed it. A sentence of the shape that
stood here can only ever be true on the day somebody writes it.

A format number is the first thing read, before the body, so a file from a build this one does
not understand is refused for its number rather than for its contents: the JSON readers answer a
format refusal naming the numbers, the TOML reader of the catalog and the profiles answers a parse
error that carries the refusal, not a complaint about invalid TOML, and the reader of the window's
preferences answers a refusal of its own, because the window words that case differently from a
damaged file.

| Shape | File | Number it writes | What the reader accepts | Where the check is |
|---|---|---|---|---|
| Receipt | `receipts/<plan id>.json` | 2 (`RECEIPT_FORMAT`) | 2 only, read as `MIN_RECEIPT_FORMAT..=RECEIPT_FORMAT`, both 2 | `winforge-engine/src/receipts.rs`, `read_receipt` |
| Resume state | `receipts/<plan id>.resume.json` | 1 (`RESUME_FORMAT`) | 1 only, read as `MIN_RESUME_FORMAT..=RESUME_FORMAT`, both 1 | `winforge-engine/src/receipts.rs`, `read_resume` |
| Catalog application | `<catalog root>/apps/<id>.toml` | 1 (`APPLICATION_FORMAT`), and the field is optional | 1 only, or no field at all; 0 and anything above 1 are refused | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Catalog profile | `<catalog root>/profiles/<name>.toml`, keyed by the name the file declares | 2 (`PROFILE_FORMAT`), and the field is optional | 1 and 2, or no field at all; 0 and anything above 2 are refused | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Saved or portable profile | `profile.toml`, in an archive and in each folder of the saved-profile store | 2 (`PROFILE_FORMAT` again, the same constant) | the same two numbers, and this file carries no header | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Catalog setting | `<catalog root>/settings/<id>.toml` | 1 (`SETTING_FORMAT`), and the field is optional | same rule as an application file | `winforge-core/src/catalog/toml_io.rs`, `check_format` |
| Settings record | `settings-records/<plan id>.json` | 1 (`SETTINGS_RECORD_FORMAT`) | 1 only, read as `MIN_SETTINGS_RECORD_FORMAT..=SETTINGS_RECORD_FORMAT`, both 1 | `winforge-engine/src/settings.rs`, `read_settings_record` |
| Window preferences | `%APPDATA%\WinForge\config\preferences.toml` | 1 (`PREFERENCES_FORMAT`), and the field is optional | 1 only, or no field at all; 0 and anything above 1 are refused | `winforge-core/src/preferences.rs`, `read_preferences` |
| Archive manifest | `artifacts/manifest.json` | 1 (`MANIFEST_FORMAT`) | 1 only, read as `MIN_MANIFEST_FORMAT..=MANIFEST_FORMAT`, both 1 | `winforge-engine/src/archive.rs`, `read_manifest` |
| Machine-readable output | standard output, under `--json` | 1 for every shape but one, 2 for `removals` | nothing in this program reads it back | `winforge-cli/src/session.rs`, `JsonShape::format` |

Seven things in that table are worth reading twice.

**A missing number is format 1, for the TOML files only.** A person writing a catalog file or a
profile by hand does not have to stamp it, and the program stamps it when it writes one. The
JSON files have no such leniency: a receipt, a resume state or a manifest with no `format` field
is refused.

**The receipt's floor is 2, not 1.** The number had already been raised once before anything was
published, so no receipt in format 1 can exist. Every other shape still has 1 as its floor.

**The machine-readable output is the only numbered shape this program never reads back.** Its
number is for whoever parses it, and one of its fourteen shapes has already been raised:
`removals` went to 2 when its payload changed from a list to an object while keeping its key,
so that a reader checking the number could not read the old shape as the new one. Three numbers in
the whole table have ever moved: the receipt's, that one, and the profile's.

**The profile's number went to 2 because a profile can name settings.** A profile this build
writes can carry a list of settings, and a build that reads format 1 only would read such a file
as a profile that names none: it would install the applications, apply nothing, and say nothing
about it. The number turns that silence into a refusal. It was raised in one step rather than per
file, so every profile this build writes is stamped 2 whether it names a setting or not. A number
that depended on the contents was weighed and dropped: on the day it would have been written,
nothing in the program could produce a profile naming a setting, so the branch that writes 2 had
no test that could reach it.

**What a number promises, decided on 2026-12-16.** It promises that a reader who knows the
number will not get a wrong answer: not a wrong value, and not silence about something it was
asked to act on. It does not promise an inventory of keys. A shape that gains a field which a
reader of the previous number ignores harmlessly therefore keeps its number, while a key that
is renamed, retyped, removed or given another meaning raises it, and so does a field an older
reader would have had to act on, which is why the profile's number moved. For the
machine-readable output this puts an obligation on the reader, and it is written here because
nothing else states it: **a reader of `--json` must ignore keys it does not know.** The number
tells it what the keys it recognises mean, and nothing at all about whether others are there.

**The window's preferences keep what this program does not know.** The file holds `theme` (`dracula` or `light`) and `language` (`en` or `fr`), each optional: an
absent theme is Dracula, and an absent language is the language of Windows, which is also how that
choice is saved. A key this build does not know, at any depth, is kept when the file is written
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
on, and what its reader does with a file a later build could have written. That is a condition to
be met, not a description of today: the items still open on the list are the files where it is
not met yet. Three carve-outs stand even once it is met, each because the plain reading of that
sentence would promise something this project does not promise.

1. **The JSON files are pinned byte for byte.** Their formatter is settled in shape and neither
   tree holds a float.
2. **The TOML files are pinned as the body parsed to a value, and the header byte for byte.** The
   crate that formats them is declared as a caret range, and its document serialiser was
   rewritten rather than adjusted inside that range. A promise of byte stability for those files
   would be a promise about somebody else's output. Whether to pin that version exactly was an
   open item on the freeze list, closed on 2026-12-20 by leaving it unpinned: the declared crate
   is not where the bytes come from, so pinning it would not have reached them. Raising this half
   to bytes stays possible as a format decision, and would take pinning the crate that writes
   them. A portable profile carries no header at all, and a test pins that absence.
3. **What a reader does with a value it does not know is recorded only where a fallback exists.**
   Counted on 2026-12-06 over the enums outside test code that derive `Deserialize`, more of them
   carry no fallback than carry one, and the roadmap holds the count. For those that have none,
   today's answer is a refusal, and writing a fixture for it would freeze the defect the fallback
   items exist to repair. The freeze is not declared while any of those types is unanswered.

## What is not promised

- **No migration.** Nothing converts a file written by one build into the shape another build
  wants. A refusal names both numbers and stops.
- **No upgrade path across the pre-release.** The published `v0.1.0-pre.1` promises nothing to
  the version after it, and says so in its own notes.
- **No self-update.** This program does not check whether a newer version of itself exists. The
  next build is downloaded by hand.
- **Not the bytes of a TOML file**, for the reason in carve-out 2 above.
- **Not the fields a file omits at their default value.** Which fields a catalog file leaves out
  when they hold their default is part of the shape a reader sees, and it is an open item.
- **Nothing about a file this program did not write.** The tree the previous PowerShell product
  left behind is an input to `winforge catalog import-legacy`, not a format this project
  controls. That command converts another product's files into the shapes above; nothing converts
  one of these shapes into another.

## Where the reasoning is

Every decision behind the table is dated in `docs/decisions.md`. What is still missing before the
freeze, item by item, with what each one costs, is in `docs/roadmap.md`.
