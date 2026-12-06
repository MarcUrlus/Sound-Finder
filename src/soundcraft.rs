//! Export of sound references to SoundCraft session files.
//!
//! SoundCraft ships a headless CLI (`soundcraft-cli.exe`) that can import audio
//! into a session and save it as `.scraft`. Two things matter here:
//!
//! * **Incremental**: a later export must add to the same project instead of
//!   replacing it. `script --in S --save S --in-place` does exactly that.
//! * **References**: by default SoundCraft copies (and transcodes) every file
//!   into `Audio Files/` next to the session. For a large sound library that
//!   would duplicate tens of gigabytes, so after importing we rewrite the
//!   session JSON to point at the original files and drop the copies.
//!
//! The install folder is not fixed; it is remembered in preferences.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const DEFAULT_WINDOWS_PATH: &str = r"C:\Program Files\ArtCraft\SoundCraft";
const CLI_NAME: &str = "soundcraft-cli.exe";
const APP_NAME: &str = "soundcraft.exe";

/// Returns the CLI path if the configured folder contains it.
pub fn cli_path(configured: &str) -> Option<PathBuf> {
    let candidate = PathBuf::from(configured).join(CLI_NAME);
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

/// Looks for the CLI in the configured folder, then in common alternatives.
pub fn find_cli(configured: &str) -> Option<PathBuf> {
    if let Some(path) = cli_path(configured) {
        return Some(path);
    }

    let mut candidates = vec![PathBuf::from(DEFAULT_WINDOWS_PATH)];
    if let Some(program_files) = std::env::var_os("ProgramFiles") {
        candidates.push(PathBuf::from(program_files).join("ArtCraft/SoundCraft"));
    }
    if let Some(program_files_x86) = std::env::var_os("ProgramFiles(x86)") {
        candidates.push(PathBuf::from(program_files_x86).join("ArtCraft/SoundCraft"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("Programs/ArtCraft/SoundCraft"));
    }
    candidates.push(PathBuf::from("/Applications/SoundCraft.app/Contents/MacOS"));
    candidates.push(PathBuf::from("/opt/soundcraft"));

    candidates
        .into_iter()
        .map(|dir| dir.join(CLI_NAME))
        .find(|path| path.is_file())
}

/// Builds the command script understood by `soundcraft-cli script`.
/// One `ID JSON` line per command.
pub fn build_script(paths: &[PathBuf]) -> String {
    let mut json_paths = String::new();
    for (index, path) in paths.iter().enumerate() {
        if index > 0 {
            json_paths.push(',');
        }
        json_paths.push('"');
        json_paths.push_str(&escape_json(&forward_slashes(path)));
        json_paths.push('"');
    }
    format!("file.import_audio {{\"paths\":[{json_paths}]}}\n")
}

fn forward_slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn escape_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            _ => out.push(ch),
        }
    }
    out
}

/// Result of an export, so the UI can report what actually happened.
pub struct ExportOutcome {
    pub added: usize,
    pub referenced: bool,
}

