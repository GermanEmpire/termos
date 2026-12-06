//! The screen resolution and scale of the login-screen session, from
//! `[graphical] resolution`, `scale` and `output`. The kiosk compositor
//! (cage) has no options for them, so termos sets them from inside the
//! session with `wlr-randr` (the wlr-output-management protocol), once it
//! starts and whenever the settings change. The terminal fills the screen
//! again on its own, and termos follows the new size like any resize.
//!
//! cage before 0.2 (Ubuntu 24.04 ships 0.1.5) aborts when an output it
//! shows is configured again, so there each output is turned off first
//! and then on with the new mode, which it takes.

use std::fmt;
use std::process::{Command, Stdio};

use serde::Deserialize;

/// `resolution`: the screen's preferred mode, or a size with an optional
/// refresh rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(try_from = "String")]
pub enum Resolution {
    #[default]
    Auto,
    Size {
        width: u32,
        height: u32,
        /// The refresh rate in mHz, as wlr-randr counts it.
        refresh: Option<u32>,
    },
}

impl Resolution {
    /// `auto`, `1920x1080`, `1920x1080@60`, `1920x1080@59.951Hz`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.is_empty() || text.eq_ignore_ascii_case("auto") {
            return Ok(Resolution::Auto);
        }
        let bad = || {
            format!(
                "resolution {text:?}: expected \"auto\", WIDTHxHEIGHT such as \
                 \"1920x1080\", or WIDTHxHEIGHT@HZ such as \"1920x1080@60\""
            )
        };
        let (size, hz) = match text.split_once('@') {
            Some((size, hz)) => (size, Some(hz)),
            None => (text, None),
        };
        let (w, h) = size.split_once(['x', 'X']).ok_or_else(bad)?;
        let width: u32 = w.trim().parse().map_err(|_| bad())?;
        let height: u32 = h.trim().parse().map_err(|_| bad())?;
        if width == 0 || height == 0 {
            return Err(bad());
        }
        let refresh = match hz {
            None => None,
            Some(hz) => {
                let hz = hz.trim();
                let hz = hz
                    .strip_suffix("Hz")
                    .or_else(|| hz.strip_suffix("hz"))
                    .unwrap_or(hz);
                let hz: f64 = hz.trim().parse().map_err(|_| bad())?;
                if !(hz > 0.0 && hz < 1000.0) {
                    return Err(bad());
                }
                Some((hz * 1000.0).round() as u32)
            }
        };
        Ok(Resolution::Size {
            width,
            height,
            refresh,
        })
    }
}

impl TryFrom<String> for Resolution {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        Resolution::parse(&text)
    }
}

impl fmt::Display for Resolution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Resolution::Auto => f.write_str("auto"),
            Resolution::Size {
                width,
                height,
                refresh: None,
            } => write!(f, "{width}x{height}"),
            Resolution::Size {
                width,
                height,
                refresh: Some(mhz),
            } => write!(f, "{width}x{height}@{}", hz(*mhz)),
        }
    }
}

/// mHz as Hz, without needless decimals: `60`, `59.951`.
pub fn hz(mhz: u32) -> String {
    let (whole, frac) = (mhz / 1000, mhz % 1000);
    if frac == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{frac:03}")
            .trim_end_matches('0')
            .to_string()
    }
}

/// What the session should show: the three `[graphical]` keys.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    pub resolution: Resolution,
    pub scale: f32,
    /// One output's name, or empty for every output.
    pub output: String,
}

impl Wanted {
    /// The settings termos leaves alone when wlr-randr is missing.
    fn is_default(&self) -> bool {
        self.resolution == Resolution::Auto && (self.scale - 1.0).abs() < 0.001
    }
}

/// A mode of an output, from `wlr-randr`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    /// mHz; 0 when the output gives none.
    pub refresh: u32,
    pub preferred: bool,
    pub current: bool,
}

impl Mode {
    /// As `--mode` takes it: `1920x1080@59.951Hz`.
    fn arg(&self) -> String {
        if self.refresh == 0 {
            format!("{}x{}", self.width, self.height)
        } else {
            format!(
                "{}x{}@{}.{:03}Hz",
                self.width,
                self.height,
                self.refresh / 1000,
                self.refresh % 1000
            )
        }
    }

