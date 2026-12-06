//! Persistent user preferences.
//!
//! Kept deliberately small and defensive: a missing, unreadable or corrupt
//! file always falls back to the defaults instead of failing. The file is a
//! flat `key = value` list so it stays readable and easy to repair by hand.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

pub const VOLUME_DEFAULT: f32 = 1.0;

/// Where the preference file lives, next to the library and favourites files.
pub fn prefs_path() -> Option<PathBuf> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Some(
            PathBuf::from(appdata)
                .join("SoundFinder")
                .join("prefs.txt"),
        );
    }
    if let Some(home) = std::env::var_os("HOME") {
        return Some(
            PathBuf::from(home)
                .join(".config")
                .join("soundfinder")
                .join("prefs.txt"),
        );
    }
    None
}

/// The preferences the application actually uses.
#[derive(Debug, Clone, PartialEq)]
pub struct Prefs {
    pub light_mode: bool,
    pub volume: f32,
    pub show_tagged_only: bool,
    /// Folder containing soundcraft-cli.exe on this machine.
    pub soundcraft_dir: String,
    /// Last session used for export, offered again so exports can accumulate.
    pub soundcraft_session: String,
    /// Point the session at the original files instead of copying them.
    pub soundcraft_reference: bool,
    /// Open SoundCraft once the export succeeded.
    pub soundcraft_open: bool,
    /// Show the sound list grouped under folder headings.
    pub group_by_folder: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            light_mode: false,
            volume: VOLUME_DEFAULT,
            show_tagged_only: false,
            soundcraft_dir: String::new(),
            soundcraft_session: String::new(),
            soundcraft_reference: true,
            soundcraft_open: true,
            group_by_folder: true,
        }
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

impl Prefs {
    /// Builds preferences from raw key/value pairs, ignoring anything that
    /// does not parse. Never fails.
    pub fn from_pairs(pairs: &HashMap<String, String>) -> Self {
        let mut prefs = Self::default();

        if let Some(value) = pairs.get("light_mode").and_then(|v| parse_bool(v)) {
            prefs.light_mode = value;
        }
        if let Some(volume) = pairs.get("volume").and_then(|v| v.trim().parse::<f32>().ok()) {
            // A corrupt or out-of-range value must not silence the player.
            if volume.is_finite() && (0.0..=1.0).contains(&volume) {
                prefs.volume = volume;
            }
        }
        if let Some(value) = pairs.get("show_tagged_only").and_then(|v| parse_bool(v)) {
            prefs.show_tagged_only = value;
        }
        if let Some(value) = pairs.get("soundcraft_dir") {
            let value = value.trim();
            if !value.is_empty() {
                prefs.soundcraft_dir = value.to_owned();
            }
        }
        if let Some(value) = pairs.get("soundcraft_session") {
            let value = value.trim();
            if !value.is_empty() {
                prefs.soundcraft_session = value.to_owned();
            }
        }
        if let Some(value) = pairs.get("soundcraft_reference").and_then(|v| parse_bool(v)) {
            prefs.soundcraft_reference = value;
        }
        if let Some(value) = pairs.get("soundcraft_open").and_then(|v| parse_bool(v)) {
            prefs.soundcraft_open = value;
        }
        if let Some(value) = pairs.get("group_by_folder").and_then(|v| parse_bool(v)) {
            prefs.group_by_folder = value;
        }

        prefs
    }

    pub fn to_text(&self) -> String {
        format!(
            "# Sound Finder preferences\nlight_mode = {}\nvolume = {:.3}\nshow_tagged_only = {}\nsoundcraft_dir = {}\nsoundcraft_session = {}\nsoundcraft_reference = {}\nsoundcraft_open = {}\ngroup_by_folder = {}\n",
            self.light_mode,
            self.volume,
            self.show_tagged_only,
            self.soundcraft_dir,
            self.soundcraft_session,
            self.soundcraft_reference,
            self.soundcraft_open,
            self.group_by_folder
        )
    }
}

/// Reads the preference file. Any problem yields the defaults.
pub fn load() -> Prefs {
    let Some(path) = prefs_path() else {
        return Prefs::default();
    };
    let Ok(contents) = fs::read_to_string(&path) else {
        return Prefs::default();
    };

    let mut pairs = HashMap::new();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            pairs.insert(key.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }

    Prefs::from_pairs(&pairs)
}

/// Writes the preference file, creating the folder if needed.
pub fn save(prefs: &Prefs) -> Result<(), String> {
    let path = prefs_path().ok_or_else(|| "no configuration folder available".to_owned())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    fs::write(&path, prefs.to_text()).map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(items: &[(&str, &str)]) -> HashMap<String, String> {
        items
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn missing_keys_give_defaults() {
        assert_eq!(Prefs::from_pairs(&HashMap::new()), Prefs::default());
    }

    #[test]
    fn valid_values_are_read() {
        let prefs = Prefs::from_pairs(&pairs(&[
            ("light_mode", "true"),
            ("volume", "0.25"),
            ("show_tagged_only", "yes"),
            ("group_by_folder", "off"),
        ]));
        assert!(prefs.light_mode);
        assert!((prefs.volume - 0.25).abs() < f32::EPSILON);
        assert!(prefs.show_tagged_only);
        assert!(!prefs.group_by_folder);
    }

    #[test]
    fn bad_values_fall_back() {
        let prefs = Prefs::from_pairs(&pairs(&[
            ("light_mode", "maybe"),
            ("volume", "loud"),
            ("show_tagged_only", "2"),
        ]));
        assert_eq!(prefs, Prefs::default());
    }

    #[test]
    fn out_of_range_volume_is_ignored() {
        let prefs = Prefs::from_pairs(&pairs(&[("volume", "4000")]));
        assert!((prefs.volume - VOLUME_DEFAULT).abs() < f32::EPSILON);
    }

    #[test]
    fn prefs_path_is_under_appdata() {
        if std::env::var_os("APPDATA").is_none() {
            return;
        }
        let path = prefs_path().expect("a path");
        assert!(path.ends_with("SoundFinder/prefs.txt") || path.ends_with("SoundFinder\\prefs.txt"));
    }

    #[test]
    fn roundtrip_through_text() {
        let prefs = Prefs {
            light_mode: true,
            volume: 0.42,
            show_tagged_only: true,
            soundcraft_dir: r"C:\Tools\SoundCraft".to_owned(),
            soundcraft_session: r"D:\Projects\game.scraft".to_owned(),
            soundcraft_reference: true,
            soundcraft_open: false,
            group_by_folder: false,
        };
        let mut map = HashMap::new();
        for line in prefs.to_text().lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                map.insert(key.trim().to_string(), value.trim().to_string());
            }
        }
        let restored = Prefs::from_pairs(&map);
        assert!(restored.light_mode);
        assert!(restored.show_tagged_only);
        assert!((restored.volume - 0.42).abs() < 0.001);
        assert_eq!(restored.soundcraft_dir, r"C:\Tools\SoundCraft");
        assert_eq!(restored.soundcraft_session, r"D:\Projects\game.scraft");
        assert!(restored.soundcraft_reference);
        assert!(!restored.soundcraft_open);
        assert!(!restored.group_by_folder);
    }
}
