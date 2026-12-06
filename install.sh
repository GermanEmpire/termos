#!/bin/sh
# termos installer.
#
#   curl -fsSL https://raw.githubusercontent.com/GermanEmpire/termos/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/GermanEmpire/termos/main/install.sh | sh -s -- --help
#
# Picks the package for this system from the newest GitHub release (.deb on
# Debian and Ubuntu, .rpm on Fedora, openSUSE and RHEL-like systems, the
# Arch package on Arch, otherwise the static binary), checks it against the
# release's SHA256SUMS and installs it. It can also build from source, add
# the optional programs and start termos at login. Run it again to update;
# --uninstall removes termos again.
set -eu

REPO=GermanEmpire/termos
GITHUB=https://github.com/$REPO
API=https://api.github.com/repos/$REPO
# Where the static binary and source installs list their files, so that
# --uninstall can take them away again.
MANIFEST=/usr/share/termos/install-manifest

usage() {
    cat <<'EOF'
Usage: install.sh [options]

Installs termos from the newest release on GitHub, the package that fits
this system: .deb (Debian, Ubuntu), .rpm (Fedora, openSUSE, RHEL-like),
the Arch package (Arch and friends), or else the static binary.

Options:
  --version TAG       install this release (such as v0.3.12) instead of
                      the newest; with --source, also a branch such as main
  --method METHOD     deb, rpm, arch, binary or source, instead of picking
                      one for this system
  --source            build from source with cargo (same as --method source)
  --extras            also install the optional programs: cage, foot and
                      wlr-randr (termos on the graphical login screen), gpm
                      (mouse on a bare TTY) and kbd (console fonts)
  --no-extras         don't offer them
  --enable TTY        start termos after the login prompt on TTY (such as
                      tty3), through termos-service enable
  --autologin USER    with --enable: boot straight into termos as USER
  -y, --yes           ask nothing: take the defaults (no extras, no TTY)
  --uninstall         remove termos, and turn it off on every TTY first
  -h, --help          show this

Through a pipe, pass options after `sh -s --`:
  curl -fsSL https://raw.githubusercontent.com/GermanEmpire/termos/main/install.sh | sh -s -- --source
EOF
}

# ---- output --------------------------------------------------------------

if [ -t 2 ]; then
    BOLD=$(printf '\033[1m') RED=$(printf '\033[31m') YELLOW=$(printf '\033[33m') RESET=$(printf '\033[0m')
else
    BOLD='' RED='' YELLOW='' RESET=''
fi

say() { printf '%s==>%s %s\n' "$BOLD" "$RESET" "$*" >&2; }
warn() { printf '%swarning:%s %s\n' "$YELLOW" "$RESET" "$*" >&2; }
die() {
    printf '%serror:%s %s\n' "$RED" "$RESET" "$*" >&2
    exit 1
}

# Questions go to the terminal even when this script comes through a pipe.
# With --yes, or with no terminal at all, the default answer is taken.
ASSUME_YES=0
can_ask() {
    [ "$ASSUME_YES" = 0 ] && (: </dev/tty) 2>/dev/null
}

# ask "Question" default(y|n) -> true for yes
ask() {
    if ! can_ask; then
        [ "$2" = y ]
        return
    fi
    if [ "$2" = y ]; then hint='[Y/n]'; else hint='[y/N]'; fi
    printf '%s %s ' "$1" "$hint" >/dev/tty
    read -r answer </dev/tty || answer=''
    case "${answer:-$2}" in
        y | Y | yes | Yes | YES) return 0 ;;
        *) return 1 ;;
    esac
}

# ask_value "Question" default -> prints the answer
ask_value() {
    if ! can_ask; then
        printf '%s' "$2"
        return
    fi
    printf '%s [%s] ' "$1" "$2" >/dev/tty
    read -r answer </dev/tty || answer=''
    printf '%s' "${answer:-$2}"
}

have() { command -v "$1" >/dev/null 2>&1; }

# Run as root: directly when we are root, else through sudo (or doas).
SUDO=''
setup_sudo() {
    if [ "$(id -u)" = 0 ]; then
        SUDO=''
    elif have sudo; then
        SUDO=sudo
    elif have doas; then
        SUDO=doas
    else
        die "this needs root: run it as root, or install sudo"
    fi
}

