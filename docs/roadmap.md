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
- Detection: registry keys in both views, files under the known folders. Detection by
  command, by Store package and by Windows feature parse and report themselves as
  unsupported rather than answering "absent".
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

- The four places: applications, plan, progress, afterwards.
- A `profile.toml` beside the executable opens the window on the plan, with one button.
  That is the gesture the whole product is sold on.
- One administrator prompt per run, never one per application, and per-user installers run
  unelevated on purpose.
- The software renderer enabled and the window proved to open on a machine with no
  graphics driver, which is exactly the machine this is for.
- Driven with a screen reader, and the result written down including what does not work.

**Done when** somebody who has never seen it can install five applications without being
told how, and the accessibility result is published rather than assumed.

## v0.3 - portable and offline

- The portable bundle: executable plus profile, handed over as a folder.
- An offline archive: the artifacts of a profile fetched once, verified, and installed on
  a machine with no network. This is the thing none of the competitors do.
- Saving a selection as a profile from the interface.

**Done when** a profile is installed on a virtual machine with its network adapter
disconnected.

## v0.4 - updates and what Windows ships with

- What is installed, what has a newer version, and updating a selection. This needs the
  version of an installed application, which for the 143 file-detected entries needs the
  PE version reader that is an open decision.
- Windows settings and the startup list, carried over from the product being replaced,
  which already has the data for both.

**Done when** an update run changes only what it said it would in the plan.

## v0.5 - more than one computer

Deliberately last and deliberately modest in its claim: a profile applied to several
machines and the receipts collected, not patch management. The products that do patch
management employ people to repackage and test every application, which is the work this
project has already decided it cannot sustain at 195 entries.

## Known gaps, found by building the thing

Each of these is real, reachable by a user, and written down rather than discovered.

- **The environment is always assumed to be ordinary hardware.** Nothing detects a virtual
  machine or Windows Sandbox yet, so the 24 environment restrictions in the catalog never
  trigger. On a physical machine the answer happens to be right; inside Sandbox or a guest
  it is wrong, and 17 applications that should be kept out would be offered.
- **A restart leaves work that nothing picks up.** The engine writes a resume state when an
  installer starts a restart, and no command reads it back. The run says what is left and
  where the state was saved, which is honest but not finished.
- **A receipt is not marked when an application is removed**, so a second removal of the
  same application tries again.
- **French output can still carry English in a few details.** The causes the core reports
  are typed (`DetectionObstacle`, `DetectionFailure`, `UnattendedObstacle`) and each has a
  message in English and French, in the command line and in the window. What remains is
  free text by design: the `detail` of a failed operation, which carries what an installer
  or a package manager said and is open-ended, the detail of `DetectionFailure::Other`,
  and the operating system messages inside the other detection failures. Catalog content
  (descriptions, dependency reasons) is authored English and is a separate decision.
- **45 of the 57 applications detected on a test machine show no version**, because reading
  a version out of a file needs a PE version reader that has not been chosen yet. The
  seam for it exists.
- **The interface test binary crashes about one run in six when its tests share threads.**
  Measured 2026-12-03: 1 crash in 6 runs with the default thread count, 10 clean runs out
  of 10 on a single thread. It is a `STATUS_ACCESS_VIOLATION` inside the test binary, not
  a failed assertion, and the test support already holds a mutex so that only one renderer
  exists at a time, which is not enough. So the fault is below this project, in the
  renderer or in the toolkit's test harness, and it is **unexplained**. The gate runs those
  tests on one thread, which costs nothing because the mutex already serialised the slow
  part, but that is a workaround and not a diagnosis. Whether the same fault can reach the
  real window is unknown, and will stay unknown until somebody opens one.

## Not planned

- A generated single-file stub installer. It cannot be signed, so every generated binary
  starts with no reputation and warns on first run. The reasoning is in
  `docs/decisions.md`.
- Declining bundled extras as a general feature. It needs a vendor enterprise installer
  per application and most do not have one.
- Restoring an older version of an application, or a Windows setting, as part of removal.
- Any account, sign-in or telemetry.
