//! The Linux console font, set from `[console]` in the config.
//!
//! Only a real virtual console (a bare TTY) has a font termos can change;
//! in a terminal emulator, over SSH or in tmux the emulator owns the font,
//! so the setting is skipped there without a word. termos loads the font
//! with `setfont` (from the kbd package), which knows every font format
//! and the system's font directories, saves the font that was there first
//! (`setfont -O`) and puts it back when termos quits, unless
//! `restore_font = false`.
//!
//! Console fonts are bitmaps: a bigger size is another font file
//! (Terminus comes in heights 12 to 32), so `size` picks the file of
//! that height in the `font` family.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;

/// `[console]`: the bare TTY's font.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConsoleConfig {
    /// A console font: a name such as `Uni2-Terminus32x16` (looked up in
    /// the system's font directories), a family such as `Uni2-Terminus`
    /// together with `size`, or a path to a font file. Empty: leave the
    /// font alone (or pick the Terminus family when `size` is set).
    pub font: String,
    /// The font's height in pixels, such as 16 or 32: picks the font of
    /// that size in the `font` family. 0: the size is in `font`.
    pub size: u8,
    /// Put back the font that was there before when termos quits.
    pub restore_font: bool,
}

impl Default for ConsoleConfig {
    fn default() -> Self {
        Self {
            font: String::new(),
            size: 0,
            restore_font: true,
        }
    }
}

/// Where Linux distributions keep console fonts: Debian and Ubuntu, Arch,
/// Fedora and openSUSE.
const FONT_DIRS: &[&str] = &[
    "/usr/share/consolefonts",
    "/usr/share/kbd/consolefonts",
    "/usr/lib/kbd/consolefonts",
];

/// The families tried, in order, when only `size` is set. Uni2 and Lat2
/// cover Western and Central European letters and the box-drawing
/// characters of the window frames; `ter-v` is Terminus as Fedora and
/// Arch ship it.
const DEFAULT_FAMILIES: &[&str] = &["Uni2-Terminus", "Lat2-Terminus", "ter-v"];

impl ConsoleConfig {
    /// Settings that can be wrong without looking at the system.
    pub fn check(&self) -> anyhow::Result<()> {
        if self.size != 0 && is_path(&self.font) {
            anyhow::bail!(
                "[console]: `size` picks a font by family name, so `font` must be a name \
                 such as \"Uni2-Terminus\", not a file"
            );
        }
        Ok(())
    }

    fn wanted(&self) -> bool {
        !self.font.trim().is_empty() || self.size != 0
    }
}

fn is_path(font: &str) -> bool {
    font.contains('/') || font.starts_with('~')
}

/// Why the font could not be set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontError {
    pub message: String,
    /// The console may not be ready yet (early at boot, before the
    /// framebuffer console takes over from the boot one, the kernel
    /// answers "Function not implemented"), so trying again later can
    /// work. A font that is not there is not transient.
    pub transient: bool,
}

impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<String> for FontError {
    fn from(message: String) -> Self {
        Self {
            message,
            transient: false,
        }
    }
}

/// The console's font as termos changed it, and the one to put back.
#[derive(Debug, Default)]
pub struct ConsoleFont {
    /// The font file `setfont` was asked to load last, None while the
    /// console has its own font.
    current: Option<String>,
    /// The font that was there before termos changed it.
    saved: Option<PathBuf>,
    restore: bool,
}

impl ConsoleFont {
    /// Put `config` in force: load its font, or put back the console's
    /// own font when `[console]` no longer sets one. Returns whether the
    /// font changed (the screen size in cells may have changed with it),
    /// or what went wrong. Does nothing off a real virtual console.
    pub fn apply(
        &mut self,
        config: &ConsoleConfig,
        config_dir: Option<&Path>,
    ) -> Result<bool, FontError> {
        self.restore = config.restore_font;
        if !config.wanted() {
            return Ok(self.put_back(true));
        }
        if !is_virtual_console() {
            return Ok(false);
        }
        let font = resolve(config, config_dir, FONT_DIRS)?;
        if self.current.as_deref() == Some(font.as_str()) {
            return Ok(false);
        }
        let mut args = Vec::new();
        let saved = match &self.saved {
            Some(_) => None,
            None => {
                let path = save_path();
                args.push("-O".to_string());
                args.push(path.to_string_lossy().into_owned());
                Some(path)
            }
        };
        args.push(font.clone());
        let result = setfont(&args);
        let result = match (result, saved) {
            (Ok(()), saved) => {
                if saved.is_some() {
                    self.saved = saved;
                }
                Ok(())
            }
            (Err(err), Some(path)) => {
                let _ = std::fs::remove_file(&path);
                // Saving the old font can fail where loading works (the
                // console reads no font back): load it anyway, it just
                // stays after termos quits.
                setfont(std::slice::from_ref(&font)).map_err(|_| err)
            }
            (Err(err), None) => Err(err),
        };
        match result {
            Ok(()) => {
                self.current = Some(font);
                Ok(true)
            }
            Err(message) => Err(FontError {
                transient: is_transient(&message),
                message,
            }),
        }
    }