as_root() {
    if [ -n "$SUDO" ]; then
        $SUDO "$@"
    else
        "$@"
    fi
}

# ---- downloads -----------------------------------------------------------

fetch() { # url -> stdout
    if have curl; then
        curl -fsSL --proto '=https' --retry 3 "$1"
    elif have wget; then
        wget -q -O - "$1"
    else
        die "needs curl or wget to download termos"
    fi
}

download() { # url file
    if have curl; then
        curl -fL --proto '=https' --retry 3 --progress-bar -o "$2" "$1"
    else
        wget -q --show-progress -O "$2" "$1" 2>/dev/null || wget -q -O "$2" "$1"
    fi
}

# The newest published release. GitHub's "latest" leaves out pre-releases
# (the betas), so take the first of the release list instead. Drafts are
# not in it: they are only visible to the repository's owner.
newest_release() {
    if json=$(fetch "$API/releases?per_page=10" 2>/dev/null); then
        tag=$(printf '%s\n' "$json" | sed -n 's/^ *"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1)
    else
        # GitHub's API allows 60 calls an hour per address without a login,
        # and shared addresses run out. Then take the newest tag that has a
        # published release, that is a SHA256SUMS to download.
        tag=$(newest_tag_with_release) ||
            die "could not reach GitHub to find the newest release (try again, or use --version TAG)"
    fi
    if [ -z "$tag" ]; then
        if [ "$METHOD" = source ]; then
            warn "there is no published termos release yet: building the main branch"
            tag=main
        else
            die "there is no published termos release yet.
       Build it from source instead:  install.sh --source"
        fi
    fi
    printf '%s' "$tag"
}

newest_tag_with_release() {
    have git || return 1
    tags=$(git ls-remote --tags --refs "$GITHUB.git" 'v*' 2>/dev/null |
        sed 's|.*refs/tags/||' | sort -rV | head -n 15) || return 1
    [ -n "$tags" ] || return 1
    for t in $tags; do
        if fetch "$GITHUB/releases/download/$t/SHA256SUMS" >/dev/null 2>&1; then
            printf '%s' "$t"
            return 0
        fi
    done
    # Tags, but none published: let the caller say so.
    printf ''
}

# Fetch SHA256SUMS of a release into $WORK; fails if the release is missing.
fetch_sums() {
    fetch "$GITHUB/releases/download/$TAG/SHA256SUMS" >"$WORK/SHA256SUMS" 2>/dev/null ||
        die "release $TAG not found (or it has no SHA256SUMS): see $GITHUB/releases"
}

# The file name in SHA256SUMS that matches a shell pattern, if any.
asset_matching() {
    while read -r _sum name; do
        name=${name#\*}
        # shellcheck disable=SC2254
        case "$name" in $1) printf '%s' "$name"; return 0 ;; esac
    done <"$WORK/SHA256SUMS"
    return 1
}

# Download a release asset into $WORK and check it against SHA256SUMS.
get_asset() {
    say "Downloading $1"
    download "$GITHUB/releases/download/$TAG/$1" "$WORK/$1" ||
        die "download of $1 failed"
    want=$(awk -v f="$1" '{ n = $2; sub(/^\*/, "", n) } n == f { print $1 }' "$WORK/SHA256SUMS")
    [ -n "$want" ] || die "$1 is not listed in SHA256SUMS"
    if have sha256sum; then
        got=$(sha256sum "$WORK/$1" | cut -d' ' -f1)
    elif have shasum; then
        got=$(shasum -a 256 "$WORK/$1" | cut -d' ' -f1)
    else
        die "needs sha256sum to check the download"
    fi
    [ "$got" = "$want" ] || die "$1 does not match its SHA256SUMS checksum: not installing it"
    say "Checksum OK"
}

# ---- the system ----------------------------------------------------------

detect_os() {
    [ "$(uname -s)" = Linux ] || die "termos runs on Linux only"
    ARCH=$(uname -m)
}

# The package manager: apt, dnf, yum, zypper, pacman or none.
PKG=''
detect_pkg() {
    if have apt-get && have dpkg; then
        PKG=apt
    elif have dnf; then
        PKG=dnf
    elif have zypper; then
        PKG=zypper
    elif have yum; then
        PKG=yum
    elif have pacman; then
        PKG=pacman
    else
        PKG=none
    fi
}

pick_method() {
    if [ "$ARCH" != x86_64 ]; then
        say "No prebuilt termos for $ARCH yet: building it from source"
        METHOD=source
        return
    fi
    case "$PKG" in
        apt) METHOD=deb ;;
        dnf | yum | zypper) METHOD=rpm ;;
        pacman) METHOD=arch ;;
        *) METHOD=binary ;;
    esac
}