/// Adds `paths` to the session at `session`, creating it if needed.
///
/// `known` should contain every sound the user may have sent to this session
/// (typically all tagged sounds): it is used to map the copies SoundCraft
/// writes back to their originals.
///
/// When `reference` is true the session is rewritten to point at the original
/// files and the transcoded copies are deleted.
pub fn export_into_session(
    cli: &Path,
    session: &Path,
    paths: &[PathBuf],
    known: &[PathBuf],
    reference: bool,
) -> Result<ExportOutcome, String> {
    if paths.is_empty() {
        return Err("no sounds to export".to_owned());
    }
    if !cli.is_file() {
        return Err(format!("SoundCraft CLI not found: {}", cli.display()));
    }
    if let Some(parent) = session.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }

    let appending = session.is_file();
    let script_dir = session.parent().unwrap_or_else(|| Path::new("."));
    let script_path = script_dir.join("soundfinder_import.txt");
    fs::write(&script_path, build_script(paths)).map_err(|err| err.to_string())?;

    let mut command = Command::new(cli);
    command.arg("script");
    if appending {
        command.arg("--in").arg(session);
    }
    command.arg("--save").arg(session);
    if appending {
        command.arg("--in-place");
    }
    command.arg(&script_path);

    let result = command.output().map_err(|err| err.to_string());
    let _ = fs::remove_file(&script_path);
    let result = result?;

    if !result.status.success() {
        let detail = String::from_utf8_lossy(&result.stderr).trim().to_owned();
        return Err(if detail.is_empty() {
            format!("SoundCraft exited with status {}", result.status)
        } else {
            detail
        });
    }

    let stdout = String::from_utf8_lossy(&result.stdout).to_string();
    let added = parse_imported_ids(&stdout).len();

    // Saving re-copies every absolute reference SoundCraft already knows about,
    // so the whole session has to be rewritten each time, not just the new ids.
    let referenced = if reference {
        rewrite_all_to_references(session, known).unwrap_or(false)
    } else {
        false
    };

    Ok(ExportOutcome { added, referenced })
}

/// Extracts the `source` ids from the CLI's import result, in input order.
fn parse_imported_ids(stdout: &str) -> Vec<u32> {
    let mut ids = Vec::new();
    for line in stdout.lines() {
        let line = line.trim();
        if !line.starts_with("file.import_audio:") {
            continue;
        }
        let mut rest = line;
        while let Some(position) = rest.find("\"source\":") {
            rest = &rest[position + "\"source\":".len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(id) = digits.parse::<u32>() {
                ids.push(id);
            }
            if let Some(next) = rest.find(|c: char| !c.is_ascii_digit()) {
                rest = &rest[next..];
            }
        }
    }
    ids
}

/// Rewrites every source that points at a copied file so it points at the
/// original instead, then deletes the copies.
///
/// Matching is done on the file name, so a name shared by two different sounds
/// is left as a copy rather than risk pointing at the wrong file.
fn rewrite_all_to_references(session: &Path, known: &[PathBuf]) -> Result<bool, String> {
    let text = fs::read_to_string(session).map_err(|err| err.to_string())?;
    let Some((start, end)) = sources_block(&text) else {
        return Ok(false);
    };

    // file name (lowercase) -> unique original path
    let mut by_name: std::collections::HashMap<String, Option<PathBuf>> =
        std::collections::HashMap::new();
    for path in known {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_lowercase()) else {
            continue;
        };
        match by_name.get_mut(&name) {
            Some(slot) => *slot = None, // ambiguous: do not map this name
            None => {
                by_name.insert(name, Some(path.clone()));
            }
        }
    }

    let mut block = text[start..end].to_string();
    let session_dir = session.parent().unwrap_or_else(|| Path::new("."));
    let mut copied: Vec<PathBuf> = Vec::new();
    let mut rewrote_any = false;

    // Walk the sources block object by object.
    let mut cursor = 0;
    while let Some(id_offset) = block[cursor..].find("\"path\":") {
        let path_key_at = cursor + id_offset;
        let after_key = path_key_at + "\"path\":".len();
        let Some(open_offset) = block[after_key..].find('"') else { break };
        let open = after_key + open_offset;
        let Some(close_offset) = block[open + 1..].find('"') else { break };
        let close = open + 1 + close_offset;

        let current = block[open + 1..close].to_string();
        let current_path = PathBuf::from(current.replace('/', "\\"));
        let is_copy = current_path
            .parent()
            .map(|parent| {
                parent
                    .file_name()
                    .map(|n| n.eq_ignore_ascii_case("Audio Files"))
                    .unwrap_or(false)
            })
            .unwrap_or(false);

        if is_copy {
            let name = current_path
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if let Some(Some(original)) = by_name.get(&name) {
                let replacement = escape_json(&forward_slashes(original));
                block.replace_range(open + 1..close, &replacement);
                let copy = session_dir.join(&current_path);
                if copy.is_file() {
                    copied.push(copy);
                }
                rewrote_any = true;
                cursor = open + 1 + replacement.len();
                continue;
            }
        }
        cursor = close + 1;
    }

    if !rewrote_any {
        return Ok(false);
    }

    let mut updated = String::with_capacity(text.len());
    updated.push_str(&text[..start]);
    updated.push_str(&block);
    updated.push_str(&text[end..]);
    fs::write(session, updated).map_err(|err| err.to_string())?;

    for file in copied {
        let _ = fs::remove_file(&file);
    }
    let audio_dir = session_dir.join("Audio Files");
    if audio_dir.is_dir() {
        let empty = fs::read_dir(&audio_dir)
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(false);
        if empty {
            let _ = fs::remove_dir(&audio_dir);
        }
    }

    Ok(true)
}