    /// The `resolution` value that picks this mode.
    pub fn resolution(&self) -> Resolution {
        Resolution::Size {
            width: self.width,
            height: self.height,
            refresh: (self.refresh > 0).then_some(self.refresh),
        }
    }
}

/// An output (screen), from `wlr-randr`.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub name: String,
    pub enabled: bool,
    pub modes: Vec<Mode>,
    pub scale: f32,
}

/// Read what `wlr-randr` prints:
///
/// ```text
/// eDP-1 "Chimei Innolux Corporation 0x14D4 (eDP-1)"
///   Enabled: yes
///   Modes:
///     1920x1080 px, 60.008999 Hz (preferred, current)
///     1680x1050 px, 59.954000 Hz
///   Scale: 1.000000
/// ```
pub fn parse_outputs(text: &str) -> Vec<Output> {
    let mut outputs: Vec<Output> = Vec::new();
    let mut in_modes = false;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('\t') {
            let name = line.split_whitespace().next().unwrap_or("").to_string();
            outputs.push(Output {
                name,
                enabled: true,
                modes: Vec::new(),
                scale: 1.0,
            });
            in_modes = false;
            continue;
        }
        let Some(out) = outputs.last_mut() else {
            continue;
        };
        let line = line.trim();
        // Mode lines have no colon; every other line is `Key: value`.
        if let Some((key, value)) = line.split_once(':') {
            in_modes = key == "Modes";
            match key {
                "Enabled" => out.enabled = value.trim() == "yes",
                "Scale" => out.scale = value.trim().parse().unwrap_or(1.0),
                _ => {}
            }
            continue;
        }
        if in_modes && let Some(mode) = parse_mode(line) {
            out.modes.push(mode);
        }
    }
    outputs
}

/// `1920x1080 px, 60.008999 Hz (preferred, current)`.
fn parse_mode(line: &str) -> Option<Mode> {
    let (size, rest) = line.split_once(" px")?;
    let (w, h) = size.trim().split_once('x')?;
    let refresh = rest
        .trim_start_matches(',')
        .split_whitespace()
        .next()
        .and_then(|hz| hz.parse::<f64>().ok())
        .map_or(0, |hz| (hz * 1000.0).round() as u32);
    let flags = rest.split_once('(').map_or("", |(_, f)| f);
    Some(Mode {
        width: w.trim().parse().ok()?,
        height: h.trim().parse().ok()?,
        refresh,
        preferred: flags.contains("preferred"),
        current: flags.contains("current"),
    })
}

/// The `wlr-randr` arguments (after `--output NAME`) that each output
/// needs; outputs already as wanted are left out.
pub fn plan(wanted: &Wanted, outputs: &[Output]) -> Result<Vec<(String, Vec<String>)>, String> {
    let name = wanted.output.trim();
    let targets: Vec<&Output> = outputs
        .iter()
        .filter(|o| o.enabled && (name.is_empty() || o.name == name))
        .collect();
    if targets.is_empty() {
        let names: Vec<&str> = outputs.iter().map(|o| o.name.as_str()).collect();
        return Err(if name.is_empty() {
            "no screen is on".into()
        } else {
            format!("no screen {name:?} (there are: {})", names.join(", "))
        });
    }
    let scale = if wanted.scale > 0.0 {
        wanted.scale
    } else {
        1.0
    };
    let mut changes = Vec::new();
    for out in targets {
        let current = out.modes.iter().find(|m| m.current);
        let mut args = Vec::new();
        match wanted.resolution {
            Resolution::Auto => {
                if let Some(p) = out.modes.iter().find(|m| m.preferred)
                    && current != Some(p)
                {
                    args.extend(["--mode".to_string(), p.arg()]);
                }
            }
            Resolution::Size {
                width,
                height,
                refresh,
            } => {
                let close = |m: &&Mode| match refresh {
                    // The listed rate may be 60.008 for "60".
                    Some(r) => m.refresh.abs_diff(r) <= 500,
                    None => true,
                };
                let sized: Vec<&Mode> = out
                    .modes
                    .iter()
                    .filter(|m| m.width == width && m.height == height)
                    .filter(close)
                    .collect();
                // The exact rate, else the current or preferred mode of
                // that size, else the first listed (usually the fastest).
                let pick = sized
                    .iter()
                    .find(|m| refresh.is_some_and(|r| m.refresh == r))
                    .or_else(|| sized.iter().find(|m| m.current))
                    .or_else(|| sized.iter().find(|m| m.preferred))
                    .or_else(|| sized.first())
                    .copied();
                match pick {
                    Some(m) if Some(m) == current => {}
                    Some(m) => args.extend(["--mode".to_string(), m.arg()]),
                    None => {
                        let custom = match refresh {
                            Some(r) => format!("{width}x{height}@{}.{:03}Hz", r / 1000, r % 1000),
                            None => format!("{width}x{height}"),
                        };
                        args.extend(["--custom-mode".to_string(), custom]);
                    }
                }
            }
        }
        if (out.scale - scale).abs() >= 0.001 {
            args.extend(["--scale".to_string(), format!("{scale}")]);
        }
        if !args.is_empty() {
            changes.push((out.name.clone(), args));
        }
    }
    Ok(changes)
}

