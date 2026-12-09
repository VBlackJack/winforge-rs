# Code audit of 2026-12-08

[Francais](../fr/audits/2026-12-08-audit-complet.md)

Snapshot a0a0504. Method: the code was read on that snapshot, each finding was challenged by a second independent read before any change, every fix was reviewed before merge, and the local gate `cargo xtask check` (fmt, clippy pedantic with warnings denied, tests, cargo deny, typography) was green before each merge, because GitHub Actions is blocked by a billing problem. The suite held 1097 tests at the start, 1 ignored (the legacy import, justified).

## Summary

- 23 findings: 3 P1, 8 P2, 12 P3.
- Fixed or partly fixed: 11 (A-02, A-03, A-04, A-06, A-07, A-11, A-12, A-16, A-17, A-18, A-23), by PRs #21, #22, #23, #25, #27, #32, #33 and the one that records them. Batch 1 (A-02 and the download re-hash of A-04) is PR #27, merged.
- 2026-12-09: fixed in #32/#33/this PR: A-04 parts b and d, A-11, A-12 part a, A-23 (strict plan identifier on read, which also closes the tampered resume state of the #25 backlog).
- Refuted: 1 (A-21, a recorded decision). A-01 is deferred: its fix is catalog data, measured per application on the VM.
- Waiting on the owner: 11 in full (A-01, A-05, A-08, A-09, A-10, A-13, A-14, A-15, A-19, A-20, A-22), plus the rest of three partly fixed items (A-03, A-04, A-12).
- Also merged the same night, outside the audit list: PR #26, Store (MSIX) detection through the Windows package API. It switches Bitwarden, Notion and Slack to package detection, after the false "absent" measured on the VM; the detection itself is not measured on the VM yet. Unelevated, a package provisioned only for the machine answers "cannot tell" rather than "absent". The `windows` 0.58.0 dependency was ratified by Julien on 2026-12-09.

## Findings

| Id | Priority | Finding | Status |
|---|---|---|---|
| A-01 | P1 | About 37 entries are not per-user yet are detected only in the user profile, so an elevated install can land in the administrator profile | Deferred to the owner: the fix is a per-app measurement on the VM |
| A-02 | P1 | The install branch reinstalls when detection is unsupported or failed at run time | Fixed in #27 |
| A-03 | P1 | Programs started by bare name (msiexec, winget, choco, uninstall strings) are searched in the application directory first | Fixed in #22 for msiexec and bare published commands; the rest is deferred (absolute known paths for winget and choco, a product decision) |
| A-04 | P2 | An elevated run consumes inputs a user can write: receipts, the overlay catalog, downloaded installers | Download re-hash before spawn fixed in #27; the re-hash before each 1618 retry (part b) and before each winget bootstrap step (part d) fixed on 2026-12-09; receipts and the overlay catalog when elevated (part a, an owner decision) and the race up to process creation (part c, a VM measurement) are open |
| A-05 | P2 | No cross-process lock: the window and the command line, or two command lines, can run plans at once | Deferred (refuse or wait is a product choice) |
| A-06 | P2 | An unquoted uninstall command with a path containing spaces is split at the first space | Fixed in #22 |
| A-07 | P2 | The window's download stage never added the shipped download hosts | Fixed in #21 |
| A-08 | P2 | Detection polling covers direct sources only; a Squirrel app through winget (Discord) may be reported but not detected | Deferred, suspected: to measure |
| A-09 | P2 | Only 4 of 21 direct sources are pinned; versioned GitHub URLs and the winget bootstrap download are not | Deferred |
| A-10 | P2 | The plan id has one-second resolution and names the receipt file, so two plans in the same second overwrite each other | Deferred |
| A-11 | P2 | The window writes a one-entry receipt, then rewrites the merged one; a crash between loses entries | Fixed on 2026-12-09: the engine writes the merged receipt itself |
| A-12 | P3 | An "already present" entry counts as success and its newest receipt hides an older real install from removal | Part a fixed on 2026-12-09: removal prefers a real installation, and skips one already removed; part b, the wording of the totals, is an owner decision |
| A-13 | P3 | Downloaded installers and archive copies are never deleted | Deferred (retention policy) |
| A-14 | P3 | ALLUSERS=1 is appended even for per-user entries (latent) | Deferred |
| A-15 | P3 | The host allowlist grants every subdomain and ignores the port | Deferred |
| A-16 | P3 | The README put the overlay catalog in the wrong place and the window comment said it reads the overlay | Fixed in #21 (comment) and #23 (README) |
| A-17 | P3 | The README called the vendor installer a "fallback" | Fixed in #23 |
| A-18 | P3 | Exit codes 0 to 7 were not documented for users | Fixed in #23 |
| A-19 | P3 | Double-clicking winforge.exe in the archive folder installs online; portable mode could detect the archive manifest | Deferred |
| A-20 | P3 | The pending-dependency list in the private project notes is stale | Deferred (private notes, not in the repository) |
| A-21 | P3 | English engine text inside translated sentences | Refuted (recorded decision) |
| A-22 | P3 | battle-net passes a locale argument that is inert | Deferred |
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

- [ ] A-01: measure on the VM the 34 entries still detected only in the user profile (37 at the snapshot, 3 moved to package detection by #26), then add candidates or mark per-user where no machine installer exists. Scope is never derived from detection in code.
- [ ] A-03 rest: absolute known paths for winget and choco.
- [ ] A-04 rest: part a, receipts and the overlay catalog when elevated (an owner decision); part c, the race up to process creation (holding the file open must be measured on the VM).
- [ ] A-05: a cross-process lock (refuse or wait).
- [ ] A-08: measure Discord through winget detection polling.
- [ ] A-09: pin the versioned URLs.
- [ ] A-10: plan id resolution.
- [ ] A-12 part b: the wording of the totals (an owner decision).
- [ ] A-13, A-14, A-15: download retention, ALLUSERS, host matching.
- [ ] A-19: portable archive double click.
- [ ] A-20: refresh the pending-dependency list in the private project notes.
- [ ] A-22: the battle-net locale argument.
- [ ] Backlog from #25: the receipt path of an execution report should become optional (the tampered resume state is fixed, see A-23).
- [ ] Measure on a clean machine (the VM) that the new program resolver finds winget through the WindowsApps alias (#22).
- [ ] Ratify the `windows` 0.58.0 dependency (#26) and measure the elevated detection of Bitwarden, Notion and Slack on the VM.