/// Byte range of the `"sources": [ ... ]` array contents (inside brackets).
fn sources_block(text: &str) -> Option<(usize, usize)> {
    let key = text.find("\"sources\"")?;
    let open = text[key..].find('[')? + key;
    let mut depth = 0_usize;
    for (offset, ch) in text[open..].char_indices() {
        match ch {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some((open + 1, open + offset));
                }
            }
            _ => {}
        }
    }
    None
}

// -- record of what was already sent -----------------------------------------

fn state_path() -> Option<PathBuf> {
    // Tests and portable installs can redirect the state file.
    if let Some(dir) = std::env::var_os("SOUNDFINDER_CONFIG_DIR") {
        return Some(PathBuf::from(dir).join("soundcraft_export.txt"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Some(
            PathBuf::from(appdata)
                .join("SoundFinder")
                .join("soundcraft_export.txt"),
        );
    }
    if let Some(home) = std::env::var_os("HOME") {
        return Some(
            PathBuf::from(home)
                .join(".config")
                .join("soundfinder")
                .join("soundcraft_export.txt"),
        );
    }
    None
}

fn canonical_lower(path: &Path) -> String {
    fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_lowercase()
}

/// Sounds already sent to `session` by Sound Finder.
pub fn exported_paths(session: &Path) -> HashSet<String> {
    if !session.is_file() {
        return HashSet::new();
    }
    let Some(path) = state_path() else {
        return HashSet::new();
    };
    let Ok(contents) = fs::read_to_string(&path) else {
        return HashSet::new();
    };
    let key = canonical_lower(session);
    contents
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(session_entry, _)| *session_entry == key)
        .map(|(_, audio)| audio.to_owned())
        .collect()
}

/// Records that `paths` were sent to `session`, keeping earlier entries.
pub fn record_exported(session: &Path, paths: &[PathBuf]) -> Result<(), String> {
    let Some(state) = state_path() else {
        return Ok(());
    };
    if let Some(parent) = state.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }

    let key = canonical_lower(session);
    let mut all: HashSet<String> = exported_paths(session);

    let mut lines: Vec<String> = Vec::new();
    if let Ok(contents) = fs::read_to_string(&state) {
        for line in contents.lines() {
            if line.is_empty() {
                continue;
            }
            match line.split_once('\t') {
                Some((session_entry, _)) if session_entry == key => {}
                _ => lines.push(line.to_owned()),
            }
        }
    }

    for path in paths {
        all.insert(canonical_lower(path));
    }
    for audio in all {
        lines.push(format!("{key}\t{audio}"));
    }

    fs::write(&state, lines.join("\n") + "\n").map_err(|err| err.to_string())
}

