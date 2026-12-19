# Building the snap

The snap is what lets zipbox appear in the Ubuntu App Center: on Ubuntu
24.04 the App Center lists snaps from the Snap Store, not a PPA.

## What the snap contains

| Path in the snap | What it is |
|---|---|
| `usr/bin/zipbox` | the program |
| `usr/lib/zipbox/7zz` | the bundled 7-Zip engine, also exposed as `7zz` |
| `usr/share/applications/zipbox.desktop` | the desktop entry and archive MIME types |
| `usr/share/metainfo/com.github.syukugai.ZipBox.metainfo.xml` | AppStream metadata |
| `usr/share/doc/zipbox/PRIVACY.md` | bilingual privacy policy |
| `usr/share/icons/hicolor/scalable/apps/zipbox.svg` | the icon |
| `usr/bin/curl`, `usr/bin/xdg-open` | the update check and the desktop hand-off |

GTK4 and its dependencies come from the `gnome-46-2404` platform snap,
which the `gnome` extension wires up. Nothing else is bundled, so the
snap stays small.

## Requirements

* `snapcraft` (`sudo snap install snapcraft --classic`)
* `gnome-46-2404-sdk` (`sudo snap install gnome-46-2404-sdk`), the build
  half of the GNOME platform
* LXD (`sudo snap install lxd`, `sudo lxd init --minimal`,
  `sudo usermod -aG lxd $USER`)

The build runs inside LXD because the GNOME extension installs a command
chain with `make`, and the host's `/snap` is read-only. When the firewall
is on, the container needs to be allowed through, or it never gets a
DHCP lease:

```sh
sudo ufw allow in on lxdbr0
sudo ufw route allow in on lxdbr0
sudo ufw route allow out on lxdbr0
```

## Build

```sh
./packaging/build-snap.sh
# dist/zipbox_<version>_<arch>.snap
```

The script compiles the program, stages the files listed above, copies
`snap/snapcraft.yaml` next to them (with the version from `Cargo.toml`)
and calls `snapcraft pack --use-lxd`. `SNAPCRAFT_BUILD=host` builds on the
host instead, which only works on machines whose `/snap` can be written.

The engine tarball is reused from `dist/` when it is already there, the
same way the .deb build does it.

## Install and test locally

```sh
sudo snap install --dangerous ./dist/zipbox_<version>_<arch>.snap
snap run zipbox
sudo snap remove zipbox
```

`--dangerous` means "not signed by the store"; the permissions are the
real ones, so the sandbox is exercised exactly as after a store install.

## Publishing

One-time setup:

```sh
snapcraft login          # the Snap Store account, interactive
snapcraft register zipbox
```

Each release:

```sh
snapcraft upload --release=edge dist/zipbox_<version>_<arch>.snap
# after the manual review has passed:
snapcraft release zipbox <revision> stable
```

The first upload of a name goes through a manual review; later uploads
are usually available within minutes.

The store page uses `summary` and `description` from `snapcraft.yaml`,
the icon from `snap/gui/zipbox.png` and screenshots uploaded on
snapcraft.io. `packaging/com.github.syukugai.ZipBox.metainfo.xml` is what
desktop tools read from the snap itself.

## What the sandbox changes

* `$HOME` and, after `snap connect zipbox:removable-media`, external
  drives are readable and writable. `/usr`, `/etc` and other system
  folders are not.
* Settings and Favorites live in `$SNAP_USER_DATA/.config/zipbox` instead
  of `~/.config/zipbox`, because `~/.config` is outside the sandbox. The
  panels still start in the real home folder (`SNAP_REAL_HOME`).
* The update window shows **Open App Center** rather than downloading a
  .deb: a snap cannot install packages, so the store installs the new
  revision.
* File manager context menus: the snap declares the `personal-files`
  interface for the user-level Nautilus and Dolphin menu folders. After
  connecting it, Options > File manager can install the menus for the
  current user:
  `sudo snap connect zipbox:dot-local-share-file-managers`.
  The connecting may need Store approval when the snap is uploaded.
  Without it, the File manager page shows the command and the Release
  Page still offers the `.deb` package.
* The bundled engine is also available as the snap command `7zz`
  (`7zz x archive.zip`), confined to the home folder and, after
  `removable-media` is connected, external drives.
* A configured external editor cannot be started (a snap runs only its
  own programs); F4 opens the file in the default application instead.