/// The outputs, from `wlr-randr`. `None`: it is not installed.
pub fn outputs() -> Option<Result<Vec<Output>, String>> {
    let out = match Command::new("wlr-randr")
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(out) => out,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Err(err) => return Some(Err(format!("wlr-randr: {err}"))),
    };
    if !out.status.success() {
        return Some(Err(failure(&out.stderr)));
    }
    Some(Ok(parse_outputs(&String::from_utf8_lossy(&out.stdout))))
}

fn failure(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let line = text.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("");
    if line.contains("not supported") || line.contains("output manager") {
        return "the compositor does not let termos set the resolution".into();
    }
    format!("wlr-randr: {}", line.trim())
}

fn randr(args: &[String]) -> Result<(), String> {
    let out = Command::new("wlr-randr")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("wlr-randr: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(failure(&out.stderr))
    }
}

/// Whether the compositor needs each output turned off before it takes
/// a new mode: cage before 0.2 (or one whose version can't be read).
pub fn needs_off_first(compositor: &str) -> bool {
    let argv = crate::menu::common::split(compositor);
    let Some(program) = argv.first() else {
        return false;
    };
    if std::path::Path::new(program)
        .file_name()
        .is_none_or(|n| n != "cage")
    {
        return false;
    }
    let version = Command::new(program)
        .arg("-v")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    version.as_deref().and_then(cage_version) < Some((0, 2))
}

/// `Cage version 0.1.5` → (0, 1).
fn cage_version(text: &str) -> Option<(u32, u32)> {
    let v = text
        .split_whitespace()
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))?;
    let mut parts = v.split('.').map(|p| p.parse::<u32>().ok());
    Some((parts.next()??, parts.next()??))
}

