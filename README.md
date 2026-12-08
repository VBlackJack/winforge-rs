# winforge-rs

[Francais](README.fr.md)

**Set up a Windows PC in one go: pick the applications, look at the plan, let it run.**

winforge-rs is a single portable executable that installs and updates Windows applications
from a catalog you own. Put it in a folder with a `profile.toml`, hand the folder to
somebody, and a double click installs the selection. The window writes that file, and so
does `winforge save-profile`.

Status: **in development, no release yet.** Nothing below is a promise about a published
build; what works is what the tests cover.

## Why another one of these

| | Ninite | winget / UniGetUI | winforge-rs |
| --- | --- | --- | --- |
| Catalog you can add to | no | yes | yes |
| Works with nothing pre-installed | yes | needs App Installer | bootstraps it |
| Offline or air-gapped | no | partly | first slice, v0.3 |
| Updates without paying | no | yes | yes |
| Says what it cannot do | no | partly | yes, by design |
| Portable, no runtime to install | yes | .NET for UniGetUI | yes |
| Open source | no | yes | Apache 2.0 |

## What it will not pretend to do

These are deliberate limits, written down so nobody has to discover them.

- **It does not decline bundled extras.** Doing that means shipping the vendor enterprise
  installer, and most applications do not have one. Where the catalog has one, it is used.
- **It removes only what it can remove silently.** About a third of installed packages
  publish a quiet uninstall command. For the rest, the command is shown to you to run,
  not run behind your back.
- **It does not restore an older version or a Windows setting.** Removal takes off what
  was installed. That is all it claims.
- **Installing is not running.** Detection decides whether an application ended up on the
  computer; an installer exit code only explains a failure.
- **A screen reader cannot read the window.** The toolkit it is built with publishes no
  accessibility tree, so the window is one opaque rectangle to assistive software. The
  window is fully operable from the keyboard and every state is a word rather than a
  colour, but if you use a screen reader, use `winforge` on the command line instead: it
  is a console program, your reader handles it natively, and it can do everything the
  window can. `winforge profiles` lists the selections the window offers and
  `winforge install --profile <name>` runs one of them.

## How it works

1. The catalog is one file per application under `catalog/apps`, compiled into the
   executable, with your own additions read from disk next to it.
2. A plan is built and shown first: what will be installed, in what order, and
   everything that will be skipped with the reason.
3. Downloads run at the same time; installations run one at a time, because a second
   Windows Installer transaction fails while the first holds the installer mutex.
4. Each application is checked again afterwards. The run writes one receipt holding what
   happened and how each application could be taken off again.

Sources are tried in a configured order, winget first and the vendor installer as the
fallback. The shipped catalog reaches 201 of its 210 applications through winget and 21
through a vendor URL, so the other way round would mean maintaining a resolver per vendor
for the whole catalog.

## Offline archive

For a computer with no network, fetch the installers once on one that has one:

```powershell
winforge pack D:\archive git steam google-chrome
```

then take the folder to the other computer and run `winforge install --from D:\archive`
there. The folder holds `profile.toml`, a copy of `winforge.exe` and
`artifacts/<app-id>/<file>` with `artifacts/manifest.json` that says what each file is.

- **It is all or nothing.** The archive holds vendor installers only, because a package
  manager needs the network. If any selected application (or required dependency) has no
  vendor URL this program follows, or an installer that cannot run without a window,
  `pack` refuses the whole archive, names each application and why, and writes nothing.
  Today that serves 7 of the 210 applications.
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

## Building

```powershell
cargo xtask check
```

That runs formatting, clippy, the tests, `cargo deny` and the typography guard, which is
what CI runs. The toolchain is pinned in `rust-toolchain.toml`.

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