    /// termos quits: put back the font the console had before, unless
    /// `restore_font = false`. Safe to call more than once.
    pub fn quit(&mut self) {
        let restore = self.restore;
        self.put_back(restore);
    }

    /// Put back the console's own font (when `load`), and forget it.
    /// Returns whether the font changed.
    fn put_back(&mut self, load: bool) -> bool {
        let Some(saved) = self.saved.take() else {
            return false;
        };
        let changed = self.current.take().is_some()
            && load
            && setfont(&[saved.to_string_lossy().into_owned()]).is_ok();
        let _ = std::fs::remove_file(&saved);
        changed
    }
}

impl Drop for ConsoleFont {
    fn drop(&mut self) {
        self.quit();
    }
}

/// Where the console's own font is kept while termos runs.
fn save_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|d| d.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    dir.join(format!("termos-console-font-{}.psf", std::process::id()))
}

/// What to hand `setfont`: a font file path, or a font name it finds
/// itself.
fn resolve(
    config: &ConsoleConfig,
    config_dir: Option<&Path>,
    dirs: &[&str],
) -> Result<String, String> {
    let font = config.font.trim();
    if config.size == 0 {
        if is_path(font) {
            let path = crate::config::resolve_path(font, config_dir)
                .ok_or_else(|| format!("cannot find the font file {font}"))?;
            return Ok(path.to_string_lossy().into_owned());
        }
        return Ok(font.to_string());
    }
    let families: Vec<&str> = if font.is_empty() {
        DEFAULT_FAMILIES.to_vec()
    } else {
        vec![font]
    };
    let names = font_names(dirs);
    for family in &families {
        if let Some(name) = pick(&names, family, config.size) {
            return Ok(name);
        }
    }
    let family = if font.is_empty() { "Terminus" } else { font };
    let sizes: Vec<String> = families
        .iter()
        .flat_map(|f| sizes(&names, f))
        .map(|s| s.to_string())
        .collect();
    let mut sizes = sizes;
    sizes.sort_by_key(|s| s.parse::<u16>().unwrap_or(0));
    sizes.dedup();
    if sizes.is_empty() {
        Err(format!(
            "no {family} console font found (on Ubuntu: sudo apt install console-setup)"
        ))
    } else {
        Err(format!(
            "no {family} console font in size {} (sizes: {})",
            config.size,
            sizes.join(", ")
        ))
    }
}

/// The font names in the system's font directories, without `.psf.gz`.
fn font_names(dirs: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = dirs
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .map(|name| stem(&name).to_string())
        .collect();
    names.sort();
    names.dedup();
    names
}

fn stem(file: &str) -> &str {
    let file = file.strip_suffix(".gz").unwrap_or(file);
    file.strip_suffix(".psfu")
        .or_else(|| file.strip_suffix(".psf"))
        .unwrap_or(file)
}

/// What follows the size in a font name of the family: nothing
/// (`Lat2-Terminus16`), the width (`Uni2-Terminus32x16`) or `n` for the
/// normal weight (`ter-v32n`). Bold and other variants do not count.
fn size_suffix_ok(rest: &str) -> bool {
    rest.is_empty()
        || rest == "n"
        || rest
            .strip_prefix('x')
            .is_some_and(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()))
}

/// The font of `family` in `size`.
fn pick(names: &[String], family: &str, size: u8) -> Option<String> {
    let prefix = format!("{family}{size}");
    names
        .iter()
        .find(|name| name.strip_prefix(&prefix).is_some_and(size_suffix_ok))
        .cloned()
}

/// The sizes `family` comes in.
fn sizes(names: &[String], family: &str) -> Vec<u16> {
    names
        .iter()
        .filter_map(|name| {
            let rest = name.strip_prefix(family)?;
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            let size = rest[..digits].parse().ok()?;
            size_suffix_ok(&rest[digits..]).then_some(size)
        })
        .collect()
}

/// Whether a setfont error says the console cannot do fonts right now,
/// rather than that the font is wrong: the kernel's ENOSYS (no font
/// support in the console driver yet), EBUSY or EINVAL (the console is
/// in graphics mode, such as while the boot splash holds it), EAGAIN.
fn is_transient(message: &str) -> bool {
    [
        "Function not implemented",
        "Device or resource busy",
        "Invalid argument",
        "Resource temporarily unavailable",
    ]
    .iter()
    .any(|m| message.contains(m))
}