/// Launches the SoundCraft GUI on a session file.
pub fn open_session(cli: &Path, session: &Path) -> Result<(), String> {
    let app = cli.with_file_name(APP_NAME);
    let program = if app.is_file() { app } else { cli.to_path_buf() };
    Command::new(program)
        .arg(session)
        .spawn()
        .map(|_| ())
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_contains_all_paths() {
        let paths = vec![
            PathBuf::from(r"C:\Sounds\a.wav"),
            PathBuf::from("F:/Sounds/b'song.flac"),
        ];
        let script = build_script(&paths);
        assert!(script.starts_with("file.import_audio {\"paths\":["));
        assert!(script.contains("C:/Sounds/a.wav"));
        assert!(script.contains("b'song.flac"));
    }

    #[test]
    fn cli_detection() {
        assert!(cli_path("").is_none());
        if Path::new(DEFAULT_WINDOWS_PATH).join(CLI_NAME).is_file() {
            assert!(find_cli("").is_some());
        }
    }

    #[test]
    fn parses_imported_ids_in_order() {
        let stdout = "file.import_audio: {\"imported\":[{\"channels\":2,\"clip\":3,\"frames\":19052,\"source\":1,\"track\":2},{\"channels\":2,\"clip\":6,\"frames\":58863,\"source\":4,\"track\":5}]}\n";
        assert_eq!(parse_imported_ids(stdout), vec![1, 4]);
    }

    #[test]
    fn finds_source_block() {
        let text = "{\"sources\": [ {\"id\": 1}, {\"id\": 2} ], \"other\": 1}";
        let (start, end) = sources_block(text).expect("block");
        assert!(text[start..end].contains("\"id\": 1"));
        assert!(!text[start..end].contains("other"));
    }

    /// Exercises the real CLI: two successive exports must accumulate in the
    /// same session, and reference mode must leave no copied audio behind.
    #[test]
    fn incremental_export_accumulates_without_copying() {
        let Some(cli) = find_cli("") else {
            eprintln!("SoundCraft CLI not installed; skipped");
            return;
        };
        let media = Path::new(r"C:\Windows\Media");
        let batch_one = vec![media.join("ding.wav"), media.join("chimes.wav")];
        let batch_two = vec![media.join("notify.wav"), media.join("recycle.wav")];
        let all: Vec<PathBuf> = batch_one.iter().chain(batch_two.iter()).cloned().collect();
        if !all.iter().all(|path| path.is_file()) {
            eprintln!("sample sounds missing; skipped");
            return;
        }

        let dir = std::env::temp_dir().join(format!("sf-sc-inc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        std::env::set_var("SOUNDFINDER_CONFIG_DIR", &dir);

        let session = dir.join("project.scraft");

        // First batch.
        let one = export_into_session(&cli, &session, &batch_one, &all, true).expect("first");
        assert_eq!(one.added, 2);
        assert!(one.referenced, "reference mode must succeed");
        assert!(session.is_file());

        // Second batch, later, into the same project.
        let two = export_into_session(&cli, &session, &batch_two, &all, true).expect("second");
        assert_eq!(two.added, 2);
        assert!(two.referenced);

        let text = fs::read_to_string(&session).expect("read session");
        for path in &all {
            let name = path.file_name().unwrap().to_string_lossy();
            assert!(text.contains(name.as_ref()), "{name} must be in the session");
        }
        assert!(
            !dir.join("Audio Files").exists(),
            "reference mode must not leave copies"
        );
        let source_count = text.matches("\"path\"").count();
        assert_eq!(source_count, 4, "exactly four sources expected");

        // Dedupe bookkeeping.
        record_exported(&session, &batch_one).expect("record");
        assert_eq!(exported_paths(&session).len(), 2);
        assert!(exported_paths(&session).contains(&canonical_lower(&batch_one[0])));

        record_exported(&session, &batch_two).expect("record again");
        assert_eq!(exported_paths(&session).len(), 4);

        // SoundCraft must still consider the rewritten session healthy.
        let health = Command::new(&cli)
            .arg("run")
            .arg("--in")
            .arg(&session)
            .arg("--cmd")
            .arg("session.audio_health={}")
            .output()
            .expect("health check");
        let health_text = String::from_utf8_lossy(&health.stdout);
        assert!(
            health_text.contains("\"healthy\":true"),
            "session unhealthy after rewrite: {health_text}"
        );

        let _ = fs::remove_dir_all(&dir);
        std::env::remove_var("SOUNDFINDER_CONFIG_DIR");
    }
}