# How termos is installed now: deb, rpm, arch, files (manifest) or none.
installed_as() {
    if have dpkg-query && dpkg-query -W -f='${Status}' termos 2>/dev/null | grep -q 'ok installed'; then
        echo deb
    elif have rpm && rpm -q termos >/dev/null 2>&1; then
        echo rpm
    elif have pacman && pacman -Q termos >/dev/null 2>&1; then
        echo arch
    elif have pacman && pacman -Q termos-git >/dev/null 2>&1; then
        echo arch-git
    elif [ -f "$MANIFEST" ]; then
        echo files
    else
        echo none
    fi
}

pkg_install() { # files or package names
    case "$PKG" in
        apt) as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y "$@" ;;
        dnf) as_root dnf install -y "$@" ;;
        yum) as_root yum install -y "$@" ;;
        zypper) as_root zypper --non-interactive install --allow-unsigned-rpm "$@" ;;
        pacman) as_root pacman -U --noconfirm "$@" ;;
        *) return 1 ;;
    esac
}

repo_install() { # package names from the distribution
    case "$PKG" in
        apt) as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y "$@" ;;
        dnf) as_root dnf install -y "$@" ;;
        yum) as_root yum install -y "$@" ;;
        zypper) as_root zypper --non-interactive install "$@" ;;
        pacman) as_root pacman -S --needed --noconfirm "$@" ;;
        *) return 1 ;;
    esac
}

# ---- install -------------------------------------------------------------

# A package install would clash with files a binary or source install left.
remove_files_install() {
    if [ "$(installed_as)" = files ]; then
        say "Removing the earlier termos install from $MANIFEST first"
        remove_manifest
    fi
}

install_deb() {
    fetch_sums
    file=$(asset_matching 'termos_*_amd64.deb') ||
        die "release $TAG has no .deb; try --method binary or --source"
    get_asset "$file"
    remove_files_install
    say "Installing $file"
    # apt needs a path, not a bare name, to take a local file.
    pkg_install "$WORK/$file"
}

install_rpm() {
    fetch_sums
    file=$(asset_matching 'termos-*.x86_64.rpm') ||
        die "release $TAG has no .rpm; try --method binary or --source"
    get_asset "$file"
    remove_files_install
    say "Installing $file"
    pkg_install "$WORK/$file"
}

install_arch() {
    if have pacman && pacman -Q termos-git >/dev/null 2>&1; then
        die "termos-git is installed; remove it first (sudo pacman -R termos-git)"
    fi
    fetch_sums
    file=$(asset_matching 'termos-*-x86_64.pkg.tar.zst') || {
        warn "release $TAG has no Arch package: installing the static binary instead"
        install_files binary
        return
    }
    get_asset "$file"
    remove_files_install
    say "Installing $file"
    pkg_install "$WORK/$file"
}