/// Put `wanted` in force. `Ok(false)`: nothing to change (or the
/// defaults and no wlr-randr). Runs `wlr-randr`, so call it off the main
/// loop.
pub fn apply(wanted: &Wanted, off_first: bool) -> Result<bool, String> {
    let outputs = match outputs() {
        None if wanted.is_default() => return Ok(false),
        None => {
            return Err("wlr-randr is not installed (sudo apt install wlr-randr)".into());
        }
        Some(result) => result?,
    };
    let changes = plan(wanted, &outputs)?;
    for (name, args) in &changes {
        let mut argv = vec!["--output".to_string(), name.clone()];
        if off_first {
            randr(&[argv[0].clone(), name.clone(), "--off".into()])?;
            argv.push("--on".into());
        }
        argv.extend(args.iter().cloned());
        if let Err(err) = randr(&argv) {
            if off_first {
                // Don't leave the screen dark.
                let _ = randr(&[
                    "--output".into(),
                    name.clone(),
                    "--on".into(),
                    "--preferred".into(),
                ]);
            }
            return Err(err);
        }
    }
    Ok(!changes.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "\
eDP-1 \"Chimei Innolux Corporation 0x14D4 (eDP-1)\"
  Make: Chimei Innolux Corporation
  Model: 0x14D4
  Physical size: 310x170 mm
  Enabled: yes
  Modes:
    1920x1080 px, 60.008999 Hz (preferred, current)
    1920x1080 px, 48.006001 Hz
    1680x1050 px, 59.954000 Hz
    1280x720 px, 60.000000 Hz
  Position: 0,0
  Transform: normal
  Scale: 1.000000
  Adaptive Sync: disabled
HDMI-A-1 \"Dell U2415\"
  Enabled: no
  Modes:
    1920x1200 px, 59.950001 Hz (preferred)
  Scale: 1.500000
";

    fn want(res: &str, scale: f32) -> Wanted {
        Wanted {
            resolution: Resolution::parse(res).unwrap(),
            scale,
            output: String::new(),
        }
    }

    #[test]
    fn parses_resolutions() {
        assert_eq!(Resolution::parse("auto"), Ok(Resolution::Auto));
        assert_eq!(Resolution::parse(""), Ok(Resolution::Auto));
        let r = Resolution::parse("1920x1080").unwrap();
        assert_eq!(r.to_string(), "1920x1080");
        let r = Resolution::parse("1920x1080@59.951Hz").unwrap();
        assert_eq!(
            r,
            Resolution::Size {
                width: 1920,
                height: 1080,
                refresh: Some(59951)
            }
        );
        assert_eq!(r.to_string(), "1920x1080@59.951");
        assert_eq!(
            Resolution::parse("1280x720@60").unwrap().to_string(),
            "1280x720@60"
        );
        for bad in [
            "big",
            "1920",
            "1920x",
            "0x10",
            "1920x1080@",
            "1920x1080@fast",
        ] {
            assert!(Resolution::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_wlr_randr() {
        let outs = parse_outputs(LIST);
        assert_eq!(outs.len(), 2);
        assert_eq!(outs[0].name, "eDP-1");
        assert!(outs[0].enabled && !outs[1].enabled);
        assert_eq!(outs[0].modes.len(), 4);
        assert_eq!(
            outs[0].modes[0],
            Mode {
                width: 1920,
                height: 1080,
                refresh: 60009,
                preferred: true,
                current: true
            }
        );
        assert_eq!(outs[1].scale, 1.5);
        assert_eq!(outs[0].modes[2].arg(), "1680x1050@59.954Hz");
    }

    #[test]
    fn plans_only_what_changes() {
        let outs = parse_outputs(LIST);
        assert_eq!(plan(&want("auto", 1.0), &outs), Ok(vec![]));
        assert_eq!(plan(&want("1920x1080", 1.0), &outs), Ok(vec![]));
        assert_eq!(plan(&want("1920x1080@60", 1.0), &outs), Ok(vec![]));
        let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            plan(&want("1280x720", 1.5), &outs),
            Ok(vec![(
                "eDP-1".into(),
                s(&["--mode", "1280x720@60.000Hz", "--scale", "1.5"])
            )])
        );
        assert_eq!(
            plan(&want("1920x1080@48", 1.0), &outs),
            Ok(vec![("eDP-1".into(), s(&["--mode", "1920x1080@48.006Hz"]))])
        );
        assert_eq!(
            plan(&want("1024x768", 1.0), &outs),
            Ok(vec![("eDP-1".into(), s(&["--custom-mode", "1024x768"]))])
        );
        let mut w = want("auto", 1.0);
        w.output = "DP-9".into();
        assert!(plan(&w, &outs).unwrap_err().contains("eDP-1, HDMI-A-1"));
    }

    #[test]
    fn auto_goes_back_to_the_preferred_mode() {
        let outs = parse_outputs(
            &LIST
                .replace(" (preferred, current)", " (preferred)")
                .replace(
                    "1280x720 px, 60.000000 Hz",
                    "1280x720 px, 60.000000 Hz (current)",
                ),
        );
        assert_eq!(
            plan(&want("auto", 1.0), &outs).unwrap()[0].1,
            ["--mode", "1920x1080@60.009Hz"]
        );
    }

    #[test]
    fn reads_the_cage_version() {
        assert_eq!(cage_version("Cage version 0.1.5\n"), Some((0, 1)));
        assert_eq!(cage_version("Cage version 0.2.1"), Some((0, 2)));
        assert_eq!(cage_version("nonsense"), None);
        assert!(None < Some((0, 2)));
    }
}
