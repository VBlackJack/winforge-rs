# Code audit of 2026-12-08

[Francais](../fr/audits/2026-12-08-audit-complet.md)

Snapshot a0a0504. Method: the code was read on that snapshot, each finding was challenged by a second independent read before any change, every fix was reviewed before merge, and the local gate `cargo xtask check` (fmt, clippy pedantic with warnings denied, tests, cargo deny, typography) was green before each merge, because GitHub Actions is blocked by a billing problem. The suite held 1097 tests at the start, 1 ignored (the legacy import, justified).

## Summary

- 23 findings: 3 P1, 8 P2, 12 P3.
- 2026-12-09, after the first batches: 15 fixed in full (A-01, A-02, A-05, A-06, A-07, A-10, A-11, A-13, A-14, A-16, A-17, A-18, A-19, A-22, A-23), plus A-12, which is settled (part a fixed, part b kept by decision), by PRs #21, #22, #23, #25, #27, #32, #33, #34, #35 (engine: run lock, plan identifier with milliseconds, downloads discarded, ALLUSERS, battle-net), #36 (catalog: A-01) and #37 (front ends: run lock, archive double click, downloads discarded). Batch 1 (A-02 and the download re-hash of A-04) is PR #27, merged.
- Fixed in part: 2 (A-03, A-04). A-04 part a is accepted and documented (the elevated executable sits in a writable folder, so hardening its inputs closes nothing today); part c, the race up to process creation, is still a VM measurement.
- Measured, nothing to change: 2 (A-08, Discord through winget is installed and confirmed in about 30 s on the VM; A-15, suffix matching kept after measuring every redirect hop).
- Refuted: 1 (A-21, a recorded decision).
- Waiting on the owner: 2 in full (A-09, the bootstrap pin is declined and the two clean pins of versioned URLs were added in #39 and the borderline pair is his call; A-20, the private notes and ratifying `clap`), plus the rest of three fixed or partly fixed items: the two dead winget ids of A-01, A-03 and A-04.
- 2026-12-09, later: A-20 is closed (Julien ratified `clap`, the private notes are refreshed), and the two dead winget ids of A-01 are removed by his decision (#38). Waiting on the owner in full: A-09 alone.
- The 18 decisions of 2026-12-09 were challenged the same day by an independent read of the code: none was overturned, 14 stand with an amendment and 4 as they were, and they all stay for Julien to validate (`docs/decisions.md`).
- The decisions of 2026-12-09 on these items were arbitrated in Julien's absence and are marked "Revue, à valider par Julien" in `docs/decisions.md`.
- Also merged the same night, outside the audit list: PR #26, Store (MSIX) detection through the Windows package API. It switches Bitwarden, Notion and Slack to package detection, after the false "absent" measured on the VM; the detection itself is not measured on the VM yet. Unelevated, a package provisioned only for the machine answers "cannot tell" rather than "absent". The `windows` 0.58.0 dependency was ratified by Julien on 2026-12-09.

## Findings

| Id | Priority | Finding | Status |
|---|---|---|---|
| A-01 | P1 | About 37 entries are not per-user yet are detected only in the user profile, so an elevated install can land in the administrator profile | Fixed in #36: the 34 entries are settled one by one (nine marked per-user, 23 given a machine candidate); the two dead winget ids stay, removal is the owner's |
| A-02 | P1 | The install branch reinstalls when detection is unsupported or failed at run time | Fixed in #27 |
| A-03 | P1 | Programs started by bare name (msiexec, winget, choco, uninstall strings) are searched in the application directory first | Fixed in #22 for msiexec and bare published commands; the rest is deferred (absolute known paths for winget and choco, a product decision) |
| A-04 | P2 | An elevated run consumes inputs a user can write: receipts, the overlay catalog, downloaded installers | Download re-hash before spawn fixed in #27; the re-hash before each 1618 retry (part b) and before each winget bootstrap step (part d) fixed on 2026-12-09; part a (receipts and the overlay catalog when elevated) accepted and documented on 2026-12-09, because the elevated executable is itself in a writable folder; the race up to process creation (part c, a VM measurement) is open |
| A-05 | P2 | No cross-process lock: the window and the command line, or two command lines, can run plans at once | Fixed in #35 (the lock) and #37 (both front ends): `run.lock` in the receipts folder, a second run is refused with exit 1 |
| A-06 | P2 | An unquoted uninstall command with a path containing spaces is split at the first space | Fixed in #22 |
| A-07 | P2 | The window's download stage never added the shipped download hosts | Fixed in #21 |
| A-08 | P2 | Detection polling covers direct sources only; a Squirrel app through winget (Discord) may be reported but not detected | Measured on 2026-12-09 on the VM: `winforge install discord` through winget, unelevated, installed and confirmed (1.0.9272), exit 0, about 30 s; the Squirrel detach caused no false failure |
| A-09 | P2 | Only 4 of 21 direct sources are pinned; versioned GitHub URLs and the winget bootstrap download are not | Measured on 2026-12-09: the bootstrap pin is declined (the links move); `balena-etcher` and `tabby` could be pinned, `insomnia` and `ultimaker-cura` have only GitHub's digest, four have no independent value; no pin added, waiting on the owner. Followed in #39: `balena-etcher` and `tabby` are now pinned |
| A-10 | P2 | The plan id has one-second resolution and names the receipt file, so two plans in the same second overwrite each other | Fixed in #35: plan identifiers carry the milliseconds (`YYYYMMDDTHHMMSSmmmZ`) |
| A-11 | P2 | The window writes a one-entry receipt, then rewrites the merged one; a crash between loses entries | Fixed on 2026-12-09: the engine writes the merged receipt itself |
| A-12 | P3 | An "already present" entry counts as success and its newest receipt hides an older real install from removal | Part a fixed on 2026-12-09: removal prefers a real installation, and skips one already removed; part b, the wording of the totals: "already present" stays a success, decided on 2026-12-09 (both front ends already say "already installed") |
| A-13 | P3 | Downloaded installers and archive copies are never deleted | Fixed in #35 and #37: downloads are discarded after a run with no failure and no pending restart, kept otherwise |
| A-14 | P3 | ALLUSERS=1 is appended even for per-user entries (latent) | Fixed in #35: `ALLUSERS=1` is appended only when the application is not per-user |
| A-15 | P3 | The host allowlist grants every subdomain and ignores the port | Kept, measured on 2026-12-09: every redirect hop uses port 443 and SourceForge mirrors need suffix matching |
| A-16 | P3 | The README put the overlay catalog in the wrong place and the window comment said it reads the overlay | Fixed in #21 (comment) and #23 (README) |
| A-17 | P3 | The README called the vendor installer a "fallback" | Fixed in #23 |
| A-18 | P3 | Exit codes 0 to 7 were not documented for users | Fixed in #23 |
| A-19 | P3 | Double-clicking winforge.exe in the archive folder installs online; portable mode could detect the archive manifest | Fixed in #37: a launch with no command beside an archive manifest installs nothing, prints the `install --from` command and exits 2 |
| A-20 | P3 | The pending-dependency list in the private project notes is stale | Waiting on the owner (private notes, not in the repository); ratifying `clap` is his act. Closed 2026-12-09: notes refreshed, `clap` ratified by Julien |
| A-21 | P3 | English engine text inside translated sentences | Refuted (recorded decision) |
| A-22 | P3 | battle-net passes a locale argument that is inert | Fixed in #35: `--locale=frFR` removed from `battle-net` |
| A-23 | P3 | A plan id deserializes from any string; a tampered receipt could write outside its folder | Writer side fixed in #25, and a tampered receipt never reaches an uninstaller; strict deserialization fixed on 2026-12-09 (#32): the identifier is held to the file-name rule when read |

Test gaps noted by the audit were A-02, A-07 and A-06; each fix came with tests.

## What was found clean

- No `unsafe` in our crates, no async runtime, and no misleading recovery wording.
- PowerShell confined to the hardened deployment step.
- The download stage and the archive handling are hardened.
- The msiexec uninstall by product code is validated, and windowed uninstallers are never run.
- A detection failure is never turned into "absent" by the planner.
- Exit codes 1641, 3010 and 1618 are handled; installs run one after another in-process.
- The window checks digests; the command line maps exit codes correctly.
- Translation parity: command line 512/512 keys, window 395/395 keys.
- `cargo deny` passes.

## What waits on the owner

- [x] A-01 rest: the two dead winget ids (Codeium.Windsurf and Perplexity.Perplexity): remove the entries or keep them, his call. Decided 2026-12-09: both entries removed (docs/decisions.md, "Perplexity and Windsurf leave the catalog").
- [ ] A-03 rest: absolute known paths for winget and choco.
- [ ] A-04 rest: part c, the race up to process creation (holding the file open must be measured on the VM).
- [ ] A-09: (the pins of `balena-etcher` and `tabby` are in the catalog since #39), decide the borderline `insomnia` and `ultimaker-cura`, and decide the Authenticode exception for the bootstrap.
- [x] A-20: refresh the pending-dependency list in the private project notes, and ratify the `clap` dependency. Done 2026-12-09: Julien ratified `clap` (docs/decisions.md, "Julien ratifies clap").
- [ ] Review the decisions of 2026-12-09 marked "Revue, à valider par Julien".
- [ ] Backlog from #25: the receipt path of an execution report should become optional (the tampered resume state is fixed, see A-23).
- [ ] Measure on a clean machine (the VM) that the new program resolver finds winget through the WindowsApps alias (#22).
- [ ] Ratify the `windows` 0.58.0 dependency (#26) and measure the elevated detection of Bitwarden, Notion and Slack on the VM.