/// Run `setfont` on the console termos runs on (its standard input).
fn setfont(args: &[String]) -> Result<(), String> {
    let output = Command::new("setfont")
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| match err.kind() {
            std::io::ErrorKind::NotFound => {
                "setfont is not installed (it comes with the kbd package)".to_string()
            }
            _ => format!("cannot run setfont: {err}"),
        })?;
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    let line = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim().trim_start_matches("setfont:").trim().to_string())
        .unwrap_or_else(|| format!("setfont failed ({})", output.status));
    Err(line)
}

/// Whether termos runs on a Linux virtual console: only there does the
/// keyboard-type ioctl answer.
#[cfg(target_os = "linux")]
pub fn is_virtual_console() -> bool {
    const KDGKBTYPE: libc::c_ulong = 0x4B33;
    let mut kind: libc::c_char = 0;
    // SAFETY: KDGKBTYPE writes one char to the pointer it is given.
    unsafe { libc::ioctl(0, KDGKBTYPE as _, &mut kind) == 0 }
}

#[cfg(not(target_os = "linux"))]
pub fn is_virtual_console() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = list.iter().map(|n| stem(n).to_string()).collect();
        v.sort();
        v
    }

    #[test]
    fn size_picks_the_file_of_that_height() {
        let n = names(&[
            "Lat2-Terminus12x6.psf.gz",
            "Lat2-Terminus16.psf.gz",
            "Lat2-Terminus32x16.psf.gz",
            "Lat2-TerminusBold32x16.psf.gz",
            "ter-v32b.psf.gz",
            "ter-v32n.psf.gz",
        ]);
        assert_eq!(
            pick(&n, "Lat2-Terminus", 16).as_deref(),
            Some("Lat2-Terminus16")
        );
        assert_eq!(
            pick(&n, "Lat2-Terminus", 32).as_deref(),
            Some("Lat2-Terminus32x16")
        );
        assert_eq!(pick(&n, "Lat2-Terminus", 1), None);
        assert_eq!(
            pick(&n, "Lat2-TerminusBold", 32).as_deref(),
            Some("Lat2-TerminusBold32x16")
        );
        assert_eq!(pick(&n, "ter-v", 32).as_deref(), Some("ter-v32n"));
        assert_eq!(sizes(&n, "Lat2-Terminus"), vec![12, 16, 32]);
    }

    #[test]
    fn missing_size_lists_the_sizes_there_are() {
        let dir = std::env::temp_dir().join(format!("termos-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in [
            "Uni2-Terminus16.psf.gz",
            "Uni2-Terminus32x16.psf.gz",
            "Uni2-Terminus20x10.psf.gz",
        ] {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        let dirs = [dir.to_str().unwrap()];
        let cfg = |font: &str, size| ConsoleConfig {
            font: font.into(),
            size,
            restore_font: true,
        };
        assert_eq!(
            resolve(&cfg("", 32), None, &dirs).unwrap(),
            "Uni2-Terminus32x16"
        );
        assert_eq!(
            resolve(&cfg("Uni2-Terminus", 20), None, &dirs).unwrap(),
            "Uni2-Terminus20x10"
        );
        assert_eq!(
            resolve(&cfg("Uni2-Terminus", 18), None, &dirs).unwrap_err(),
            "no Uni2-Terminus console font in size 18 (sizes: 16, 20, 32)"
        );
        assert!(
            resolve(&cfg("Foo", 16), None, &dirs)
                .unwrap_err()
                .starts_with("no Foo console font found")
        );
        // Without size, a name goes to setfont as it is, a path is resolved.
        assert_eq!(
            resolve(&cfg("Lat2-Terminus16", 0), None, &dirs).unwrap(),
            "Lat2-Terminus16"
        );
        assert_eq!(
            resolve(&cfg("fonts/my.psf", 0), Some(Path::new("/etc/x")), &dirs).unwrap(),
            "/etc/x/fonts/my.psf"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn size_with_a_font_file_is_an_error() {
        let cfg = ConsoleConfig {
            font: "~/my.psf".into(),
            size: 16,
            restore_font: true,
        };
        assert!(cfg.check().is_err());
        assert!(ConsoleConfig::default().check().is_ok());
    }

    #[test]
    fn a_console_not_ready_is_tried_again() {
        assert!(is_transient(
            "kdfontop.c:92 get_font_kdfontop: ioctl(KDFONTOP): Function not implemented"
        ));
        assert!(!is_transient("Cannot open font file Foo16"));
    }

    #[test]
    fn nothing_set_changes_nothing() {
        let mut font = ConsoleFont::default();
        assert_eq!(font.apply(&ConsoleConfig::default(), None), Ok(false));
    }
}