# Copy termos and its files into place, as the packages do (the systemd
# unit and login-screen sessions point at /usr/bin/termos), and list them
# in the manifest. $1 is the directory laid out like the release tarball.
place_files() {
    src=$1
    case "$(installed_as)" in
        deb | rpm | arch | arch-git)
            die "termos is already installed as a package; remove it first (install.sh --uninstall)" ;;
    esac
    # Files an earlier binary or source install had that this one lacks
    # would be left behind otherwise.
    if [ -f "$MANIFEST" ]; then
        while read -r f; do
            [ -n "$f" ] && as_root rm -f "$f"
        done <"$MANIFEST"
    fi
    say "Installing termos into /usr"
    list="$WORK/manifest"
    : >"$list"
    put() { # mode source dest
        as_root install -D -m "$1" "$2" "$3"
        echo "$3" >>"$list"
    }
    put 755 "$src/termos" /usr/bin/termos
    put 755 "$src/termos-service" /usr/bin/termos-service
    put 644 "$src/systemd/termos@.service" /usr/lib/systemd/system/termos@.service
    put 644 "$src/profile.d/termos.sh" /etc/profile.d/termos.sh
    [ -f "$src/fish/termos.fish" ] &&
        put 644 "$src/fish/termos.fish" /usr/share/fish/vendor_conf.d/termos.fish
    for f in "$src"/wayland-sessions/*.desktop; do
        [ -f "$f" ] && put 644 "$f" "/usr/share/wayland-sessions/${f##*/}"
    done
    for f in README.md CHANGELOG.md config.example.toml; do
        [ -f "$src/$f" ] && put 644 "$src/$f" "/usr/share/doc/termos/$f"
    done
    for f in "$src"/docs/*.md; do
        [ -f "$f" ] && put 644 "$f" "/usr/share/doc/termos/docs/${f##*/}"
    done
    for f in "$src"/colors/*.toml; do
        [ -f "$f" ] && put 644 "$f" "/usr/share/doc/termos/colors/${f##*/}"
    done
    [ -f "$src/LICENSE" ] && put 644 "$src/LICENSE" /usr/share/licenses/termos/LICENSE
    echo "$MANIFEST" >>"$list"
    as_root install -D -m 644 "$list" "$MANIFEST"

    # What the packages' install scripts do.
    if ! grep -qxF /usr/bin/termos /etc/shells 2>/dev/null; then
        echo /usr/bin/termos | as_root tee -a /etc/shells >/dev/null
    fi
    if [ -d /run/systemd/system ]; then
        as_root systemctl daemon-reload || true
    fi
}

# The static musl binary from the release tarball.
install_binary() {
    fetch_sums
    file=$(asset_matching 'termos-*-x86_64-linux-musl.tar.gz') ||
        die "release $TAG has no static binary; try --source"
    get_asset "$file"
    mkdir "$WORK/unpack"
    tar xzf "$WORK/$file" -C "$WORK/unpack"
    dir=$(find "$WORK/unpack" -mindepth 1 -maxdepth 1 -type d | head -n 1)
    [ -x "$dir/termos" ] || die "$file does not hold termos"
    place_files "$dir"
}

install_files() {
    case "$1" in
        binary) install_binary ;;
        source) install_source ;;
    esac
}

