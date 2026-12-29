# Putting out a version

1. Raise the version in [`Cargo.toml`](../Cargo.toml), in both places, if it is out already.
2. Read [`packaging/release-notes.md`](../packaging/release-notes.md). That is what people see.
3. Open [Release](https://github.com/cstrainge/flesh-carver/actions/workflows/release.yml) and press
   **Run workflow**.

GitHub then builds the three downloads from `main`, installs and starts each on its own system, and
makes the release with its tag. If anything fails, nothing is put out. From then on these always
lead to the newest version:

- <https://github.com/cstrainge/flesh-carver/releases/latest/download/Flesh-Carver-Windows.msi>
- <https://github.com/cstrainge/flesh-carver/releases/latest/download/Flesh-Carver-Mac.dmg>
- <https://github.com/cstrainge/flesh-carver/releases/latest/download/Flesh-Carver-Linux.deb>

To get the files without putting them out, run
[Downloads](https://github.com/cstrainge/flesh-carver/actions/workflows/downloads.yml) instead.
They are at the bottom of the run's page for five days.

## What GitHub can't tell

Its computers have no real graphics card. So a run shows that a download installs, opens a
creature, stays open and uninstalls, but not that it draws fast or gets along with a certain card.
On the Mac with an Intel chip it only shows that the window opens, because no picture can be taken
there. Ubuntu 22.04 installs the `.deb` too, but its driver without a card can't draw a creature,
so nobody knows whether it works there with a real one.
Try it by hand before the first release, above all on a Mac.

## Signing

Both are switched off, and the downloads work without: Windows and macOS then warn people the first
time. The switches, secrets and variables are in the repository's settings under *Secrets and
variables*, *Actions*. None of them belongs in the code.

**Windows**, with [SignPath Foundation](https://signpath.org), which is free for open source but
wants to see a release and some users first. Once they have accepted Flesh Carver:

1. Make a project `flesh-carver` there with a policy `release-signing`. Its artifact configuration
   has to sign `flesh-carver.exe`, `flesh-carver.com` and `flesh-carver-explorer.dll` inside the `.msi`, and then the `.msi`.
2. Add the secret `SIGNPATH_TOKEN` and the variable `SIGNPATH_ORGANIZATION`.
3. Set the variable `SIGN_WINDOWS` to `true`. Every release then waits up to 50 minutes for
   somebody to approve it on SignPath's site.

**Mac**, with an [Apple Developer account](https://developer.apple.com/programs/), $99 a year:

1. Make a *Developer ID Application* certificate and export it from Keychain Access as a `.p12`
   with a password. Make an [app-specific password](https://support.apple.com/102654) too.
2. Add the secrets `MAC_CERTIFICATE` (what `base64 -i FILE.p12` prints), `MAC_CERTIFICATE_PASSWORD`,
   `APPLE_ID`, `APPLE_TEAM` and `APPLE_PASSWORD`, which is the app-specific one.
3. Set the variable `SIGN_MAC` to `true`. Apple then checks the app and the disk image each time.

On your own Mac, `mac-app.sh` signs too: see [A Mac app to hand out](manual/mac-app.md).

Neither signature has been tried yet, because there is nothing to sign with. When they are on, take the
warnings out of the release notes.

## The installers

They are in [`packaging`](../packaging), with a script each that also works on your own computer.
`artwork.py` draws their pictures from the clay ball in the icon. The steak on butcher paper is the
icon of a `.flesh` file: `creature.ico`, `creature.icns` and `creature-*.png`.

- **Windows** uses WiX 5. From version 6 on, WiX asks everybody who earns money with a program for
  a fee, and version 7 has an agreement to accept before it runs. Version 5 has neither, but gets no
  more fixes.
- **Windows** also gets a tiny `flesh-carver.com`, so that commands work in a terminal while the
  program itself opens no black window.
- **Windows** also has `flesh-carver-explorer.dll`, which gives Explorer the picture of a creature. It
  is in `packaging/windows/explorer` and only reads what Flesh Carver has left in its cache. Once
  signing is on, it needs a signature like the other two.
- **Mac**: the app has two small extensions in it, for Quick Look with the file dialogs and for the
  icons in Finder. They show the picture that Flesh Carver keeps of a creature in its cache, on
  butcher paper, or the steak if there is none. They work without a signature. The Mac App Store
  would probably want them to read the cache in another way, through an app group.
- **Linux** has everything in `/opt/flesh-carver`. Flesh Carver itself puts the pictures of creatures
  where file managers look for them, also without the `.deb`.
- The tools' `extensions` folder, once there is one, goes beside the program: into `target/staged`
  on Windows, `/opt/flesh-carver` on Linux and `Contents/Resources` on a Mac.
