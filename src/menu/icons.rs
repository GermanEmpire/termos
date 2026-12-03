//! Icons: small ASCII pictures shown next to a menu's list for the picked
//! item. Each is a text file in the icons directory
//! (`~/.config/termos/icons/` by default), named after the item: for the
//! launcher, the app's name (`htop.txt`, `Midnight Commander.txt`), the
//! name in lower case with dashes for spaces (`midnight-commander.txt`),
//! or the program (`mc.txt`).

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::config::wallpaper_lines;

/// The most of an icon file that is read; the rest is ignored.
const MAX_BYTES: u64 = 16 * 1024;
/// The most lines and columns kept of an icon. The menu cuts what does not
/// fit on screen anyway; this only bounds memory for a runaway file.
const MAX_LINES: usize = 64;
const MAX_COLUMNS: usize = 128;

/// An icon's lines, ready to draw: tabs expanded, control characters gone
/// (so an icon cannot send escape codes to the terminal).
pub type Icon = Rc<Vec<String>>;

/// The icons directory, listed once when a menu opens.
#[derive(Debug, Default)]
pub struct Icons {
    dir: Option<PathBuf>,
    names: HashSet<String>,
}

impl Icons {
    /// List the `.txt` files in `dir`. A missing directory means no icons.
    pub fn load(dir: Option<PathBuf>) -> Self {
        let mut names = HashSet::new();
        if let Some(dir) = &dir
            && let Ok(entries) = std::fs::read_dir(dir)
        {
            for entry in entries.flatten() {
                if let Ok(name) = entry.file_name().into_string()
                    && let Some(stem) = name.strip_suffix(".txt")
                {
                    names.insert(stem.to_string());
                }
            }
        }
        Self { dir, names }
    }

    /// The first icon there is for any of these names, tried in order. A
    /// name is tried as written, then in lower case with dashes for
    /// spaces. An empty or unreadable file is no icon.
    pub fn find(&self, names: &[&str]) -> Option<Icon> {
        let dir = self.dir.as_ref()?;
        for name in names {
            let name = name.trim();
            // A name with a slash would point outside the directory.
            if name.is_empty() || name.contains('/') {
                continue;
            }
            for candidate in [name.to_string(), slug(name)] {
                if self.names.contains(&candidate)
                    && let Some(icon) = read(&dir.join(format!("{candidate}.txt")))
                {
                    return Some(icon);
                }
            }
        }
        None
    }
}

/// `Midnight Commander` -> `midnight-commander`.
fn slug(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase()
}

fn read(path: &Path) -> Option<Icon> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES).read_to_end(&mut bytes).ok()?;
    let mut lines = wallpaper_lines(&String::from_utf8_lossy(&bytes));
    lines.truncate(MAX_LINES);
    for line in &mut lines {
        if let Some((at, _)) = line.char_indices().nth(MAX_COLUMNS) {
            line.truncate(at);
        }
    }
    (!lines.is_empty()).then(|| Rc::new(lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("termos-icons-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finds_by_name_slug_or_program() {
        let d = dir("find");
        std::fs::write(d.join("htop.txt"), "\n [htop]\n\n").unwrap();
        std::fs::write(d.join("midnight-commander.txt"), "MC").unwrap();
        std::fs::write(d.join("empty.txt"), "\n\n").unwrap();
        std::fs::write(d.join("vim.md"), "not an icon").unwrap();
        let icons = Icons::load(Some(d.clone()));
        assert_eq!(*icons.find(&["htop"]).unwrap(), [" [htop]"]);
        assert_eq!(*icons.find(&["Midnight Commander", "mc"]).unwrap(), ["MC"]);
        assert_eq!(*icons.find(&["Nope", "htop"]).unwrap(), [" [htop]"]);
        assert!(icons.find(&["empty"]).is_none());
        assert!(icons.find(&["vim"]).is_none());
        assert!(icons.find(&["../htop"]).is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn icons_are_cleaned_and_bounded() {
        let d = dir("clean");
        let big = format!("a\x1b[31mb\tc\n{}", "x\n".repeat(500));
        std::fs::write(d.join("big.txt"), big).unwrap();
        std::fs::write(d.join("wide.txt"), "w".repeat(1000)).unwrap();
        let icons = Icons::load(Some(d.clone()));
        let icon = icons.find(&["big"]).unwrap();
        assert_eq!(icon[0], "a[31mb  c");
        assert_eq!(icon.len(), MAX_LINES);
        assert_eq!(icons.find(&["wide"]).unwrap()[0].len(), MAX_COLUMNS);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn no_directory_no_icons() {
        let icons = Icons::load(Some(PathBuf::from("/nonexistent/termos/icons")));
        assert!(icons.find(&["htop"]).is_none());
        assert!(Icons::load(None).find(&["htop"]).is_none());
    }
}