# Build with cargo and lay the result out like the release tarball.
install_source() {
    have git || die "--source needs git"
    have cargo || die "--source needs Rust's cargo; get a current one from https://rustup.rs
       (Debian and Ubuntu's apt cargo is too old). Run this script as your
       own user, not with sudo, so it finds rustup's cargo."
    have cc || warn "no C compiler (cc) found; the build may need one (build-essential, gcc)"
    say "Getting the source ($TAG)"
    git clone --quiet --depth 1 --branch "$TAG" "$GITHUB.git" "$WORK/termos" ||
        die "could not clone $TAG from $GITHUB"
    say "Building termos (this takes a few minutes)"
    (cd "$WORK/termos" && cargo build --release --locked) || die "the build failed"
    s=$WORK/termos
    d=$WORK/tree
    mkdir -p "$d/systemd" "$d/profile.d" "$d/fish" "$d/wayland-sessions" "$d/docs" "$d/colors"
    cp "$s/target/release/termos" "$s/packaging/termos-service" "$d/"
    cp "$s/packaging/systemd/termos@.service" "$d/systemd/"
    cp "$s/packaging/profile.d/termos.sh" "$d/profile.d/"
    cp "$s"/packaging/fish/*.fish "$d/fish/" 2>/dev/null || true
    cp "$s"/packaging/wayland-sessions/*.desktop "$d/wayland-sessions/" 2>/dev/null || true
    cp "$s"/docs/*.md "$d/docs/" 2>/dev/null || true
    cp "$s"/colors/*.toml "$d/colors/" 2>/dev/null || true
    for f in README.md CHANGELOG.md LICENSE config.example.toml; do
        cp "$s/$f" "$d/" 2>/dev/null || true
    done
    place_files "$d"
}

# ---- extras and login ----------------------------------------------------

install_extras() {
    if [ "$PKG" = none ]; then
        warn "no known package manager: install cage, foot, wlr-randr, gpm and kbd yourself if you want them"
        return
    fi
    # Packages one at a time: a name a distribution lacks (apt fails the
    # whole list then) only skips that one.
    for p in "$@"; do
        repo_install "$p" || warn "could not install $p from your distribution's packages"
    done
}

offer_extras() {
    case "$EXTRAS" in
        yes) install_extras kbd gpm cage foot wlr-randr; return ;;
        no) return ;;
    esac
    can_ask || return 0
    want=''
    ask "Install gpm, for the mouse on a bare TTY?" n && want="$want gpm"
    ask "Install cage, foot and wlr-randr, to pick termos on the graphical login screen?" n &&
        want="$want cage foot wlr-randr"
    if ! have setfont; then
        ask "Install kbd, for console fonts on a bare TTY?" y && want="$want kbd"
    fi
    # shellcheck disable=SC2086
    [ -n "$want" ] && install_extras $want
    return 0
}

offer_login() {
    if [ -z "$ENABLE_TTY" ]; then
        can_ask || return 0
        ask "Start termos on a TTY after you log in there (termos-service enable)?" n || return 0
        ENABLE_TTY=$(ask_value "Which TTY? On a desktop, tty1 and tty2 are usually taken by it." tty3)
        if ask "Boot straight into termos there, with no password (autologin)?" n; then
            AUTOLOGIN=$(ask_value "As which user?" "${SUDO_USER:-$(id -un)}")
        fi
    fi
    if [ -n "$AUTOLOGIN" ]; then
        set -- --autologin "$AUTOLOGIN"
    else
        set --
    fi
    as_root termos-service enable "$ENABLE_TTY" "$@" ||
        warn "termos-service enable $ENABLE_TTY $* failed; termos is installed, try it again by hand"
}

# ---- uninstall -----------------------------------------------------------

# Hand every TTY termos runs on back to the plain login prompt.
disable_ttys() {
    have termos-service || return 0
    ttys=''
    [ -f /etc/termos/login-ttys ] && ttys=$(cat /etc/termos/login-ttys)
    for unit in /etc/systemd/system/*.wants/termos@tty*.service; do
        [ -e "$unit" ] || continue
        t=${unit##*/termos@}
        ttys="$ttys ${t%.service}"
    done
    # shellcheck disable=SC2086
    for t in $(printf '%s\n' $ttys | sort -u); do
        say "Turning termos off on $t"
        as_root termos-service disable "$t" || warn "termos-service disable $t failed"
    done
}

remove_manifest() {
    while read -r f; do
        [ -n "$f" ] && as_root rm -f "$f"
    done <"$MANIFEST"
    for d in /usr/share/doc/termos/docs /usr/share/doc/termos/colors /usr/share/doc/termos \
        /usr/share/licenses/termos /usr/share/termos; do
        [ -d "$d" ] && as_root rmdir "$d" 2>/dev/null || true
    done
    # What the packages' remove scripts do.
    if [ -f /etc/shells ]; then
        as_root sed -i '\|^/usr/bin/termos$|d' /etc/shells
    fi
    for f in /etc/zsh/zprofile /etc/zprofile; do
        if [ -f "$f" ]; then
            as_root sed -i '/^# termos login hook (termos-service)$/,+1d' "$f" || true
        fi
    done
    if [ -d /run/systemd/system ]; then
        as_root systemctl daemon-reload || true
    fi
}

