# Packaging for Arch Linux

termos has two Arch Linux `PKGBUILD`s in `packaging/arch/`:

- `termos/`: builds a release (a pushed `vX.Y.Z` tag) from GitHub's source
  tarball. This is the one for the AUR package `termos`.
- `termos-git/`: builds the latest `main` branch from git, for the AUR
  package `termos-git`. Its version reads like `0.3.9.r412.gabc1234`
  (Cargo.toml version, commit count, commit).

Both install the same files as the `.deb` and `.rpm`: `termos` and
`termos-service` in `/usr/bin`, `termos@.service`, the login hooks
(`/etc/profile.d/termos.sh`, fish's `vendor_conf.d/termos.fish`), the login
screen sessions `/usr/share/wayland-sessions/termos.desktop` and
`termos-tty.desktop`, the docs,
example config and colour schemes in `/usr/share/doc/termos/`, and the
license. `termos.install` adds `/usr/bin/termos` to `/etc/shells`, and on
removal takes it out again, with the zsh line `termos-service enable`
wrote.

Programs termos uses only for some features are `optdepends`: `cage` and
`foot` (login screen session), `gpm` (mouse on a TTY), `kbd` (TTY font),
`brightnessctl`, `wireplumber`/`libpulse`/`alsa-utils` (volume),
`wl-clipboard`/`xclip` (system clipboard), a Nerd Font for bar icons,
`btop` and `networkmanager` (default bar click actions). `pacman -Qi
termos` lists them.

## Build and install it yourself

You need `base-devel` and `git`:

```sh
sudo pacman -S --needed base-devel git
git clone https://github.com/GermanEmpire/termos
cd termos/packaging/arch/termos          # or termos-git for the latest main
makepkg -si
```

`makepkg` downloads the source, runs `cargo build --release` and the
tests, and writes `termos-<version>-1-x86_64.pkg.tar.zst`; `-s` installs
the build dependencies (`cargo`) and `-i` installs the package. Remove it
with `sudo pacman -R termos`.

Each release on the
[releases page](https://github.com/GermanEmpire/termos/releases) also has
the ready-built package, which installs with:

```sh
sudo pacman -U ./termos-<version>-1-x86_64.pkg.tar.zst
```

Then pick a TTY as on any other system: `sudo termos-service enable tty3
--now`. See [login.md](login.md).

## A new release

`pkgver` in `packaging/arch/termos/PKGBUILD` follows `version` in
`Cargo.toml` (bump both together; a beta `0.2.0-beta.1` is written
`0.2.0_beta.1`, since pacman versions cannot hold `-`), and `pkgrel` goes
back to `1`. In the repo `sha256sums` is `SKIP`, because the tarball only
exists once the tag is pushed.

Pushing the tag runs the release workflow, which builds the package in an
`archlinux` container, and attaches to the draft release both the
`.pkg.tar.zst` and a `PKGBUILD` with the real checksum filled in
(`updpkgsums`). That `PKGBUILD` is the one to publish.

CI builds `packaging/arch/termos/PKGBUILD` from every pull request's own
code, installs and removes it, so a change that breaks it shows up
before a release.

## Publish to the AUR

Once, make an [AUR account](https://aur.archlinux.org/register), add your
SSH public key to it, and tell git who you are.

First upload of `termos`:

```sh
git clone ssh://aur@aur.archlinux.org/termos.git aur-termos
cd aur-termos
cp ../termos/packaging/arch/termos/termos.install .
# The PKGBUILD from the release (checksum filled in), or the repo's one
# followed by `updpkgsums`:
curl -LO https://github.com/GermanEmpire/termos/releases/download/v<version>/PKGBUILD
makepkg --printsrcinfo > .SRCINFO
makepkg -si                     # check it builds and works
git add PKGBUILD termos.install .SRCINFO
git commit -m "termos <version>"
git push
```

Each later release: replace `PKGBUILD` with the new release's one,
regenerate `.SRCINFO`, commit and push. Running `namcap PKGBUILD
*.pkg.tar.zst` (`pacman -S namcap`) before pushing catches most packaging
mistakes.

`termos-git` is the same with `termos-git` as the AUR name and the files
from `packaging/arch/termos-git/`. It only needs pushing again when the
PKGBUILD itself changes; users rebuild it to get new commits, and
`makepkg` updates its `pkgver` by itself.