uninstall() {
    how=$(installed_as)
    [ "$how" = none ] && die "termos is not installed (or not by a package or this script)"
    if [ -n "${TERMOS:-}" ]; then
        warn "you are inside termos; it keeps running until you quit it"
    fi
    disable_ttys
    case "$how" in
        deb) as_root env DEBIAN_FRONTEND=noninteractive apt-get remove -y termos ;;
        rpm)
            if have dnf; then as_root dnf remove -y termos
            elif have zypper; then as_root zypper --non-interactive remove termos
            elif have yum; then as_root yum remove -y termos
            else as_root rpm -e termos; fi ;;
        arch) as_root pacman -R --noconfirm termos ;;
        arch-git) as_root pacman -R --noconfirm termos-git ;;
        files) remove_manifest ;;
    esac
    say "termos is removed. Your settings in ~/.config/termos are kept; delete that folder to remove them too."
}

# ---- main ----------------------------------------------------------------

TAG='' METHOD='' EXTRAS=ask ENABLE_TTY='' AUTOLOGIN='' UNINSTALL=0
while [ $# -gt 0 ]; do
    case "$1" in
        --version) [ $# -ge 2 ] || die "--version needs a tag"; TAG=$2; shift ;;
        --version=*) TAG=${1#*=} ;;
        --method) [ $# -ge 2 ] || die "--method needs a value"; METHOD=$2; shift ;;
        --method=*) METHOD=${1#*=} ;;
        --source) METHOD=source ;;
        --extras) EXTRAS=yes ;;
        --no-extras) EXTRAS=no ;;
        --enable) [ $# -ge 2 ] || die "--enable needs a TTY such as tty3"; ENABLE_TTY=$2; shift ;;
        --enable=*) ENABLE_TTY=${1#*=} ;;
        --autologin) [ $# -ge 2 ] || die "--autologin needs a user"; AUTOLOGIN=$2; shift ;;
        --autologin=*) AUTOLOGIN=${1#*=} ;;
        -y | --yes) ASSUME_YES=1 ;;
        --uninstall) UNINSTALL=1 ;;
        -h | --help) usage; exit 0 ;;
        *) usage >&2; die "unknown option: $1" ;;
    esac
    shift
done

case "$METHOD" in
    '' | deb | rpm | arch | binary | source) ;;
    *) die "--method must be deb, rpm, arch, binary or source" ;;
esac
if [ -n "$AUTOLOGIN" ] && [ -z "$ENABLE_TTY" ]; then
    die "--autologin needs --enable TTY"
fi
case "$ENABLE_TTY" in
    '' | tty[1-9] | tty1[0-2]) ;;
    *) die "--enable takes a TTY name such as tty3 (tty1 to tty12)" ;;
esac

detect_os
detect_pkg
setup_sudo

if [ "$UNINSTALL" = 1 ]; then
    uninstall
    exit 0
fi

WORK=$(mktemp -d "${TMPDIR:-/tmp}/termos-install.XXXXXX")
trap 'rm -rf "$WORK"' EXIT INT TERM

[ -n "$METHOD" ] || pick_method
case "$METHOD" in
    deb) [ "$PKG" = apt ] || die "--method deb needs apt (Debian, Ubuntu)" ;;
    rpm) case "$PKG" in dnf | yum | zypper) ;; *) die "--method rpm needs dnf, yum or zypper" ;; esac ;;
    arch) [ "$PKG" = pacman ] || die "--method arch needs pacman" ;;
esac
if [ "$METHOD" != source ] && [ "$ARCH" != x86_64 ]; then
    die "releases are built for x86_64 only; use --source on $ARCH"
fi

[ -n "$TAG" ] || TAG=$(newest_release)
case "$METHOD" in
    deb) install_deb ;;
    rpm) install_rpm ;;
    arch) install_arch ;;
    binary | source) install_files "$METHOD" ;;
esac

have termos || die "termos was installed but is not on PATH"
say "Installed $(termos --version 2>/dev/null || echo termos)"

offer_extras
offer_login

cat >&2 <<EOF

${BOLD}termos is installed.${RESET} Start it with:  termos
Keys: Ctrl-a, then ? for help.  Docs: $GITHUB#readme
Start it at login:  sudo termos-service enable tty3 --now
Remove it again:    curl -fsSL https://raw.githubusercontent.com/$REPO/main/install.sh | sh -s -- --uninstall
EOF
