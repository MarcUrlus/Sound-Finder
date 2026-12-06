use std::{
    fs::{self, File},
    io::{BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    time::{Duration, Instant},
};

use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Rect, RichText, Sense, Stroke, Vec2,
};
use rodio::{Decoder, OutputStream, Sink, Source};
use walkdir::WalkDir;

mod cache;
mod dragout;
mod prefs;
mod soundcraft;

use cache::CachedEntry;
use prefs::Prefs;
// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------

static LIGHT_MODE: AtomicBool = AtomicBool::new(false);

/// Colour of the application name.
const TITLE_COLOR: Color32 = Color32::from_rgb(91, 163, 136);
/// Colour of the settings (gear) icon.
const GEAR_COLOR: Color32 = Color32::from_rgb(71, 91, 83);

/// Colours shared by every custom-painted part of the UI.
#[derive(Clone, Copy)]
struct Palette {
    bg: Color32,
    toolbar_bg: Color32,
    player_bg: Color32,
    header_bg: Color32,
    row_bg: Color32,
    row_alt_bg: Color32,
    row_hover: Color32,
    selected_bg: Color32,
    selected_hover: Color32,
    selected_text: Color32,
    border: Color32,
    text: Color32,
    muted: Color32,
    dim: Color32,
    accent: Color32,
    wave: Color32,
    wave_played: Color32,
    playhead: Color32,
    error: Color32,
    wave_bg: Color32,
    wave_zero: Color32,
    scrub_hint: Color32,
    extreme_bg: Color32,
    widget_bg: Color32,
    widget_weak: Color32,
    widget_hover_bg: Color32,
    widget_hover_weak: Color32,
    widget_active_bg: Color32,
    widget_active_weak: Color32,
}

impl Palette {
    const DARK: Self = Self {
        bg: Color32::from_rgb(14, 16, 20),
        toolbar_bg: Color32::from_rgb(18, 20, 26),
        player_bg: Color32::from_rgb(17, 20, 25),
        header_bg: Color32::from_rgb(21, 24, 30),
        row_bg: Color32::from_rgb(16, 18, 23),
        row_alt_bg: Color32::from_rgb(19, 22, 28),
        row_hover: Color32::from_rgb(29, 34, 43),
        selected_bg: Color32::from_rgb(91, 163, 136),
        selected_hover: Color32::from_rgb(107, 180, 153),
        selected_text: Color32::from_rgb(9, 32, 24),
        border: Color32::from_rgb(36, 41, 50),
        text: Color32::from_rgb(229, 233, 240),
        muted: Color32::from_rgb(133, 142, 158),
        dim: Color32::from_rgb(92, 101, 116),
        accent: Color32::from_rgb(91, 163, 136),
        wave: Color32::from_rgb(50, 96, 80),
        wave_played: Color32::from_rgb(91, 163, 136),
        playhead: Color32::from_rgb(61, 242, 174),
        error: Color32::from_rgb(245, 110, 110),
        wave_bg: Color32::from_rgb(11, 13, 17),
        wave_zero: Color32::from_rgb(34, 39, 48),
        scrub_hint: Color32::from_rgb(96, 106, 126),
        extreme_bg: Color32::from_rgb(10, 12, 15),
        widget_bg: Color32::from_rgb(31, 36, 45),
        widget_weak: Color32::from_rgb(27, 31, 39),
        widget_hover_bg: Color32::from_rgb(39, 46, 58),
        widget_hover_weak: Color32::from_rgb(35, 41, 52),
        widget_active_bg: Color32::from_rgb(45, 53, 67),
        widget_active_weak: Color32::from_rgb(41, 48, 61),
    };

    const LIGHT: Self = Self {
        bg: Color32::from_rgb(242, 244, 248),
        toolbar_bg: Color32::from_rgb(250, 251, 253),
        player_bg: Color32::from_rgb(250, 251, 253),
        header_bg: Color32::from_rgb(232, 236, 242),
        row_bg: Color32::from_rgb(255, 255, 255),
        row_alt_bg: Color32::from_rgb(247, 249, 252),
        row_hover: Color32::from_rgb(235, 240, 248),
        selected_bg: Color32::from_rgb(91, 163, 136),
        selected_hover: Color32::from_rgb(78, 147, 120),
        selected_text: Color32::from_rgb(9, 32, 24),
        border: Color32::from_rgb(212, 217, 226),
        text: Color32::from_rgb(26, 31, 40),
        muted: Color32::from_rgb(96, 106, 122),
        dim: Color32::from_rgb(142, 150, 164),
        accent: Color32::from_rgb(91, 163, 136),
        wave: Color32::from_rgb(157, 202, 187),
        wave_played: Color32::from_rgb(91, 163, 136),
        playhead: Color32::from_rgb(61, 242, 174),
        error: Color32::from_rgb(185, 45, 45),
        wave_bg: Color32::from_rgb(252, 253, 255),
        wave_zero: Color32::from_rgb(214, 220, 229),
        scrub_hint: Color32::from_rgb(150, 160, 178),
        extreme_bg: Color32::from_rgb(248, 249, 251),
        widget_bg: Color32::from_rgb(249, 250, 252),
        widget_weak: Color32::from_rgb(237, 240, 245),
        widget_hover_bg: Color32::from_rgb(240, 243, 248),
        widget_hover_weak: Color32::from_rgb(227, 232, 240),
        widget_active_bg: Color32::from_rgb(235, 240, 248),
        widget_active_weak: Color32::from_rgb(216, 224, 238),
    };
}

fn theme() -> Palette {
    if LIGHT_MODE.load(Ordering::Relaxed) {
        Palette::LIGHT
    } else {
        Palette::DARK
    }
}

const HELP_ITEMS: &[(&str, &str)] = &[
    (
        "Add folder...",
        "Recursively scans the selected folder and all of its sub-folders for supported sounds.",
    ),
    (
        "Add files...",
        "Adds individual sound files that you pick from disk.",
    ),
    (
        "Search",
        "The magnifier button next to Add files... opens a search box. Type part of a sound name; only matching sounds stay visible. Press Escape, click the small X, or click the magnifier again to clear the search and show the full list.",
    ),
    (
        "Drag and drop",
        "Drop a folder or one or more sound files anywhere on the window to import them. The reverse also works: drag a row out of Sound Finder to drop the file into another application.",
    ),
    (
        "Name, Bit rate, Frequency",
        "Each row is one sound. Bit rate is shown in kbps and frequency (sample rate) in kHz.",
    ),
    (
        "Folder groups",
        "Sounds are grouped under the name of the folder they come from, with the groups and the sounds sorted alphabetically. If two folders share a name, the heading also shows the parent folder, for example Ambience / Wind, so sounds never land under the wrong heading. Hover a heading to see its full folder path; the number on the right is how many sounds it holds. Click a heading to fold it like a folder, and click again to unfold it; folded folders are remembered between runs. Grouping can be switched off in Settings, under Preferences.",
    ),
    (
        "Keyboard",
        "Up and Down select and play the previous or next sound, and the table scrolls to keep it visible. Folded folders are skipped. Left and Right jump three seconds back or forward while listening. The spacebar still starts or stops playback.",
    ),
    (
        "Open link (FILE column)",
        "Shows the folder that contains the sound in your file manager, with the file selected. It does not start playback.",
    ),
    (
        "Tag heart",
        "The small heart button beside Open tags the sound. Click it again to remove the tag. Tagged only filters the table to tagged sounds.",
    ),
    (
        "Tagged sounds...",
        "Opens a window with only your tagged sounds and the full path of each one. Click a row to play it, use Open to show it in Explorer, Copy to put its path on the clipboard, or drag a row into a DAW (Resolve/Fairlight, Reaper, SoundCraft...). Copy all links copies every path at once. Start with --tagged to open this window directly.",
    ),
    (
        "Select and play",
        "Click a row to select that sound and start playing it. The selected row is highlighted in green.",
    ),
    (
        "Waveform",
        "The bottom panel draws the waveform of the selected sound.",
    ),
    (
        "Playhead and scrubbing",
        "The large mint-green playhead moves while the sound plays. Click or drag anywhere on the waveform to move it; playback jumps to that position, or starts there when the sound is stopped.",
    ),
    (
        "Play, Restart, Stop",
        "Play / Restart starts the sound again from the beginning. Stop stops playback. You can still move the playhead afterwards and press Play to continue from there.",
    ),
    (
        "Volume",
        "The Volume slider in the player bar sets the playback level. It applies immediately while a sound is playing and to every sound you play afterwards.",
    ),
    (
        "Save selection...",
        "Opens a native save dialog and writes the selected In/Out span as a WAV excerpt. No ffmpeg is required.",
    ),
    (
        "Drag excerpt",
        "Appears beside Save selection... as soon as an In/Out range exists. Press it and drag into another application (Resolve/Fairlight Media Pool, Reaper, SoundCraft, Explorer): what lands there is a WAV file holding only the selection, not the whole sound. Excerpts are written to %APPDATA%\\SoundFinder\\Excerpts; dragging the same selection again reuses the same file instead of piling up copies. Dragging a table row still drags the whole sound.",
    ),
    (
        "More... menu",
        "Export list... saves a text file with the name and full path of every tagged sound. To SoundCraft... shows how many tagged sounds are new, then either adds them to the current project or creates a new session. Sounds already sent are skipped, so you can send more later into the same project. Set the SoundCraft folder in Settings if automatic detection fails; Forget stops offering the last session. The menu also holds Clear selection, Clear list and Clear tags.",
    ),
    (
        "Deselect, Clear selection, Clear list",
        "Deselect removes the current selection. Clear selection stops playback and deselects everything. Clear list removes every loaded sound.",
    ),
    (
        "In / Out point buttons",
        "In earlier, In later, Out earlier and Out later move the selection endpoints by 0.5 seconds without dragging.",
    ),
    (
        "Importing sounds",
        "While importing, a floating window shows how many sounds are loaded, how many are still to load, how many were skipped, and lets you cancel the import.",
    ),
    (
        "Restoring the list",
        "The sounds you load are remembered between runs. When Sound Finder starts again without a folder argument, the same list is loaded automatically; files that no longer exist are skipped.",
    ),
    (
        "Settings",
        "The gear button to the left of the application name switches between Dark mode and Light mode, and opens this Help window and the About window.",
    ),
    ("Supported formats", "WAV, MP3, FLAC, OGG and OGA."),
];

const ROW_HEIGHT: f32 = 36.0;
const GROUP_HEIGHT: f32 = 27.0;
const HEADER_HEIGHT: f32 = 30.0;
/// How far the left/right arrows jump while auditioning.
const SEEK_STEP_SECS: f32 = 3.0;
const BITRATE_WIDTH: f32 = 112.0;
const FREQUENCY_WIDTH: f32 = 118.0;
const LINK_WIDTH: f32 = 64.0;
const WAVEFORM_POINTS: usize = 1400;
const AUDIO_EXTENSIONS: [&str; 5] = ["wav", "mp3", "flac", "ogg", "oga"];

// ---------------------------------------------------------------------------
// Data
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct SoundEntry {
    name: String,
    path: PathBuf,
    sample_rate: u32,
    channels: u16,
    bitrate_kbps: u32,
    duration_secs: f32,
    waveform: Vec<f32>,
}

impl SoundEntry {
    fn from_cached(cached: &CachedEntry) -> Self {
        let name = cached
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("sound")
            .to_owned();
        Self {
            name,
            path: cached.path.clone(),
            sample_rate: cached.sample_rate,
            channels: cached.channels,
            bitrate_kbps: cached.bitrate_kbps,
            duration_secs: cached.duration_secs,
            waveform: cached.waveform.clone(),
        }
    }

    fn bitrate_text(&self) -> String {
        if self.bitrate_kbps == 0 {
            "-".to_owned()
        } else {
            format!("{} kbps", self.bitrate_kbps)
        }
    }

    fn frequency_text(&self) -> String {
        if self.sample_rate == 0 {
            "-".to_owned()
        } else {
            format!("{:.1} kHz", self.sample_rate as f32 / 1000.0)
        }
    }

    fn details_text(&self) -> String {
        format!(
            "{}  |  {}  |  {}  |  {} ch",
            self.bitrate_text(),
            self.frequency_text(),
            format_time(self.duration_secs),
            self.channels
        )
    }
}

/// One line of the main table: a folder heading or a sound.
#[derive(Clone)]
enum TableRow {
    Group {
        /// Lowercased full folder path: identifies the folder when folding.
        key: String,
        label: String,
        /// Full folder path, shown on hover.
        detail: String,
        count: usize,
        collapsed: bool,
    },
    Sound { index: usize },
}

impl TableRow {
    fn height(&self) -> f32 {
        match self {
            Self::Group { .. } => GROUP_HEIGHT,
            Self::Sound { .. } => ROW_HEIGHT,
        }
    }
}

/// What the row layout was built from, so it is only rebuilt when needed.
#[derive(Clone, PartialEq)]
struct RowsKey {
    library_len: usize,
    query: String,
    tagged_only: bool,
    favorites: usize,
    grouped: bool,
    collapses: u64,
}

/// Last component of a folder path, used as the heading of a group.
fn last_folder_name(path: &Path) -> Option<String> {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.is_empty())
}

/// Builds the table layout.
///
/// With `grouped`, sounds are grouped under the folder they come from, groups
/// and sounds sorted alphabetically, and a folded folder keeps its heading but
/// hides its sounds. Without it the list stays in library order, as before.
///
/// Two different folders can share a name ("FX\Wind" and "Ambience\Wind");
/// they stay separate and their heading gains the parent folder, so no sound
/// ever lands in a group that is not its own folder.
fn build_table_rows(
    library: &[SoundEntry],
    visible: &[usize],
    grouped: bool,
    collapsed: &std::collections::HashSet<String>,
) -> Vec<TableRow> {
    use std::collections::BTreeMap;

    if !grouped {
        return visible
            .iter()
            .filter(|index| library.get(**index).is_some())
            .map(|index| TableRow::Sound { index: *index })
            .collect();
    }

    let mut groups: BTreeMap<String, (PathBuf, Vec<usize>)> = BTreeMap::new();
    for &index in visible {
        let Some(entry) = library.get(index) else {
            continue;
        };
        let parent = entry.path.parent().map(Path::to_path_buf).unwrap_or_default();
        // Keyed by full path: two folders with the same name must not merge.
        groups
            .entry(library_key(&plain_path(&parent)))
            .or_insert_with(|| (parent, Vec::new()))
            .1
            .push(index);
    }

    let mut named: Vec<(String, String, PathBuf, Vec<usize>)> = groups
        .into_iter()
        .map(|(key, (parent, indices))| (key, String::new(), parent, indices))
        .collect();

    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut names: Vec<String> = Vec::with_capacity(named.len());
    for (_, _, parent, _) in &named {
        let name = last_folder_name(parent).unwrap_or_else(|| "Other".to_owned());
        *counts.entry(name.to_lowercase()).or_default() += 1;
        names.push(name);
    }

    for ((_, label, parent, _), name) in named.iter_mut().zip(names) {
        let shared = counts.get(&name.to_lowercase()).copied().unwrap_or(0) > 1;
        *label = if shared {
            match parent.parent().and_then(last_folder_name) {
                Some(grand_parent) => format!("{grand_parent} / {name}"),
                None => name,
            }
        } else {
            name
        };
    }

    named.sort_by(|a, b| {
        a.1.to_lowercase()
            .cmp(&b.1.to_lowercase())
            .then_with(|| a.1.cmp(&b.1))
    });

    let mut rows = Vec::with_capacity(visible.len() + named.len());
    for (key, label, parent, mut indices) in named {
        indices.sort_by_cached_key(|index| {
            library
                .get(*index)
                .map(|entry| entry.name.to_lowercase())
                .unwrap_or_default()
        });

        let folded = collapsed.contains(&key);
        rows.push(TableRow::Group {
            key,
            label,
            detail: plain_path(&parent).display().to_string(),
            count: indices.len(),
            collapsed: folded,
        });

        if !folded {
            rows.extend(indices.into_iter().map(|index| TableRow::Sound { index }));
        }
    }
    rows
}

/// Next or previous entry of `order`, clamped at both ends.
fn step_index(order: &[usize], selected: Option<usize>, step: isize) -> Option<usize> {
    if order.is_empty() {
        return None;
    }

    match selected.and_then(|current| order.iter().position(|index| *index == current)) {
        Some(position) => {
            let next = position as isize + step;
            if next < 0 || next >= order.len() as isize {
                None
            } else {
                Some(order[next as usize])
            }
        }
        // Nothing selected yet: Down starts at the top, Up at the bottom.
        None => Some(if step > 0 {
            order[0]
        } else {
            order[order.len() - 1]
        }),
    }
}

enum LoadMsg {
    /// Position in the import batch, so parallel workers cannot reorder the list.
    Done(usize, SoundEntry),
    Failed(usize),
    Finished,
}

#[derive(Clone, Copy)]
struct RangeState {
    active: bool,
    selecting: bool,
    dragging: bool,
    range_start: f32,
    range_end: f32,
    drag_in: f32,
    drag_out: f32,
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

/// One line of the tagged-sounds window.
struct FavoriteRow {
    name: String,
    path: PathBuf,
    /// Position in the loaded library, when the sound is part of it.
    index: Option<usize>,
    /// The file is gone from disk.
    missing: bool,
}

struct SoundFinderApp {
    library: Vec<SoundEntry>,
    selected: Option<usize>,
    playing: Option<usize>,
    volume: f32,
    playhead: f32,
    range: RangeState,
    play_started: Option<Instant>,
    sink: Option<Sink>,
    // Kept alive for as long as the app lives.
    _stream: Option<OutputStream>,
    load_rx: Option<Receiver<LoadMsg>>,
    load_total: usize,
    load_done: usize,
    load_failed: usize,
    /// Results received out of order, waiting for their turn in the list.
    load_pending: std::collections::HashMap<usize, Option<SoundEntry>>,
    load_next: usize,
    loading: bool,
    cancel: Arc<AtomicBool>,
    status: String,
    status_is_error: bool,
    titlebar_styled: bool,
    light_mode: bool,
    show_settings: bool,
    show_help: bool,
    show_about: bool,
    search_open: bool,
    search_query: String,
    search_focus: bool,
    text_input_focus: bool,
    show_tagged_only: bool,
    favorites: Vec<String>,
    /// Set when a preference changed and still has to be written to disk.
    prefs_dirty: bool,
    /// Light/dark at startup, so preferences are only written once they differ.
    light_mode_at_boot: bool,
    /// Forces a repaint right after a preference change so it is saved at once.
    prefs_repaint: bool,
    /// Folder containing SoundCraft; empty means auto-detect.
    soundcraft_dir: String,
    /// Last session used, so later exports can add to the same project.
    soundcraft_session: String,
    soundcraft_reference: bool,
    soundcraft_open: bool,
    soundcraft_status: String,
    /// Set while the "add or create" window is open.
    show_soundcraft_choice: bool,
    /// Set while the window listing only tagged sounds is open.
    show_favorites: bool,
    /// Files to hand to the next OLE drag. `DoDragDrop` blocks with its own
    /// message loop, so the drag can only start once the frame is finished.
    drag_request: Option<Vec<PathBuf>>,
    /// Main-table layout (folder headings plus sounds). Rebuilt when the
    /// library or the filter changes, not on every frame.
    rows: Vec<TableRow>,
    rows_key: Option<RowsKey>,
    /// Show folder headings (a preference).
    group_by_folder: bool,
    /// Folders the user folded, by lowercased full path.
    collapsed: std::collections::HashSet<String>,
    /// Bumped on every fold/unfold so the layout is rebuilt.
    collapse_version: u64,
    /// Set by keyboard navigation so the table scrolls the new row into view.
    scroll_to_selected: bool,
}

impl SoundFinderApp {
    fn new(initial: Vec<PathBuf>) -> Self {
        let persisted = prefs::load();

        let (stream, sink) = match OutputStream::try_default() {
            Ok((stream, handle)) => (Some(stream), Sink::try_new(&handle).ok()),
            Err(err) => {
                eprintln!("Sound Finder: audio output unavailable: {err}");
                (None, None)
            }
        };

        let mut app = Self {
            library: Vec::new(),
            selected: None,
            playing: None,
            volume: persisted.volume,
            playhead: 0.0,
            range: RangeState {                active: false,
                selecting: false,
                dragging: false,
                range_start: 0.0,
                range_end: 0.0,
                drag_in: 0.0,
                drag_out: 0.0,
            },
            play_started: None,
            sink,
            _stream: stream,
            load_rx: None,
            load_total: 0,
            load_done: 0,
            load_failed: 0,
            load_pending: std::collections::HashMap::new(),
            load_next: 0,
            loading: false,
            cancel: Arc::new(AtomicBool::new(false)),
            status: "Choose a folder to scan it recursively for sounds.".to_owned(),
            status_is_error: false,
            titlebar_styled: false,
            light_mode: persisted.light_mode,
            show_settings: false,
            show_help: false,
            show_about: false,
            search_open: false,
            search_query: String::new(),
            search_focus: false,
            text_input_focus: false,
            show_tagged_only: persisted.show_tagged_only,
            favorites: Vec::new(),
            prefs_dirty: false,
            light_mode_at_boot: persisted.light_mode,
            prefs_repaint: false,
            soundcraft_dir: persisted.soundcraft_dir,
            soundcraft_session: persisted.soundcraft_session,
            soundcraft_reference: persisted.soundcraft_reference,
            soundcraft_open: persisted.soundcraft_open,
            soundcraft_status: String::new(),
            show_soundcraft_choice: false,
            show_favorites: false,
            drag_request: None,
            rows: Vec::new(),
            rows_key: None,
            group_by_folder: persisted.group_by_folder,
            collapsed: load_collapsed_folders(),
            collapse_version: 0,
            scroll_to_selected: false,
        };

        if !initial.is_empty() {
            app.restore_from_cache_or_decode(initial, false);
        } else {
            let restored = load_saved_library();
            if !restored.is_empty() {
                app.restore_from_cache_or_decode(restored, true);
            }
        }
        app.favorites = load_saved_favorites();
        app.apply_volume();
        app
    }

    /// Uses cached metadata where possible; only new or changed files are
    /// sent to the decoding worker. This is what makes restarts fast.
    ///
    /// `prepared` means the paths came from `library.txt`: they are already
    /// canonicalised, so the key can be built without another disk access.
    fn restore_from_cache_or_decode(&mut self, paths: Vec<PathBuf>, prepared: bool) {
        if self.loading {
            return;
        }
        let cached = cache::load();
        let mut missing = Vec::new();
        let mut seen = std::collections::HashSet::new();

        for path in paths {
            let key = if prepared {
                path.to_string_lossy().to_lowercase()
            } else {
                path_key(&path)
            };
            if !seen.insert(key.clone()) {
                continue;
            }
            match cached
                .get(&key)
                .filter(|entry| entry.matches_file())
            {
                Some(entry) => self.library.push(SoundEntry::from_cached(entry)),
                None => missing.push(path),
            }
        }

        if !missing.is_empty() {
            self.load_paths_prepared(missing);
        }
    }

    // -- preferences --------------------------------------------------------

    fn current_prefs(&self) -> Prefs {
        Prefs {
            light_mode: self.light_mode,
            volume: self.volume,
            show_tagged_only: self.show_tagged_only,
            soundcraft_dir: self.soundcraft_dir.clone(),
            soundcraft_session: self.soundcraft_session.clone(),
            soundcraft_reference: self.soundcraft_reference,
            soundcraft_open: self.soundcraft_open,
            group_by_folder: self.group_by_folder,
        }
    }

    /// Flags the preferences as changed; they are written on the next frame.
    fn mark_prefs_dirty(&mut self) {
        self.prefs_dirty = true;
        // A settings change must not wait for the next animation frame.
        self.prefs_repaint = true;
    }

    /// Writes the preferences once per change instead of once per widget frame.
    fn save_prefs_if_dirty(&mut self) {
        if !self.prefs_dirty {
            return;
        }
        let prefs = self.current_prefs();
        if let Err(err) = prefs::save(&prefs) {
            eprintln!("Sound Finder: could not save preferences: {err}");
        }
        self.prefs_dirty = false;
        self.light_mode_at_boot = prefs.light_mode;
    }

    // -- loading ------------------------------------------------------------

    fn add_folder_dialog(&mut self) {
        if let Some(folder) = rfd::FileDialog::new()
            .set_title("Choose a folder containing sounds")
            .pick_folder()
        {
            let paths = collect_audio_files(&folder);
            if paths.is_empty() {
                self.set_status("No supported audio files found in that folder.", true);
            } else {
                self.load_paths(paths);
            }
        }
    }

    fn add_files_dialog(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .set_title("Choose sound files")
            .add_filter("Audio", &AUDIO_EXTENSIONS)
            .pick_files()
        {
            self.load_paths(paths);
        }
    }

    fn load_paths(&mut self, paths: Vec<PathBuf>) {
        self.load_paths_inner(paths, true);
    }

    /// Same as `load_paths`, for batches that are already canonical, unique and
    /// known to exist (the restored library), so no disk access is repeated.
    fn load_paths_prepared(&mut self, paths: Vec<PathBuf>) {
        self.load_paths_inner(paths, false);
    }

    fn load_paths_inner(&mut self, paths: Vec<PathBuf>, check_disk: bool) {
        if self.loading {
            return;
        }

        let mut known: std::collections::HashSet<String> = self
            .library
            .iter()
            .map(|entry| path_key(&entry.path))
            .collect();

        let mut new_paths = Vec::new();
        for path in paths {
            if !is_audio_file(&path) {
                continue;
            }
            if !check_disk {
                if known.insert(path.to_string_lossy().to_lowercase()) {
                    new_paths.push(path);
                }
                continue;
            }
            if known.insert(path_key(&path)) {
                new_paths.push(path);
            }
        }

        if new_paths.is_empty() {
            self.set_status("No new sounds to load.", false);
            return;
        }

        let total = new_paths.len();
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));

        self.load_rx = Some(rx);
        self.load_total = total;
        self.load_done = 0;
        self.load_failed = 0;
        self.load_pending.clear();
        self.load_next = 0;
        self.loading = true;
        self.cancel = Arc::clone(&cancel);
        self.status = format!("Loading 0 / {total} sounds...");
        self.status_is_error = false;

        // One consumer per available core, capped to avoid disk thrashing.
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2)
            .clamp(1, 8);
        let queue = Arc::new(std::sync::Mutex::new(new_paths));
        let mut handles = Vec::with_capacity(threads);

        for _ in 0..threads {
            let queue = Arc::clone(&queue);
            let tx = tx.clone();
            let worker_cancel = Arc::clone(&cancel);
            handles.push(std::thread::spawn(move || loop {
                // Lock only to pop one path; decoding happens outside the lock.
                // `pop()` takes the last element, so its batch index is the
                // number of items left in the queue afterwards.
                let (path, index) = {
                    let mut queue = queue.lock().unwrap();
                    (queue.pop(), queue.len())
                };
                let Some(path) = path else { break };
                if worker_cancel.load(Ordering::Relaxed) {
                    break;
                }
                match decode_entry(&path) {
                    Ok(entry) => {
                        if tx.send(LoadMsg::Done(index, entry)).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        eprintln!("Sound Finder: skipping {}: {err}", path.display());
                        if tx.send(LoadMsg::Failed(index)).is_err() {
                            break;
                        }
                    }
                }
            }));
        }

        // A single joiner reports completion once every worker is done.
        std::thread::spawn(move || {
            for handle in handles {
                let _ = handle.join();
            }
            let _ = tx.send(LoadMsg::Finished);
        });
    }

    fn poll_loading(&mut self) {
        let Some(rx) = self.load_rx.take() else {
            return;
        };

        let mut finished = false;
        loop {
            match rx.try_recv() {
                Ok(LoadMsg::Done(index, entry)) => {
                    self.load_pending.insert(index, Some(entry));
                    self.load_done += 1;
                }
                Ok(LoadMsg::Failed(index)) => {
                    self.load_pending.insert(index, None);
                    self.load_done += 1;
                    self.load_failed += 1;
                }
                Ok(LoadMsg::Finished) => {
                    finished = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }

        // Workers finish out of order; insert results in their original batch
        // order so the table stays sorted as it grows.
        while let Some(result) = self.load_pending.remove(&self.load_next) {
            if let Some(entry) = result {
                self.library.push(entry);
            }
            self.load_next += 1;
        }

        if finished {
            // A cancelled batch can leave gaps; append whatever arrived.
            let mut leftovers: Vec<_> = self.load_pending.drain().collect();
            leftovers.sort_by_key(|(index, _)| *index);
            for (_, result) in leftovers {
                if let Some(entry) = result {
                    self.library.push(entry);
                }
            }
        }

        if finished || (self.load_total > 0 && self.load_done >= self.load_total) {
            self.loading = false;
            self.load_rx = None;
            let loaded = self.load_done.saturating_sub(self.load_failed);
            let failed = self.load_failed;
            let message = if failed > 0 {
                format!("Loaded {loaded} sound(s); {failed} file(s) could not be decoded.")
            } else {
                format!("Loaded {loaded} sound(s).")
            };
            self.set_status(&message, failed > 0);

        } else {
            self.load_rx = Some(rx);
            self.status = format!(
                "Loading {} / {} sounds...{}",
                self.load_done,
                self.load_total,
                if self.load_failed > 0 {
                    format!("  ({} skipped)", self.load_failed)
                } else {
                    String::new()
                }
            );
            self.status_is_error = false;
        }

        if finished {
            self.save_library();
            self.save_cache();
        }
    }

    /// Writes the decoded metadata so the next launch skips decoding.
    fn save_cache(&self) {
        let entries: Vec<CachedEntry> = self
            .library
            .iter()
            .map(|entry| {
                CachedEntry::new(
                    entry.path.clone(),
                    entry.sample_rate,
                    entry.channels,
                    entry.bitrate_kbps,
                    entry.duration_secs,
                    entry.waveform.clone(),
                )
            })
            .collect();
        match cache::save(&entries) {
            Ok(bytes) => eprintln!(
                "Sound Finder: cached {} entries ({:.1} MB)",
                entries.len(),
                bytes as f64 / 1_048_576.0
            ),
            Err(err) => eprintln!("Sound Finder: could not save cache: {err}"),
        }
    }

    /// Writes the paths of the loaded sounds so the next launch can restore them.
    fn save_library(&self) {
        let Some(path) = library_state_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let mut text = String::new();
        for entry in &self.library {
            let stored = fs::canonicalize(&entry.path).unwrap_or_else(|_| entry.path.to_path_buf());
            text.push_str(&stored.to_string_lossy());
            text.push('\n');
        }

        if let Err(err) = fs::write(&path, text) {
            eprintln!(
                "Sound Finder: could not save the sound list to {}: {err}",
                path.display()
            );
        }
    }

    fn cancel_loading(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.load_rx = None;
        self.loading = false;
        self.cancel = Arc::new(AtomicBool::new(false));
        self.save_library();
        self.save_cache();
        self.set_status("Loading cancelled.", false);
    }

    // -- playback -----------------------------------------------------------

    fn select_and_play(&mut self, index: usize) {
        if index >= self.library.len() {
            return;
        }
        if self.selected != Some(index) {
            self.clear_range();
        }
        self.selected = Some(index);
        self.start_playback(index);
    }

    /// Applies the current volume to the audio sink.
    fn apply_volume(&self) {
        if let Some(sink) = &self.sink {
            sink.set_volume(self.volume.clamp(0.0, 1.0));
        }
    }

    fn start_playback(&mut self, index: usize) {
        let start = if self.range.active {
            self.range.range_start
        } else {
            0.0
        };
        self.start_playback_at(index, start);
    }

    /// Starts or restarts `index` at `start` seconds.
    fn start_playback_at(&mut self, index: usize, start: f32) {
        let Some(sink) = self.sink.as_ref() else {
            self.set_status("Audio output is unavailable on this machine.", true);
            return;
        };
        sink.set_volume(self.volume.clamp(0.0, 1.0));
        let Some(entry) = self.library.get(index) else {
            return;
        };
        let duration = entry.duration_secs.max(0.0);
        let start = if self.range.active {
            start.clamp(self.range.range_start, self.range.range_end)
        } else if duration > 0.0 {
            start.clamp(0.0, duration)
        } else {
            0.0
        };

        sink.stop();
        match File::open(&entry.path)
            .map_err(|err| err.to_string())
            .and_then(|file| {
                Decoder::new(BufReader::new(file)).map_err(|err| err.to_string())
            }) {
            Ok(source) => {
                sink.append(source.skip_duration(Duration::from_secs_f32(start)));
                sink.play();
                self.playing = Some(index);
                self.play_started =
                    Some(Instant::now().checked_sub(Duration::from_secs_f32(start))
                        .unwrap_or_else(Instant::now));
                self.playhead = start;
                self.status = if start > 0.01 {
                    format!("Playing {} from {}", entry.name, format_time(start))
                } else {
                    format!("Playing {}", entry.name)
                };
                self.status_is_error = false;
            }
            Err(err) => {
                self.playing = None;
                self.play_started = None;
                self.playhead = 0.0;
                self.set_status(&format!("Could not play {}: {err}", entry.name), true);
            }
        }
    }

    /// Moves the playhead of `index` to `time` seconds and keeps the audio in sync.
    fn seek_to(&mut self, index: usize, time: f32) {
        let Some(entry) = self.library.get(index) else {
            return;
        };
        let duration = entry.duration_secs.max(0.001);
        let mut time = time.clamp(0.0, duration);

        if self.range.active {
            time = time.clamp(self.range.range_start, self.range.range_end);
        }

        self.playhead = time;

        if self.playing != Some(index) {
            // Not currently playing: start the sound at the requested position.
            self.start_playback_at(index, time);
            return;
        }

        let seek_result = self
            .sink
            .as_ref()
            .map(|sink| sink.try_seek(Duration::from_secs_f32(time)));
        match seek_result {
            Some(Ok(())) => {
                self.play_started = Some(
                    Instant::now()
                        .checked_sub(Duration::from_secs_f32(time))
                        .unwrap_or_else(Instant::now),
                );
            }
            _ => {
                // A decoder that cannot seek: restart from the requested position.
                self.start_playback_at(index, time);
            }
        }
    }

    fn stop_playback(&mut self) {
        if let Some(sink) = self.sink.as_ref() {
            sink.stop();
        }
        self.playing = None;
        self.play_started = None;
        self.playhead = if self.range.active {
            self.range.range_start
        } else {
            0.0
        };
    }

    fn clear_range(&mut self) {
        self.range.active = false;
        self.range.selecting = false;
        self.range.dragging = false;
        self.range.range_start = 0.0;
        self.range.range_end = 0.0;
        self.range.drag_in = 0.0;
        self.range.drag_out = 0.0;
    }

    /// Moves the In point of the active selection by `delta` seconds.
    fn move_range_in(&mut self, delta: f32) {
        let Some(index) = self.selected else {
            return;
        };
        let Some(entry) = self.library.get(index) else {
            return;
        };
        let duration = entry.duration_secs.max(0.0);
        if !self.range.active || duration <= 0.0 {
            return;
        }

        let min_gap = 0.02;
        let max_start = self.range.range_end - min_gap;
        if max_start < 0.0 {
            return;
        }

        let start = (self.range.range_start + delta).clamp(0.0, max_start);
        self.range.range_start = start;
        self.playhead = self.playhead.clamp(
            self.range.range_start,
            self.range.range_end
        );
        if self.playing == Some(index) {
            self.seek_to(index, self.playhead);
        }
    }

    /// Moves the Out point of the active selection by `delta` seconds.
    fn move_range_out(&mut self, delta: f32) {
        let Some(index) = self.selected else {
            return;
        };
        let Some(entry) = self.library.get(index) else {
            return;
        };
        let duration = entry.duration_secs.max(0.0);
        if !self.range.active || duration <= 0.0 {
            return;
        }

        let min_gap = 0.02;
        let min_end = self.range.range_start + min_gap;
        if min_end > duration {
            return;
        }

        let end = (self.range.range_end + delta).clamp(min_end, duration);
        self.range.range_end = end;
        self.playhead = self.playhead.clamp(
            self.range.range_start,
            self.range.range_end
        );
        if self.playing == Some(index) {
            self.seek_to(index, self.playhead);
        }
    }

    fn clear_selection(&mut self) {
        self.stop_playback();
        self.clear_range();
        self.selected = None;
        self.set_status("Selection cleared.", false);
    }

    /// Saves the current In/Out selection as a WAV excerpt.
    fn export_selection(&mut self) {
        let Some(index) = self.selected else {
            self.set_status("Select a sound first.", true);
            return;
        };

        if !self.range.active {
            self.set_status("Select an In/Out range before saving.", true);
            return;
        }

        let Some(entry) = self.library.get(index) else {
            self.selected = None;
            self.set_status("The selected sound is no longer available.", true);
            return;
        };

        let duration = entry.duration_secs.max(0.0);
        let start = self.range.range_start.clamp(0.0, duration);
        let end = self.range.range_end.clamp(0.0, duration);
        if end - start < 0.02 {
            self.set_status("The selected range is too short to save.", true);
            return;
        }

        let Some(parent) = entry.path.parent() else {
            self.set_status("Could not find the folder for this sound.", true);
            return;
        };

        let suggested = format!("{}_selection.wav", entry.name);
        let Some(output) = rfd::FileDialog::new()
            .set_title("Save the selected excerpt")
            .set_file_name(&suggested)
            .set_directory(&parent)
            .save_file() else {
            self.set_status("Save cancelled.", false);
            return;
        };

        if path_key(&output) == path_key(&entry.path) {
            self.set_status("Choose a different file name.", true);
            return;
        }

        match encode_wav_excerpt(entry, start, end) {
            Ok(bytes) => {
                if let Err(err) = fs::write(&output, &bytes) {
                    self.set_status(
                        &format!("Could not save the selection: {}", err),
                        true,
                    );
                } else {
                    self.set_status(
                        &format!("Saved selection to {}", output.display()),
                        false,
                    );
                }
            }
            Err(err) => {
                self.set_status(
                    &format!("Could not read {}: {}", entry.name, err),
                    true,
                );
            }
        }
    }

    /// Writes the current In/Out selection to a WAV file and queues it for the
    /// next drag, so the drop target receives only the excerpt.
    fn drag_excerpt(&mut self) {
        let Some(index) = self.selected else {
            return;
        };
        if !self.range.active {
            self.set_status("Select an In/Out range first.", true);
            return;
        }
        let Some(entry) = self.library.get(index).cloned() else {
            return;
        };

        let duration = entry.duration_secs.max(0.0);
        let start = self.range.range_start.clamp(0.0, duration);
        let end = self.range.range_end.clamp(0.0, duration);
        if end - start < 0.02 {
            self.set_status("The selected range is too short to drag.", true);
            return;
        }

        let Some(output) = excerpt_path(&entry, start, end) else {
            self.set_status("Could not work out where to put the excerpt.", true);
            return;
        };

        // Encoding reads the whole range again, so keep the borrow short.
        let encoded = encode_wav_excerpt(&entry, start, end);
        let bytes = match encoded {
            Ok(bytes) => bytes,
            Err(err) => {
                self.set_status(
                    &format!("Could not read {}: {err}", entry.name),
                    true,
                );
                return;
            }
        };

        if let Some(parent) = output.parent() {
            if let Err(err) = fs::create_dir_all(parent) {
                self.set_status(
                    &format!("Could not prepare the excerpt folder: {err}"),
                    true,
                );
                return;
            }
        }

        let written = match write_excerpt(&output, &bytes) {
            Ok(path) => path,
            Err(err) => {
                self.set_status(&format!("Could not write the excerpt: {err}"), true);
                return;
            }
        };

        self.set_status(
            &format!(
                "Excerpt {} to {} ({})",
                stamp(start),
                stamp(end),
                file_label(&written)
            ),
            false,
        );
        self.drag_request = Some(vec![written]);
    }

    fn clear_library(&mut self) {
        if self.loading {
            self.cancel_loading();
        }
        self.stop_playback();
        self.clear_range();
        self.selected = None;
        self.library.clear();
        self.search_query.clear();
        self.favorites.clear();
        self.show_tagged_only = false;
        self.save_library();
        self.save_cache();
        self.save_favorites();
        self.set_status("All sounds removed.", false);
    }

    fn tick(&mut self) {
        let Some(index) = self.playing else {
            return;
        };
        let Some(entry) = self.library.get(index) else {
            self.stop_playback();
            return;
        };

        let duration = entry.duration_secs;
        let elapsed = self
            .play_started
            .map(|start| start.elapsed().as_secs_f32())
            .unwrap_or(0.0);
        let ended = self
            .sink
            .as_ref()
            .map(|sink| sink.empty())
            .unwrap_or(true);

        self.playhead = elapsed.min(duration.max(0.0));

        if self.range.active && self.playhead >= self.range.range_end - 0.01 {
            self.start_playback_at(index, self.range.range_start);
            return;
        }

        if ended || elapsed >= duration.max(0.001) {
            let start = if self.range.active {
                self.range.range_start
            } else {
                0.0
            };
            self.start_playback_at(index, start);
            return;
        }
    }

    fn set_status(&mut self, message: &str, is_error: bool) {
        self.status = message.to_owned();
        self.status_is_error = is_error;
    }

    /// Number of sounds that currently match the search query and tag filter.
    fn matching_count(&self) -> usize {
        let query = self.search_query.trim().to_lowercase();
        let tagged_only = self.show_tagged_only;
        self.library
            .iter()
            .enumerate()
            .filter(|(index, entry)| {
                (!tagged_only || self.is_favorite(*index)) &&
                (query.is_empty() || entry.name.to_lowercase().contains(&query))
            })
            .count()
    }

    /// Rebuilds the grouped table layout when the library, the filter, the
    /// grouping preference or the folded folders changed.
    fn refresh_rows(&mut self) {
        let key = RowsKey {
            library_len: self.library.len(),
            query: self.search_query.trim().to_lowercase(),
            tagged_only: self.show_tagged_only,
            favorites: self.favorites.len(),
            grouped: self.group_by_folder,
            collapses: self.collapse_version,
        };
        if self.rows_key.as_ref() == Some(&key) {
            return;
        }

        let query = key.query.clone();
        let tagged_only = key.tagged_only;
        let visible: Vec<usize> = self
            .library
            .iter()
            .enumerate()
            .filter(|(index, entry)| {
                (!tagged_only || self.is_favorite(*index))
                    && (query.is_empty() || entry.name.to_lowercase().contains(&query))
            })
            .map(|(index, _)| index)
            .collect();

        self.rows = build_table_rows(&self.library, &visible, key.grouped, &self.collapsed);
        self.rows_key = Some(key);
    }

    /// Folds or unfolds one folder heading.
    fn toggle_group(&mut self, key: &str, label: &str, count: usize) {
        let key = key.to_owned();
        let was_folded = self.collapsed.remove(&key);
        if !was_folded {
            self.collapsed.insert(key);
        }
        self.collapse_version = self.collapse_version.wrapping_add(1);
        self.save_collapsed();

        self.set_status(
            &format!(
                "{} {} ({} sound{}).",
                if was_folded { "Unfolded" } else { "Folded" },
                label,
                count,
                if count == 1 { "" } else { "s" }
            ),
            false,
        );
    }

    /// Unfolds every folder at once.
    fn unfold_all(&mut self) {
        if self.collapsed.is_empty() {
            return;
        }
        self.collapsed.clear();
        self.collapse_version = self.collapse_version.wrapping_add(1);
        self.save_collapsed();
    }

    /// Remembers folded folders so they stay folded on the next run.
    fn save_collapsed(&self) {
        let Some(path) = collapsed_state_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let mut keys: Vec<&str> = self.collapsed.iter().map(String::as_str).collect();
        keys.sort_unstable();
        let mut text = keys.join("\n");
        if !text.is_empty() {
            text.push('\n');
        }
        let _ = fs::write(&path, text);
    }

    /// Arrow keys: Up/Down walk the table, Left/Right jump three seconds.
    fn handle_navigation_keys(&mut self, ctx: &egui::Context) {
        // The search field and the modal windows own the keyboard.
        if self.text_input_focus
            || self.show_settings
            || self.show_help
            || self.show_about
            || self.show_soundcraft_choice
        {
            return;
        }

        let (up, down, left, right) = ctx.input(|input| {
            (
                input.key_pressed(egui::Key::ArrowUp),
                input.key_pressed(egui::Key::ArrowDown),
                input.key_pressed(egui::Key::ArrowLeft),
                input.key_pressed(egui::Key::ArrowRight),
            )
        });

        if up || down {
            self.step_sound(if down { 1 } else { -1 });
        }

        if left || right {
            self.nudge_playhead(if right {
                SEEK_STEP_SECS
            } else {
                -SEEK_STEP_SECS
            });
        }
    }

    /// Selects and plays the next or previous sound, following the table order.
    fn step_sound(&mut self, step: isize) {
        let order: Vec<usize> = self
            .rows
            .iter()
            .filter_map(|row| match row {
                TableRow::Sound { index } => Some(*index),
                TableRow::Group { .. } => None,
            })
            .collect();

        let Some(target) = step_index(&order, self.selected, step) else {
            return;
        };

        self.select_and_play(target);
        self.scroll_to_selected = true;
    }

    /// Moves the playhead by `delta` seconds, restarting the decoder if needed.
    fn nudge_playhead(&mut self, delta: f32) {
        let Some(index) = self.selected else {
            return;
        };
        let Some(entry) = self.library.get(index) else {
            return;
        };

        let target = (self.playhead + delta).clamp(0.0, entry.duration_secs.max(0.0));
        self.seek_to(index, target);
        self.set_status(
            &format!(
                "{} {}",
                if delta > 0.0 {
                    "Jumped forward to"
                } else {
                    "Jumped back to"
                },
                format_time(self.playhead)
            ),
            false,
        );
    }

    // -- UI -----------------------------------------------------------------

    fn toolbar_ui(&mut self, ui: &mut egui::Ui) {
        // Wrapped rather than plain horizontal: at the minimum window width the
        // buttons flow onto a second line instead of being clipped.
        ui.horizontal_wrapped(|ui| {
            if gear_button(ui).clicked() {
                self.show_settings = true;
            }
            ui.add_space(2.0);
            ui.label(
                RichText::new("Sound Finder")
                    .font(FontId::new(30.0, title_family()))
                    .color(TITLE_COLOR),
            );
            ui.add_space(14.0);

            if ui
                .add_enabled(!self.loading, egui::Button::new("Add folder..."))
                .on_hover_text("Scan a folder and all of its sub-folders")
                .clicked()
            {
                self.add_folder_dialog();
            }
            if ui
                .add_enabled(!self.loading, egui::Button::new("Add files..."))
                .clicked()
            {
                self.add_files_dialog();
            }

            if search_button(ui, self.search_open).clicked() {
                self.search_open = !self.search_open;
                if self.search_open {
                    self.search_focus = true;
                } else {
                    self.search_query.clear();
                }
            }
            self.text_input_focus = false;
            if self.search_open {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("Search by name...")
                        .desired_width(190.0),
                );
                if self.search_focus {
                    response.request_focus();
                    self.search_focus = false;
                }
                self.text_input_focus = response.has_focus();
                if response.has_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    self.search_query.clear();
                    self.search_open = false;
                }
                if search_clear_button(ui, !self.search_query.is_empty()).clicked()
                    && !self.search_query.is_empty()
                {
                    self.search_query.clear();
                    self.search_focus = true;
                }
            }
                        if self.loading {
                ui.add_space(6.0);
                ui.add(egui::Spinner::new().size(14.0));
            }

            if ui
                .add_enabled(
                    !self.library.is_empty(),
                    egui::Button::new(
                        if self.show_tagged_only {
                            "All sounds"
                        } else {
                            "Tagged only"
                        }
                    ),
                )
                .on_hover_text("Filter the table to sounds you tagged")
                .clicked()
            {
                self.show_tagged_only = !self.show_tagged_only;
                self.mark_prefs_dirty();
            }

            if ui
                .add(egui::Button::new("Tagged sounds..."))
                .on_hover_text(
                    "A window with only your tagged sounds: play them, \
                     copy their link, or drag them into another application",
                )
                .clicked()
            {
                self.show_favorites = true;
            }

            // Secondary actions live in a menu: as buttons they no longer fit
            // on one bar at a normal window width.
            ui.menu_button("More...", |ui| {
                if ui
                    .add_enabled(
                        !self.favorites.is_empty(),
                        egui::Button::new("Export list..."),
                    )
                    .on_hover_text("Save a list of tagged sounds with their full paths")
                    .clicked()
                {
                    self.export_favorites_list();
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        !self.favorites.is_empty(),
                        egui::Button::new("To SoundCraft..."),
                    )
                    .on_hover_text("Create a SoundCraft session with the tagged sounds")
                    .clicked()
                {
                    self.export_to_soundcraft();
                    ui.close_menu();
                }
                ui.separator();
                if ui
                    .add_enabled(
                        self.selected.is_some(),
                        egui::Button::new("Clear selection"),
                    )
                    .on_hover_text("Deselect every sound and stop playback")
                    .clicked()
                {
                    self.clear_selection();
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        !self.library.is_empty() || self.loading,
                        egui::Button::new("Clear list"),
                    )
                    .on_hover_text("Remove every loaded sound")
                    .clicked()
                {
                    self.clear_library();
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        !self.favorites.is_empty(),
                        egui::Button::new("Clear tags"),
                    )
                    .on_hover_text("Remove every tag")
                    .clicked()
                {
                    self.clear_favorites();
                    ui.close_menu();
                }
            });

            let count = self.library.len();
            let matching = self.matching_count();
            let searching = !self.search_query.trim().is_empty();
            let tagged = self.show_tagged_only;

            let label = if tagged && searching {
                format!("{matching} tagged matches of {count} sounds")
            } else if tagged {
                format!(
                    "{matching} tagged sound{} of {count}",
                    if matching == 1 { "" } else { "s" }
                )
            } else if searching {
                format!("{matching} of {count} sounds")
            } else {
                format!(
                    "{count} sound{}",
                    if count == 1 { "" } else { "s" }
                )
            };

            ui.add_space(4.0);
            ui.label(
                RichText::new(label)
                    .size(12.5)
                    .color(theme().muted),
            );
        });

        // The status line gets its own row: sharing the first one pushed it
        // past the right edge, where it was never visible.
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(&self.status)
                        .size(11.5)
                        .color(if self.status_is_error {
                            theme().error
                        } else {
                            theme().muted
                        }),
                )
                .truncate(),
            );
        });
    }

    fn is_favorite(&self, index: usize) -> bool {
        let Some(entry) = self.library.get(index) else {
            return false;
        };

        self.favorites.contains(&library_key(&entry.path))
    }

    fn toggle_favorite(&mut self, index: usize) {
        let Some(entry) = self.library.get(index) else {
            return;
        };

        let key = path_key(&entry.path);
        let exists = self.favorites.contains(&key);

        if exists {
            self.favorites.retain(|favorite| *favorite != key);

            self.set_status(
                &format!("Removed {} from tags.", entry.name),
                false,
            );
        } else {
            self.favorites.push(key);

            self.set_status(
                &format!("Tagged {}.", entry.name),
                false,
            );
        }

        self.save_favorites();
    }

    fn save_favorites(&self) {
        let Some(path) = favorites_state_path() else {
            return;
        };

        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let mut text = String::new();
        for key in &self.favorites {
            text.push_str(&*key);
            text.push('\n');
        }

        if let Err(err) = fs::write(&path, text) {
            eprintln!(
                "Sound Finder: could not save tags to {}: {err}",
                path.display()
            );
        }
    }

    /// Sounds marked as favourite, with the paths needed to find them again.
    fn favorite_entries(&self) -> Vec<&SoundEntry> {
        self.library
            .iter()
            .filter(|entry| self.favorites.contains(&library_key(&entry.path)))
            .collect()
    }

    /// Writes a UTF-8 text file: name and full path of each favourite.
    fn export_favorites_list(&mut self) {
        let entries = self.favorite_entries();
        if entries.is_empty() {
            self.set_status("No tagged sounds to export.", true);
            return;
        }

        let Some(output) = rfd::FileDialog::new()
            .set_title("Save the list of tagged sounds")
            .set_file_name("soundfinder_favorites.txt")
            .save_file()
        else {
            self.set_status("Export cancelled.", false);
            return;
        };

        let mut text = String::from("Sound Finder - tagged sounds\n");
        for entry in entries {
            text.push_str(&format!("{}\t{}\n", entry.name, entry.path.display()));
        }
        match fs::write(&output, text) {
            Ok(()) => self.set_status(
                &format!("Exported {} tagged sounds to {}", self.favorites.len(), output.display()),
                false,
            ),
            Err(err) => self.set_status(&format!("Could not export list: {err}"), true),
        }
    }

    /// Tagged sounds as (name, path), owned so the UI can act on them freely.
    fn tagged_sounds(&self) -> Vec<(String, PathBuf)> {
        self.library
            .iter()
            .filter(|entry| self.favorites.contains(&library_key(&entry.path)))
            .map(|entry| (entry.name.clone(), entry.path.clone()))
            .collect()
    }

    /// Every tagged sound with the path to reach it, whether or not it is still
    /// part of the loaded library. The index is `Some` when the sound can be
    /// played from the current list.
    fn favorite_rows(&self) -> Vec<FavoriteRow> {
        let mut rows = Vec::new();
        let mut seen = std::collections::HashSet::new();

        for (index, entry) in self.library.iter().enumerate() {
            let key = library_key(&entry.path);
            if self.favorites.contains(&key) && seen.insert(key) {
                rows.push(FavoriteRow {
                    name: entry.name.clone(),
                    path: entry.path.clone(),
                    index: Some(index),
                    missing: false,
                });
            }
        }

        // Tags whose file is not in the list any more still deserve a link.
        for key in &self.favorites {
            if !seen.insert(key.clone()) {
                continue;
            }
            let path = PathBuf::from(key);
            let exists = path.is_file();
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| key.clone());
            rows.push(FavoriteRow {
                name,
                path,
                index: None,
                missing: !exists,
            });
        }

        rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        rows
    }

    /// Window listing only the tagged sounds: click to play, drag into a DAW,
    /// or copy the link to paste it anywhere.
    fn favorites_window(&mut self, ctx: &egui::Context) {
        if !self.show_favorites {
            return;
        }

        let rows = self.favorite_rows();
        let playing = self.playing;

        let mut open = self.show_favorites;
        let mut play = None;
        let mut reveal = None;
        let mut copy = None;
        let mut untag = None;
        let mut drag = None;
        let mut copy_all = false;
        let mut export = false;
        let mut to_soundcraft = false;

        egui::Window::new("Tagged sounds")
            .open(&mut open)
            .default_width(660.0)
            .default_height(360.0)
            .min_width(460.0)
            .min_height(200.0)
            .resizable(true)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(theme().player_bg)
                    .inner_margin(egui::Margin::same(14.0))
                    .rounding(10.0)
                    .stroke(Stroke::new(1.0_f32, theme().border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} sound{}",
                            rows.len(),
                            if rows.len() == 1 { "" } else { "s" }
                        ))
                        .size(13.0)
                        .strong()
                        .color(theme().text),
                    );

                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if ui
                                .add_enabled(
                                    !rows.is_empty(),
                                    egui::Button::new("To SoundCraft..."),
                                )
                                .clicked()
                            {
                                to_soundcraft = true;
                            }
                            if ui
                                .add_enabled(
                                    !rows.is_empty(),
                                    egui::Button::new("Export list..."),
                                )
                                .clicked()
                            {
                                export = true;
                            }
                            if ui
                                .add_enabled(
                                    !rows.is_empty(),
                                    egui::Button::new("Copy all links"),
                                )
                                .on_hover_text("Put every path on the clipboard, one per line")
                                .clicked()
                            {
                                copy_all = true;
                            }
                        },
                    );
                });

                ui.add_space(2.0);
                ui.label(
                    RichText::new(
                        "Click a sound to play it, drag it into a DAW or an open project, \
                         or copy its link.",
                    )
                    .size(11.0)
                    .color(theme().muted),
                );
                ui.add_space(8.0);

                if rows.is_empty() {
                    ui.add_space(30.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("No tagged sounds yet.")
                                .size(13.0)
                                .color(theme().muted),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Click the heart next to a sound to add it here.")
                                .size(11.0)
                                .color(theme().muted),
                        );
                    });
                    ui.add_space(30.0);
                    return;
                }

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for row in &rows {
                            let width = ui.available_width();
                            let (rect, response) = ui.allocate_exact_size(
                                Vec2::new(width, 46.0),
                                Sense::click_and_drag(),
                            );
                            let response = response
                                .on_hover_cursor(egui::CursorIcon::Grab)
                                .on_hover_text(format!(
                                    "{}\n{}\n\nClick to play, drag to drop the file into \
                                     another application.",
                                    row.name,
                                    plain_path(&row.path).display()
                                ));

                            if !ui.is_rect_visible(rect) {
                                continue;
                            }

                            let hovered = response.hovered();
                            let background = if hovered {
                                theme().row_hover
                            } else {
                                theme().row_bg
                            };
                            ui.painter().rect_filled(rect, 4.0, background);
                            ui.painter().line_segment(
                                [
                                    egui::pos2(rect.left(), rect.bottom()),
                                    egui::pos2(rect.right(), rect.bottom()),
                                ],
                                Stroke::new(1.0_f32, theme().border),
                            );

                            // Two buttons on the right, then the text is
                            // clipped so it never runs underneath them.
                            let buttons_width = 116.0;
                            let copy_rect = Rect::from_min_size(
                                egui::pos2(rect.right() - 58.0, rect.center().y - 11.0),
                                Vec2::new(52.0, 22.0),
                            );
                            let open_rect = Rect::from_min_size(
                                egui::pos2(
                                    rect.right() - buttons_width,
                                    rect.center().y - 11.0,
                                ),
                                Vec2::new(52.0, 22.0),
                            );

                            let text_clip = Rect::from_min_max(
                                egui::pos2(rect.left() + 8.0, rect.top()),
                                egui::pos2(rect.right() - buttons_width - 8.0, rect.bottom()),
                            );
                            let painter = ui.painter().with_clip_rect(text_clip);

                            let name_color = if row.missing {
                                theme().muted
                            } else {
                                theme().text
                            };

                            if row.index.is_some() && row.index == playing {
                                ui.painter().circle_filled(
                                    egui::pos2(rect.left() + 5.0, rect.center().y - 8.0),
                                    2.5,
                                    theme().accent,
                                );
                            }

                            painter.text(
                                egui::pos2(rect.left() + 12.0, rect.center().y - 8.0),
                                Align2::LEFT_CENTER,
                                &row.name,
                                FontId::proportional(13.5),
                                if row.index.is_some() && row.index == playing {
                                    theme().accent
                                } else {
                                    name_color
                                },
                            );
                            painter.text(
                                egui::pos2(rect.left() + 12.0, rect.center().y + 9.0),
                                Align2::LEFT_CENTER,
                                if row.missing {
                                    format!("{} (missing)", plain_path(&row.path).display())
                                } else {
                                    plain_path(&row.path).display().to_string()
                                },
                                FontId::proportional(10.5),
                                if row.missing {
                                    theme().error
                                } else {
                                    theme().muted
                                },
                            );

                            if ui
                                .put(open_rect, egui::Button::new(RichText::new("Open").size(11.5)))
                                .on_hover_text("Show the file in Explorer")
                                .clicked()
                            {
                                reveal = Some(row.path.clone());
                            }
                            if ui
                                .put(
                                    copy_rect,
                                    egui::Button::new(RichText::new("Copy").size(11.5)),
                                )
                                .on_hover_text("Copy the link to this sound")
                                .clicked()
                            {
                                copy = Some(row.path.clone());
                            }

                            if response.clicked() {
                                if let Some(index) = row.index {
                                    play = Some(index);
                                } else {
                                    reveal = Some(row.path.clone());
                                }
                            }
                            if response.double_clicked() {
                                untag = Some(row.path.clone());
                            }
                            if response.drag_started() {
                                drag = Some(row.path.clone());
                            }
                        }
                    });
            });

        self.show_favorites = open;

        if let Some(index) = play {
            self.select_and_play(index);
        }
        if let Some(path) = reveal {
            open_containing_folder(&path);
            self.set_status(
                &format!("Opened the folder containing {}.", file_label(&path)),
                false,
            );
        }
        if let Some(path) = copy {
            ctx.copy_text(plain_path(&path).display().to_string());
            self.set_status(
                &format!("Copied the link to {}.", file_label(&path)),
                false,
            );
        }
        if let Some(path) = untag {
            let key = path_key(&path);
            self.favorites.retain(|favorite| *favorite != key);
            self.save_favorites();
            self.set_status(
                &format!("Removed {} from tags.", file_label(&path)),
                false,
            );
        }
        if copy_all {
            let text = rows
                .iter()
                .map(|row| plain_path(&row.path).display().to_string())
                .collect::<Vec<_>>()
                .join("\r\n");
            ctx.copy_text(text);
            self.set_status(
                &format!("Copied {} links to the clipboard.", rows.len()),
                false,
            );
        }
        if export {
            self.export_favorites_list();
        }
        if to_soundcraft {
            self.export_to_soundcraft();
        }
        if let Some(path) = drag {
            // Started at the end of the frame: `DoDragDrop` runs its own
            // message loop and only returns once the drop happens.
            self.drag_request = Some(vec![path]);
        }
    }

    /// Entry point for "To SoundCraft...". When a session is already known the
    /// user chooses between adding to it and starting a new one; otherwise the
    /// new-session dialog opens straight away.
    fn export_to_soundcraft(&mut self) {
        if self.tagged_sounds().is_empty() {
            self.set_status("Tag some sounds first.", true);
            return;
        }

        if self.current_session().is_some() {
            self.show_soundcraft_choice = true;
        } else {
            self.export_to_new_session();
        }
    }

    /// The remembered session, if it still exists on disk.
    fn current_session(&self) -> Option<PathBuf> {
        if self.soundcraft_session.is_empty() {
            return None;
        }
        let path = PathBuf::from(&self.soundcraft_session);
        if path.is_file() {
            Some(path)
        } else {
            None
        }
    }

    /// Asks for a new session file and sends the tagged sounds there.
    fn export_to_new_session(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Create a SoundCraft session")
            .set_file_name("soundfinder_favorites.scraft");
        if let Some(previous) = PathBuf::from(&self.soundcraft_session).parent() {
            if previous.is_dir() {
                dialog = dialog.set_directory(previous);
            }
        }
        let Some(output) = dialog.save_file() else {
            self.set_status("Export cancelled.", false);
            return;
        };
        self.export_to_soundcraft_into(output);
    }

    /// Adds the tagged sounds to `output`, creating the session if needed.
    /// Sounds already sent to that session are skipped, so exports accumulate.
    fn export_to_soundcraft_into(&mut self, output: PathBuf) {
        let configured = self.soundcraft_dir.clone();
        let Some(cli) = soundcraft::find_cli(&configured) else {
            self.soundcraft_status =
                "SoundCraft CLI not found - choose its installation folder in Settings.".to_owned();
            let message = self.soundcraft_status.clone();
            self.set_status(&message, true);
            return;
        };

        let tagged = self.tagged_sounds();
        if tagged.is_empty() {
            self.set_status("Tag some sounds first.", true);
            return;
        }

        let already = soundcraft::exported_paths(&output);
        let mut fresh = Vec::new();
        let mut skipped = 0_usize;
        for (_, path) in &tagged {
            if already.contains(&path_key(path)) {
                skipped += 1;
            } else {
                fresh.push(path.clone());
            }
        }

        let session_existed = output.is_file();
        if fresh.is_empty() {
            self.soundcraft_status =
                format!("All {skipped} tagged sounds are already in this session");
            let message = self.soundcraft_status.clone();
            self.set_status(&message, false);
            self.open_soundcraft_if_wanted(&cli, &output);
            return;
        }

        let all_paths: Vec<PathBuf> = tagged.iter().map(|(_, path)| path.clone()).collect();
        match soundcraft::export_into_session(
            &cli,
            &output,
            &fresh,
            &all_paths,
            self.soundcraft_reference,
        ) {
            Ok(outcome) => {
                let _ = soundcraft::record_exported(&output, &fresh);
                self.soundcraft_session = output.to_string_lossy().to_string();
                self.mark_prefs_dirty();

                let mode = if outcome.referenced {
                    "referenced"
                } else {
                    "copied"
                };
                let action = if session_existed { "Added" } else { "Created" };
                self.soundcraft_status = format!(
                    "{action} {} sound(s), {skipped} already present ({mode})",
                    outcome.added
                );
                let message = self.soundcraft_status.clone();
                self.set_status(&message, false);
                self.open_soundcraft_if_wanted(&cli, &output);
            }
            Err(err) => {
                self.soundcraft_status = err.clone();
                self.set_status(&format!("SoundCraft export failed: {err}"), true);
            }
        }
    }

    /// Small window offering to add to the current project or start a new one.
    fn soundcraft_choice_window(&mut self, ctx: &egui::Context) {
        if !self.show_soundcraft_choice {
            return;
        }
        let Some(session) = self.current_session() else {
            // The remembered session vanished: fall back to creating one.
            self.show_soundcraft_choice = false;
            self.export_to_new_session();
            return;
        };

        let tagged = self.tagged_sounds();
        let already = soundcraft::exported_paths(&session);
        let pending = tagged
            .iter()
            .filter(|(_, path)| !already.contains(&path_key(path)))
            .count();
        let session_name = session
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| session.display().to_string());

        let mut add = false;
        let mut create = false;
        let mut cancel = false;

        egui::Window::new("Send to SoundCraft")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(380.0)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(theme().player_bg)
                    .inner_margin(egui::Margin::same(16.0))
                    .rounding(10.0)
                    .stroke(Stroke::new(1.0_f32, theme().border)),
            )
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!("{} tagged sound(s)", tagged.len()))
                        .size(13.0)
                        .strong()
                        .color(theme().text),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(if pending == 0 {
                        "Nothing new to send: every tagged sound is already in the project."
                            .to_owned()
                    } else {
                        format!("{pending} new sound(s) will be added, {} already there.", tagged.len() - pending)
                    })
                    .size(11.5)
                    .color(theme().muted),
                );

                ui.add_space(12.0);
                if ui
                    .add_sized(
                        [ui.available_width(), 32.0],
                        egui::Button::new(format!("Add to current project: {session_name}")),
                    )
                    .clicked()
                {
                    add = true;
                }
                ui.add_space(6.0);
                if ui
                    .add_sized(
                        [ui.available_width(), 32.0],
                        egui::Button::new("New session..."),
                    )
                    .clicked()
                {
                    create = true;
                }
                ui.add_space(6.0);
                if ui
                    .add_sized([ui.available_width(), 26.0], egui::Button::new("Cancel"))
                    .clicked()
                {
                    cancel = true;
                }
            });

        if cancel {
            self.show_soundcraft_choice = false;
        } else if add {
            self.show_soundcraft_choice = false;
            self.export_to_soundcraft_into(session);
        } else if create {
            self.show_soundcraft_choice = false;
            self.export_to_new_session();
        }
    }

    fn open_soundcraft_if_wanted(&mut self, cli: &Path, session: &Path) {
        if !self.soundcraft_open {
            return;
        }
        if let Err(err) = soundcraft::open_session(cli, session) {
            eprintln!("Sound Finder: could not open SoundCraft: {err}");
        }
    }

    fn clear_favorites(&mut self) {
        self.favorites.clear();
        self.show_tagged_only = false;
        self.save_favorites();
        self.mark_prefs_dirty();
        self.set_status("All tags cleared.", false);
    }

    fn table_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);

        if self.library.is_empty() {
            self.empty_state_ui(ui);
            return;
        }

        if !self
            .rows
            .iter()
            .any(|row| matches!(row, TableRow::Sound { .. }))
        {
            self.no_matches_ui(ui);
            return;
        }

        let width = ui.available_width();
        draw_header(ui, width);

        let mut clicked_row = None;
        let mut clicked_link = None;
        let mut clicked_tag = None;
        let mut clicked_group = None;
        let mut drag_row = None;

        let rows = &self.rows;
        let library = &self.library;
        let selected = self.selected;
        let playing = self.playing;
        let scroll_to_selected = self.scroll_to_selected;

        let total_height: f32 = rows.iter().map(TableRow::height).sum();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, viewport| {
                let (content, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), total_height),
                    Sense::hover(),
                );
                let left = content.left();
                let top = content.top();
                let row_width = content.width();

                // First row touching the viewport: everything above is skipped
                // rather than laid out, so a 7 000-sound library stays cheap.
                let mut offset = 0.0_f32;
                let mut start = 0;
                while start < rows.len() {
                    let height = rows[start].height();
                    if offset + height > viewport.min.y {
                        break;
                    }
                    offset += height;
                    start += 1;
                }

                // Keyboard navigation: bring the new row into view.
                if scroll_to_selected {
                    if let Some(wanted) = selected {
                        let mut y = 0.0_f32;
                        for row in rows.iter() {
                            if let TableRow::Sound { index } = row {
                                if *index == wanted {
                                    ui.scroll_to_rect(
                                        Rect::from_min_size(
                                            egui::pos2(left, top + y),
                                            Vec2::new(row_width, row.height()),
                                        ),
                                        Some(egui::Align::Center),
                                    );
                                    break;
                                }
                            }
                            y += row.height();
                        }
                    }
                }

                let mut y = offset;
                for (n, row) in rows.iter().enumerate().skip(start) {
                    if y > viewport.max.y {
                        break;
                    }

                    let height = row.height();
                    let rect = Rect::from_min_size(
                        egui::pos2(left, top + y),
                        Vec2::new(row_width, height),
                    );

                    if let TableRow::Group {
                        key,
                        label,
                        detail,
                        count,
                        collapsed,
                    } = row
                    {
                        let response = ui
                            .interact(
                                rect,
                                ui.id().with(("group", key.as_str())),
                                Sense::click(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!(
                                "{}\n{}\n\nClick to {} this folder.",
                                label,
                                detail,
                                if *collapsed { "unfold" } else { "fold" }
                            ));

                        if ui.is_rect_visible(rect) {
                            draw_group_header(
                                ui,
                                rect,
                                label,
                                *count,
                                *collapsed,
                                response.hovered(),
                            );
                        }

                        if response.clicked() {
                            clicked_group = Some((key.clone(), label.clone(), *count));
                        }
                        y += height;
                        continue;
                    }

                    let TableRow::Sound { index } = row else {
                        y += height;
                        continue;
                    };
                    let index = *index;
                    let entry = &library[index];
                    let is_selected = selected == Some(index);
                    let is_playing = playing == Some(index);

                    let response = ui.interact(
                        rect,
                        ui.id().with(("sound", index)),
                        Sense::click_and_drag(),
                    );

                    if ui.is_rect_visible(rect) {
                        let response = response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!(
                                "{}\n{}\n\nDrag to drop this file into another application.",
                                entry.name,
                                plain_path(&entry.path).display()
                            ));

                        if response.drag_started() {
                            drag_row = Some(index);
                        }

                        let background = if is_selected {
                            if response.hovered() {
                                theme().selected_hover
                            } else {
                                theme().selected_bg
                            }
                        } else if response.hovered() {
                            theme().row_hover
                        } else if n % 2 == 0 {
                            theme().row_bg
                        } else {
                            theme().row_alt_bg
                        };

                        let painter = ui.painter();
                        painter.rect_filled(rect, 0.0, background);

                        if is_selected {
                            painter.rect_filled(
                                Rect::from_min_size(
                                    rect.left_top(),
                                    Vec2::new(3.0, rect.height()),
                                ),
                                0.0,
                                theme().selected_text,
                            );
                        }

                        painter.line_segment(
                            [
                                egui::pos2(rect.left(), rect.bottom()),
                                egui::pos2(rect.right(), rect.bottom()),
                            ],
                            Stroke::new(1.0_f32, theme().border),
                        );

                        let columns = Columns::new(rect.width());

                        let name_color = if is_selected {
                            theme().selected_text
                        } else {
                            theme().text
                        };
                        let meta_color = if is_selected {
                            theme().selected_text
                        } else {
                            theme().muted
                        };

                        let link_area = Rect::from_min_max(
                            egui::pos2(rect.left() + columns.link_x - 2.0, rect.top()),
                            egui::pos2(rect.right() - 6.0, rect.bottom()),
                        );

                        let link_hovered = response
                            .hover_pos()
                            .map(|pos| link_area.contains(pos))
                            .unwrap_or(false);

                        let link_color = if is_selected {
                            theme().selected_text
                        } else if link_hovered {
                            theme().text
                        } else {
                            theme().accent
                        };

                        let name_clip = Rect::from_min_max(
                            egui::pos2(rect.left() + 14.0, rect.top()),
                            egui::pos2(
                                rect.left() + columns.bitrate_x - 8.0,
                                rect.bottom(),
                            ),
                        );
                        let name_painter = painter.with_clip_rect(name_clip);

                        if is_playing {
                            let y = rect.center().y;
                            painter.circle_filled(
                                egui::pos2(rect.left() + 7.0, y),
                                2.5,
                                if is_selected {
                                    theme().selected_text
                                } else {
                                    theme().accent
                                },
                            );
                        }

                        name_painter.text(
                            egui::pos2(rect.left() + 14.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            &entry.name,
                            FontId::proportional(14.0),
                            name_color,
                        );

                        painter.text(
                            egui::pos2(rect.left() + columns.bitrate_x, rect.center().y),
                            Align2::LEFT_CENTER,
                            entry.bitrate_text(),
                            FontId::proportional(12.5),
                            meta_color,
                        );

                        painter.text(
                            egui::pos2(rect.left() + columns.frequency_x, rect.center().y),
                            Align2::LEFT_CENTER,
                            entry.frequency_text(),
                            FontId::proportional(12.5),
                            meta_color,
                        );

                        let link_rect = painter.text(
                            egui::pos2(rect.left() + columns.link_x + 2.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            "Open",
                            FontId::proportional(12.5),
                            link_color,
                        );

                        painter.line_segment(
                            [
                                egui::pos2(link_rect.left(), link_rect.bottom() + 1.0),
                                egui::pos2(link_rect.right(), link_rect.bottom() + 1.0),
                            ],
                            Stroke::new(1.0_f32, link_color),
                        );

                        let tagged = self.is_favorite(index);
                        let tag_center = egui::pos2(rect.right() - 18.0, rect.center().y);
                        let tag_area = Rect::from_center_size(
                            tag_center,
                            Vec2::new(18.0, 18.0),
                        );

                        let tag_bg = if tagged {
                            theme().selected_bg
                        } else {
                            theme().widget_bg
                        };
                        let tag_fg = if tagged {
                            theme().selected_text
                        } else {
                            theme().muted
                        };

                        painter.circle_filled(tag_center, 8.0, tag_bg);
                        painter.circle_stroke(
                            tag_center,
                            8.0,
                            Stroke::new(1.0_f32, theme().border),
                        );
                        painter.text(
                            tag_center,
                            Align2::CENTER_CENTER,
                            "♥",
                            FontId::proportional(13.0),
                            tag_fg,
                        );

                        if response.clicked() {
                            let clicked_pos = response
                                .interact_pointer_pos()
                                .or_else(|| response.hover_pos());

                            if clicked_pos
                                .map(|pos| tag_area.contains(pos))
                                .unwrap_or(false)
                            {
                                clicked_tag = Some(index);
                            } else if clicked_pos
                                .map(|pos| link_area.contains(pos))
                                .unwrap_or(false)
                            {
                                clicked_link = Some(index);
                            } else {
                                clicked_row = Some(index);
                            }
                        }
                    }

                    y += height;
                }
            });

        if let Some((key, label, count)) = clicked_group {
            self.toggle_group(&key, &label, count);
        }

        self.scroll_to_selected = false;

        if let Some(index) = clicked_tag {
            self.toggle_favorite(index);
        }

        if let Some(index) = clicked_link {
            if let Some(entry) = self.library.get(index) {
                let path = entry.path.clone();
                let name = entry.name.clone();

                open_containing_folder(&path);
                self.set_status(
                    &format!("Opened the folder containing {name}."),
                    false,
                );
            }
        }

        if let Some(index) = clicked_row {
            self.select_and_play(index);
        }

        if let Some(index) = drag_row {
            if let Some(entry) = self.library.get(index) {
                self.drag_request = Some(vec![entry.path.clone()]);
            }
        }
    }

    fn empty_state_ui(&mut self, ui: &mut egui::Ui) {
        ui.add_space(70.0);

        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("No sounds loaded")
                    .size(22.0)
                    .strong()
                    .color(theme().text),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new("Add a folder and Sound Finder will scan it recursively.")
                    .size(13.5)
                    .color(theme().muted),
            );
            ui.add_space(16.0);

            if ui.button("Choose a folder...").clicked() {
                self.add_folder_dialog();
            }

            ui.add_space(18.0);
            ui.label(
                RichText::new("You can also drag a folder or sound files onto this window.")
                    .size(11.5)
                    .color(theme().dim),
            );
        });
    }

    fn no_matches_ui(&mut self, ui: &mut egui::Ui) {
        let query = self.search_query.trim().to_owned();

        ui.add_space(70.0);

        ui.vertical_centered(|ui| {
            let heading = if self.show_tagged_only && query.is_empty() {
                "No tagged sounds yet".to_owned()
            } else if self.show_tagged_only {
                format!("No tagged sounds match \"{query}\"")
            } else {
                format!("No sounds match \"{query}\"")
            };

            ui.label(
                RichText::new(heading)
                    .size(20.0)
                    .strong()
                    .color(theme().text),
            );

            ui.add_space(6.0);

            ui.label(
                RichText::new(
                    if self.show_tagged_only && query.is_empty() {
                        "Click the heart beside a row to tag a sound."
                    } else {
                        "Try another part of the sound name."
                    }
                )
                .size(13.0)
                .color(theme().muted),
            );

            ui.add_space(16.0);

            if self.show_tagged_only && ui.button("Show all sounds").clicked() {
                self.show_tagged_only = false;
                self.mark_prefs_dirty();
            }

            if ui.button("Clear search").clicked() {
                self.search_query.clear();
                self.search_focus = true;
            }
        });
    }

    fn loading_window(&mut self, ctx: &egui::Context) {
        if !self.loading {
            return;
        }

        let total = self.load_total;
        let done = self.load_done;
        let loaded = done.saturating_sub(self.load_failed);
        let remaining = total.saturating_sub(done);
        let skipped = self.load_failed;
        let progress = if total > 0 {
            done as f32 / total as f32
        } else {
            0.0
        };

        egui::Window::new("Importing sounds")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, -10.0))
            .default_width(340.0)
            .min_width(340.0)
            .max_width(340.0)
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(theme().player_bg)
                    .inner_margin(egui::Margin::same(16.0))
                    .rounding(10.0)
                    .stroke(Stroke::new(1.0_f32, theme().border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(17.0));
                    ui.label(
                        RichText::new("Scanning folders and decoding sounds...")
                            .size(12.5)
                            .color(theme().text),
                    );
                });

                ui.add_space(12.0);
                ui.add(
                    egui::ProgressBar::new(progress)
                        .desired_width(ui.available_width())
                        .show_percentage(),
                );
                ui.add_space(12.0);

                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(loaded.to_string())
                                .size(25.0)
                                .strong()
                                .color(theme().accent),
                        );
                        ui.label(
                            RichText::new("loaded")
                                .size(11.0)
                                .color(theme().muted),
                        );
                    });

                    ui.add_space(28.0);

                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(remaining.to_string())
                                .size(25.0)
                                .strong()
                                .color(theme().text),
                        );
                        ui.label(
                            RichText::new("still to load")
                                .size(11.0)
                                .color(theme().muted),
                        );
                    });

                    if skipped > 0 {
                        ui.add_space(28.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(skipped.to_string())
                                    .size(25.0)
                                    .strong()
                                    .color(theme().error),
                            );
                            ui.label(
                                RichText::new("skipped")
                                    .size(11.0)
                                    .color(theme().muted),
                            );
                        });
                    }
                });

                ui.add_space(14.0);
                if ui
                    .add_sized(
                        [ui.available_width(), 30.0],
                        egui::Button::new("Cancel import"),
                    )
                    .clicked()
                {
                    self.cancel_loading();
                }
            });
    }
     // -- settings / help / about --------------------------------------------

    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_settings;
        let mut picked_light = self.light_mode;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(300.0)
            .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-18.0, 56.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Preferences")
                        .size(13.0)
                        .strong()
                        .color(theme().text),
                );
                ui.add_space(6.0);
                if ui
                    .checkbox(&mut self.group_by_folder, "Group sounds by folder")
                    .on_hover_text(
                        "Show a heading for each folder, in alphabetical order. \
                         Click a heading to fold or unfold it; folded folders stay \
                         folded the next time Sound Finder starts.",
                    )
                    .changed()
                {
                    self.mark_prefs_dirty();
                }
                if !self.collapsed.is_empty()
                    && ui
                        .small_button(format!(
                            "Unfold all ({} folded)",
                            self.collapsed.len()
                        ))
                        .clicked()
                {
                    self.unfold_all();
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Appearance")
                        .size(13.0)
                        .strong()
                        .color(theme().text),
                );
                ui.add_space(6.0);
                ui.radio_value(&mut picked_light, false, "Dark mode");
                ui.radio_value(&mut picked_light, true, "Light mode");

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(
                    RichText::new("SoundCraft")
                        .size(13.0)
                        .strong()
                        .color(theme().text),
                );
                ui.label(
                    RichText::new("Folder containing soundcraft-cli.exe")
                        .size(11.0)
                        .color(theme().muted),
                );
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut self.soundcraft_dir);
                    if ui.button("Browse...").clicked() {
                        if let Some(folder) = rfd::FileDialog::new()
                            .set_title("Choose the SoundCraft installation folder")
                            .pick_folder()
                        {
                            self.soundcraft_dir = folder.to_string_lossy().to_string();
                            self.mark_prefs_dirty();
                        }
                    }
                });
                let detected = soundcraft::find_cli(&self.soundcraft_dir);
                let hint = match detected {
                    Some(path) => format!("Found: {}", path.display()),
                    None => "Not found - browse to the installation folder".to_owned(),
                };
                ui.label(RichText::new(hint).size(10.5).color(theme().muted));
                if ui.button("Auto-detect").clicked() {
                    self.soundcraft_dir.clear();
                    self.mark_prefs_dirty();
                }

                ui.add_space(4.0);
                if ui
                    .checkbox(
                        &mut self.soundcraft_reference,
                        "Reference audio (do not copy files)",
                    )
                    .on_hover_text(
                        "SoundCraft normally copies every sound into the session folder. \
                         This keeps the session pointing at the original files instead.",
                    )
                    .changed()
                {
                    self.mark_prefs_dirty();
                }
                if ui
                    .checkbox(&mut self.soundcraft_open, "Open SoundCraft after export")
                    .changed()
                {
                    self.mark_prefs_dirty();
                }

                if !self.soundcraft_session.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Last session: {}", self.soundcraft_session))
                                .size(10.0)
                                .color(theme().dim),
                        );
                        if ui
                            .small_button("Forget")
                            .on_hover_text("Stop offering this session for exports")
                            .clicked()
                        {
                            self.soundcraft_session.clear();
                            self.mark_prefs_dirty();
                        }
                    });
                }
                if !self.soundcraft_status.is_empty() {
                    ui.label(
                        RichText::new(&self.soundcraft_status)
                            .size(10.5)
                            .color(theme().muted),
                    );
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Learn more")
                        .size(13.0)
                        .strong()
                        .color(theme().text),
                );
                ui.add_space(6.0);
                if ui.button("Help...").clicked() {
                    self.show_help = true;
                }
                if ui.button("About Sound Finder...").clicked() {
                    self.show_about = true;
                }
            });
        self.show_settings = open;

        if picked_light != self.light_mode {
            self.light_mode = picked_light;
            self.mark_prefs_dirty();
        }
    }

    fn help_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_help;
        egui::Window::new("Help")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(470.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(440.0)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("Everything Sound Finder can do")
                                .size(15.0)
                                .strong()
                                .color(theme().text),
                        );
                        ui.add_space(10.0);
                        for (title, description) in HELP_ITEMS {
                            ui.label(
                                RichText::new(*title)
                                    .size(12.5)
                                    .strong()
                                    .color(theme().text),
                            );
                            ui.label(
                                RichText::new(*description)
                                    .size(11.5)
                                    .color(theme().muted),
                            );
                            ui.add_space(8.0);
                        }
                    });
            });
        self.show_help = open;
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_about;
        egui::Window::new("About Sound Finder")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(400.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Sound Finder")
                            .font(FontId::new(30.0, title_family()))
                            .color(TITLE_COLOR),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("A dark and light themed sound browser")
                            .size(12.0)
                            .color(theme().muted),
                    );
                    ui.add_space(16.0);
                    ui.label(
                        RichText::new(
                            "Made by Marc Urlus using Vibecoding and Deepseek 4.1 Flash. Version V0.10.1 dec 2026",
                        )
                        .size(13.0)
                        .color(theme().text),
                    );
                });
            });
        self.show_about = open;
    }

    fn player_ui(&mut self, ui: &mut egui::Ui) {
        let Some(index) = self.selected else {
            ui.add_space(36.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Select a sound to view its waveform")
                        .size(15.0)
                        .color(theme().muted),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("The playhead moves while the sound is playing.")
                        .size(11.5)
                        .color(theme().dim),
                );
                ui.add_space(3.0);
                ui.label(
                    RichText::new("Click or drag on the waveform to jump around.")
                        .size(11.5)
                        .color(theme().dim),
                );
            });
            return;
        };

        if index >= self.library.len() {
            self.selected = None;
            return;
        }

        if !self.text_input_focus
            && ui.input(|input| input.key_pressed(egui::Key::Space))
        {
            if self.playing == Some(index) {
                self.stop_playback();
                self.set_status("Playback stopped with the spacebar.", false);
            } else {
                self.start_playback(index);
                self.set_status("Playback started with the spacebar.", false);
            }
        }

        let Some(entry) = self.library.get(index) else {
            return;
        };

        let name = entry.name.clone();
        let name_limit = ((ui.available_width() - 360.0) / 8.0).max(12.0) as usize;
        // Cut on a character boundary: a byte slice would panic on accents.
        let display_name = if name.chars().count() > name_limit {
            format!("{}...", name.chars().take(name_limit).collect::<String>())
        } else {
            name
        };

        let path = entry.path.clone();
        let details = entry.details_text();
        let duration = entry.duration_secs;
        let is_playing = self.playing == Some(index);
        let playhead = self.playhead;

        let mut replay = false;
        let mut stop = false;
        let mut deselect = false;
        let mut volume_changed = false;
        let mut drag_excerpt_now = false;

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(&display_name)
                        .size(16.0)
                        .strong()
                        .color(theme().text),
                );
                ui.label(
                    RichText::new(&details)
                        .size(11.5)
                        .color(theme().muted),
                );
            });

            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.playing.is_some(), egui::Button::new("Stop"))
                    .clicked()
                {
                    stop = true;
                }

                if ui
                    .button(if is_playing { "Restart" } else { "Play" })
                    .clicked()
                {
                    replay = true;
                }

                ui.add_space(10.0);
                ui.label(
                    RichText::new(format!(
                        "{} / {}",
                        format_time(playhead),
                        format_time(duration)
                    ))
                    .font(FontId::monospace(12.0))
                    .color(if is_playing { theme().accent } else { theme().muted }),
                );

                if ui
                    .button("Select range")
                    .on_hover_text("Click at In, drag to Out, then release")
                    .clicked()
                {
                    self.clear_range();
                    self.stop_playback();
                    self.range.selecting = true;
                    self.set_status(
                        "Selecting a range: click at In, drag to Out, then release.",
                        false,
                    );
                }

                if ui
                    .add_enabled(
                        self.range.active || self.range.selecting,
                        egui::Button::new("Clear range"),
                    )
                    .on_hover_text("Remove or cancel the range")
                    .clicked()
                {
                    self.stop_playback();
                    self.clear_range();
                    self.set_status("Range cleared.", false);
                }

                if self.range.active {
                    ui.label(
                        RichText::new(format!(
                            "In {} / Out {}",
                            format_time(self.range.range_start),
                            format_time(self.range.range_end)
                        ))
                        .font(FontId::monospace(10.5))
                        .color(theme().accent),
                    );
                }

                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.range.active,
                            egui::Button::new("In earlier")
                        )
                        .on_hover_text(
                            "Move the In point earlier, extending the selection"
                        )
                        .clicked()
                    {
                        self.move_range_in(-0.5);
                    }

                    if ui
                        .add_enabled(
                            self.range.active,
                            egui::Button::new("In later")
                        )
                        .on_hover_text(
                            "Move the In point later, retracting the selection"
                        )
                        .clicked()
                    {
                        self.move_range_in(0.5);
                    }
                });

                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.range.active,
                            egui::Button::new("Out earlier")
                        )
                        .on_hover_text(
                            "Move the Out point earlier, retracting the selection"
                        )
                        .clicked()
                    {
                        self.move_range_out(-0.5);
                    }

                    if ui
                        .add_enabled(
                            self.range.active,
                            egui::Button::new("Out later")
                        )
                        .on_hover_text(
                            "Move the Out point later, extending the selection"
                        )
                        .clicked()
                    {
                        self.move_range_out(0.5);
                    }
                });

                if ui
                    .add_enabled(
                        self.range.active,
                        egui::Button::new("Save selection..."),
                    )
                    .on_hover_text("Save the In/Out excerpt as a WAV file")
                    .clicked()
                {
                    self.export_selection();
                }

                // Grab-and-drag chip: the target receives the In/Out excerpt,
                // not the whole file. A plain button would not report drags,
                // so the chip is painted by hand.
                if self.range.active {
                    let (rect, chip) = ui.allocate_exact_size(
                        Vec2::new(104.0, 20.0),
                        Sense::click_and_drag(),
                    );
                    let chip = chip
                        .on_hover_cursor(egui::CursorIcon::Grab)
                        .on_hover_text(format!(
                            "Drag the selection {} to {} into another application.\n\
                             The dropped file is a WAV excerpt of the selection.",
                            format_time(self.range.range_start),
                            format_time(self.range.range_end)
                        ));
                    let fill = if chip.hovered() {
                        theme().selected_bg
                    } else {
                        theme().widget_bg
                    };
                    ui.painter().rect_filled(rect, 4.0, fill);
                    ui.painter().rect_stroke(
                        rect,
                        4.0,
                        Stroke::new(1.0_f32, theme().border),
                    );
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "Drag excerpt",
                        FontId::proportional(11.0),
                        theme().text,
                    );
                    if chip.drag_started() {
                        drag_excerpt_now = true;
                    }
                }

                if ui
                    .button("Deselect")
                    .on_hover_text(path.display().to_string())
                    .clicked()
                {
                    deselect = true;
                }

                ui.add_space(12.0);
                let volume_response = ui.add_sized(
                    Vec2::new(90.0, 18.0),
                    egui::Slider::new(&mut self.volume, 0.0..=1.0)
                        .show_value(false),
                );
                if volume_response.changed() {
                    volume_changed = true;
                }

                ui.label(
                    RichText::new(format!(
                        "{}%",
                        (self.volume * 100.0).round() as i32
                    ))
                    .font(FontId::monospace(11.5))
                    .color(theme().muted),
                );
                ui.label(
                    RichText::new("Volume")
                        .size(11.5)
                        .color(theme().muted),
                );
            });
        });

        if volume_changed {
            self.apply_volume();
            self.mark_prefs_dirty();
        }

        if replay {
            self.start_playback(index);
        }

        if stop {
            self.stop_playback();
        }

        if deselect {
            self.clear_selection();
            return;
        }

        if drag_excerpt_now {
            self.drag_excerpt();
        }

        ui.add_space(8.0);

        let entry = &self.library[index];
        let waveform = &entry.waveform;
        let height = (ui.available_height() - 2.0).max(70.0);
        let current_playhead = self.playhead;
        let current_is_playing = self.playing == Some(index);

        let was_range_active = self.range.active;
        let was_selecting = self.range.selecting;

        let seek_fraction =
            draw_waveform(
                ui,
                waveform,
                current_playhead,
                duration,
                current_is_playing,
                height,
                &mut self.range,
            );

        if self.range.active {
            let start = self.range.range_start;
            let end = self.range.range_end;

            if self.playhead < start || self.playhead > end {
                self.playhead = self.playhead.clamp(start, end);

                if self.playing == Some(index) {
                    self.seek_to(index, self.playhead);
                }
            }
        }

        if was_selecting && !self.range.selecting && !self.range.active {
            self.set_status(
                "Range not set; click and drag across the waveform first.",
                false,
            );
        }

        if !was_range_active && self.range.active {
            self.start_playback_at(index, self.range.range_start);
            self.set_status(
                &format!(
                    "Playing selection In {} / Out {}",
                    format_time(self.range.range_start),
                    format_time(self.range.range_end)
                ),
                false,
            );
        }

        if let Some(fraction) = seek_fraction {
            if !self.range.selecting {
                self.seek_to(index, fraction * duration);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// eframe
// ---------------------------------------------------------------------------

impl eframe::App for SoundFinderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let applied_light = LIGHT_MODE.load(Ordering::Relaxed);
        if applied_light != self.light_mode {
            LIGHT_MODE.store(self.light_mode, Ordering::Relaxed);
            configure_style(ctx, self.light_mode);
            apply_titlebar(_frame, !self.light_mode);
        } else if !self.titlebar_styled {
            apply_titlebar(_frame, !self.light_mode);
        }
        self.titlebar_styled = true;

        self.poll_loading();
        self.tick();
        self.refresh_rows();
        self.handle_navigation_keys(ctx);
        self.save_prefs_if_dirty();

        if !self.loading {
            let dropped: Vec<PathBuf> = ctx.input(|input| {
                input
                    .raw
                    .dropped_files
                    .iter()
                    .filter_map(|file| file.path.clone())
                    .collect()
            });

            if !dropped.is_empty() {
                let paths = collect_paths(dropped);

                if paths.is_empty() {
                    self.set_status("No supported audio files were dropped.", true);
                } else {
                    self.load_paths(paths);
                }
            }
        }

        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::none()
                    .fill(theme().toolbar_bg)
                    .inner_margin(egui::Margin::symmetric(16.0, 10.0)),
            )
            .show(ctx, |ui| {
                self.toolbar_ui(ui);
            });

        egui::TopBottomPanel::bottom("player")
            .exact_height(206.0)
            .frame(
                egui::Frame::none()
                    .fill(theme().player_bg)
                    .inner_margin(egui::Margin::symmetric(16.0, 12.0)),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui.painter().line_segment(
                    [
                        egui::pos2(rect.left(), rect.top()),
                        egui::pos2(rect.right(), rect.top()),
                    ],
                    Stroke::new(1.0_f32, theme().border),
                );
                self.player_ui(ui);
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme().bg)
                    .inner_margin(egui::Margin::symmetric(16.0, 0.0)),
            )
            .show(ctx, |ui| {
                self.table_ui(ui);
            });

        self.loading_window(ctx);
        self.settings_window(ctx);
        self.help_window(ctx);
        self.about_window(ctx);
        self.soundcraft_choice_window(ctx);
        self.favorites_window(ctx);

        // Last, because the drag runs its own modal message loop and only
        // returns once the user drops or cancels.
        if let Some(paths) = self.drag_request.take() {
            if let Err(err) = dragout::drag_files(&paths) {
                self.set_status(&format!("Could not start the drag: {err}"), true);
            }
            ctx.request_repaint();
        }

        if self.playing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if self.loading {
            ctx.request_repaint_after(Duration::from_millis(80));
        } else if self.prefs_repaint {
            // One immediate frame so the pending preference write runs now.
            self.prefs_repaint = false;
            ctx.request_repaint();
        }
    }
}
// ---------------------------------------------------------------------------
// Painting helpers
// ---------------------------------------------------------------------------

struct Columns {
    bitrate_x: f32,
    frequency_x: f32,
    link_x: f32,
}

impl Columns {
    fn new(width: f32) -> Self {
        let link_x = (width - LINK_WIDTH).max(0.0);
        let frequency_x = (link_x - FREQUENCY_WIDTH).max(0.0);
        let bitrate_x = (frequency_x - BITRATE_WIDTH).max(0.0);
        Self {
            bitrate_x,
            frequency_x,
            link_x,
        }
    }
}

fn gear_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Settings: appearance, Help and About");
    let p = theme();

    let background = if response.is_pointer_button_down_on() {
        p.widget_active_bg
    } else if response.hovered() {
        p.widget_hover_bg
    } else {
        Color32::TRANSPARENT
    };
    if background != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect.shrink(1.0), 6.0, background);
    }

    let center = rect.center();
    let painter = ui.painter();
    let color = GEAR_COLOR;
    let body_radius = 5.8;
    let tooth_inner = body_radius - 0.5;
    let tooth_outer = 8.6;
    for tooth in 0..8 {
        let angle = tooth as f32 * std::f32::consts::TAU / 8.0;
        let direction = Vec2::new(angle.cos(), angle.sin());
        painter.line_segment(
            [
                center + direction * tooth_inner,
                center + direction * tooth_outer,
            ],
            Stroke::new(2.6_f32, color),
        );
    }
    painter.circle_stroke(center, body_radius, Stroke::new(2.0_f32, color));
    painter.circle_filled(center, 2.2, color);

    response
}

fn search_button(ui: &mut egui::Ui, active: bool) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let response = response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Search sounds by name");
    let p = theme();

    let background = if active || response.is_pointer_button_down_on() {
        p.widget_active_bg
    } else if response.hovered() {
        p.widget_hover_bg
    } else {
        Color32::TRANSPARENT
    };
    if background != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect.shrink(1.0), 6.0, background);
    }

    let center = rect.center();
    let painter = ui.painter();
    let color = p.text;
    let glass_center = center + Vec2::new(-1.5, -1.5);
    painter.circle_stroke(glass_center, 5.2, Stroke::new(2.0_f32, color));
    painter.line_segment(
        [
            glass_center + Vec2::new(3.7, 3.7),
            center + Vec2::new(7.2, 7.2),
        ],
        Stroke::new(2.4_f32, color),
    );

    response
}

fn search_clear_button(ui: &mut egui::Ui, enabled: bool) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let response = if enabled {
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Clear the search and show all sounds")
    } else {
        response.on_hover_text("The search box is already empty")
    };
    let p = theme();

    if enabled {
        let background = if response.is_pointer_button_down_on() {
            p.widget_active_bg
        } else if response.hovered() {
            p.widget_hover_bg
        } else {
            Color32::TRANSPARENT
        };
        if background != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect.shrink(1.0), 6.0, background);
        }
    }

    let center = rect.center();
    let color = if enabled { p.text } else { p.dim };
    let d = 4.2;
    ui.painter().line_segment(
        [
            center + Vec2::new(-d, -d),
            center + Vec2::new(d, d),
        ],
        Stroke::new(2.0_f32, color),
    );
    ui.painter().line_segment(
        [
            center + Vec2::new(-d, d),
            center + Vec2::new(d, -d),
        ],
        Stroke::new(2.0_f32, color),
    );

    response
}

fn draw_header(ui: &mut egui::Ui, width: f32) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(width, HEADER_HEIGHT), Sense::hover());

    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, theme().header_bg);
    painter.line_segment(
        [
            egui::pos2(rect.left(), rect.bottom() - 0.5),
            egui::pos2(rect.right(), rect.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, theme().border),
    );

    let columns = Columns::new(rect.width());
    let font = FontId::proportional(11.0);

    painter.text(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        "NAME",
        font.clone(),
        theme().muted,
    );
    painter.text(
        egui::pos2(rect.left() + columns.bitrate_x, rect.center().y),
        Align2::LEFT_CENTER,
        "BIT RATE",
        font.clone(),
        theme().muted,
    );
    painter.text(
        egui::pos2(rect.left() + columns.frequency_x, rect.center().y),
        Align2::LEFT_CENTER,
        "FREQUENCY",
        font.clone(),
        theme().muted,
    );
    painter.text(
        egui::pos2(rect.left() + columns.link_x + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        "FILE",
        font,
        theme().muted,
    );

    ui.add_space(2.0);
}

/// Linear blend of two opaque colours, `amount` from 0 (all `from`) to 1.
fn mix(from: Color32, to: Color32, amount: f32) -> Color32 {
    let amount = amount.clamp(0.0, 1.0);
    let blend = |a: u8, b: u8| {
        (a as f32 + (b as f32 - a as f32) * amount).round() as u8
    };
    Color32::from_rgb(
        blend(from.r(), to.r()),
        blend(from.g(), to.g()),
        blend(from.b(), to.b()),
    )
}

/// Folder heading above a group of sounds.
fn draw_group_header(
    ui: &egui::Ui,
    rect: Rect,
    label: &str,
    count: usize,
    collapsed: bool,
    hovered: bool,
) {
    let p = theme();
    let painter = ui.painter();

    // A faint accent tint separates the heading from the rows without
    // shouting: the palette has no dedicated group colour.
    let mut band = mix(p.header_bg, p.accent, 0.10);
    if hovered {
        band = mix(band, p.text, 0.05);
    }
    painter.rect_filled(rect, 0.0, band);
    painter.rect_filled(
        Rect::from_min_size(rect.left_top(), Vec2::new(3.0, rect.height())),
        0.0,
        p.accent,
    );
    painter.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0_f32, p.border),
    );
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0_f32, p.border),
    );

    // Fold marker: points right when the folder is closed, down when it is open.
    let center = egui::pos2(rect.left() + 16.0, rect.center().y);
    let size = 4.0;
    let points = if collapsed {
        vec![
            egui::pos2(center.x - size * 0.55, center.y - size),
            egui::pos2(center.x - size * 0.55, center.y + size),
            egui::pos2(center.x + size * 0.75, center.y),
        ]
    } else {
        vec![
            egui::pos2(center.x - size, center.y - size * 0.55),
            egui::pos2(center.x + size, center.y - size * 0.55),
            egui::pos2(center.x, center.y + size * 0.75),
        ]
    };
    painter.add(egui::Shape::convex_polygon(points, p.muted, Stroke::NONE));

    painter.text(
        egui::pos2(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        p.text,
    );
    painter.text(
        egui::pos2(rect.right() - 16.0, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{count}"),
        FontId::proportional(11.0),
        p.dim,
    );
}

/// Draws the waveform and returns the requested playhead fraction when the
/// user clicks or drags on it.
fn draw_waveform(
    ui: &mut egui::Ui,
    waveform: &[f32],
    playhead: f32,
    duration: f32,
    is_playing: bool,
    height: f32,
    range: &mut RangeState,
) -> Option<f32> {
    let (response, painter) = ui.allocate_painter(
        Vec2::new(ui.available_width(), height),
        Sense::click_and_drag(),
    );
    let mut endpoint_dragged = false;
    let response = response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    let rect = response.rect;

    painter.rect_filled(rect, 6.0, theme().wave_bg);
    painter.rect_stroke(rect, 6.0, Stroke::new(1.0_f32, theme().border));

    let inner = rect.shrink2(Vec2::new(12.0, 10.0));
    if inner.width() <= 0.0 || inner.height() <= 0.0 {
        return None;
    }

    let hover_fraction = response
        .hover_pos()
        .map(|pos| ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0));

    // Zero line.
    painter.line_segment(
        [
            egui::pos2(inner.left(), inner.center().y),
            egui::pos2(inner.right(), inner.center().y),
        ],
        Stroke::new(1.0_f32, theme().wave_zero),
    );

    if waveform.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Waveform unavailable",
            FontId::proportional(12.0),
            theme().dim,
        );
        return None;
    }

    let peak = waveform
        .iter()
        .copied()
        .fold(0.0_f32, f32::max)
        .max(1.0e-6);
    let amplitude = inner.height() * 0.46;
    let count = waveform.len();
    let step = inner.width() / count as f32;
    let bar_stroke = (step * 0.9).max(1.0);
    let playhead_fraction = if duration > 0.0 {
        (playhead / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };

    if range.selecting {
        if response.is_pointer_button_down_on() {
            let fraction = response
                .interact_pointer_pos()
                .map(|pos| ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0));
            if let Some(fraction) = fraction {
                if !range.dragging {
                    range.drag_in = fraction;
                    range.drag_out = fraction;
                    range.dragging = true;
                } else {
                    range.drag_out = fraction;
                }
            }
        } else if range.dragging {
            let in_fraction = range.drag_in.min(range.drag_out);
            let out_fraction = range.drag_in.max(range.drag_out);
            if duration > 0.0 && out_fraction - in_fraction > 0.0005 {
                range.range_start = in_fraction * duration;
                range.range_end = out_fraction * duration;
                range.active = true;
            }
            range.dragging = false;
            range.selecting = false;
        }
    }

    if range.active && duration > 0.0
        && (response.clicked() || response.is_pointer_button_down_on()) {
        let fraction = response
            .interact_pointer_pos()
            .map(|pos| ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0));

        if let Some(fraction) = fraction {
            let in_fraction = (range.range_start / duration).clamp(0.0, 1.0);
            let out_fraction = (range.range_end / duration).clamp(0.0, 1.0);
            let in_distance = (fraction - in_fraction).abs() * inner.width();
            let out_distance = (fraction - out_fraction).abs() * inner.width();
            let hit_slop = 14.0;

            if in_distance <= hit_slop && in_distance <= out_distance {
                if range.range_end - range.range_start > 0.02 {
                    let max_start = range.range_end - 0.02;
                    range.range_start =
                        (fraction * duration).clamp(0.0, max_start);
                    endpoint_dragged = true;
                }
            } else if out_distance <= hit_slop {
                if range.range_end - range.range_start > 0.02 {
                    let min_end = range.range_start + 0.02;
                    range.range_end =
                        (fraction * duration).clamp(min_end, duration);
                    endpoint_dragged = true;
                }
            }
        }
    }

    let selection_in = if range.active && duration > 0.0 {
        (range.range_start / duration).clamp(0.0, 1.0)
    } else if range.dragging {
        range.drag_in.min(range.drag_out)
    } else {
        -1.0
    };
    let selection_out = if range.active && duration > 0.0 {
        (range.range_end / duration).clamp(0.0, 1.0)
    } else if range.dragging {
        range.drag_in.max(range.drag_out)
    } else {
        -1.0
    };
    let has_selection = selection_in >= 0.0 && selection_out >= 0.0;

    let wave_painter = painter.with_clip_rect(inner);
    for (index, value) in waveform.iter().enumerate() {
        let x = inner.left() + (index as f32 + 0.5) * step;
        let bar_height =
            ((value / peak).clamp(0.0, 1.0) * amplitude).max(1.0);
        let fraction = index as f32 / count as f32;
        let in_selection =
            has_selection && fraction >= selection_in && fraction <= selection_out;
        let color = if in_selection {
            theme().accent
        } else if playhead_fraction > 0.0 && fraction <= playhead_fraction {
            theme().wave_played
        } else {
            theme().wave
        };
        wave_painter.line_segment(
            [
                egui::pos2(x, inner.center().y - bar_height),
                egui::pos2(x, inner.center().y + bar_height),
            ],
            Stroke::new(bar_stroke, color),
        );
    }

    if has_selection {
        let x_in = inner.left() + selection_in.clamp(0.0, 1.0) * inner.width();
        let x_out = inner.left() + selection_out.clamp(0.0, 1.0) * inner.width();
        let selection_color = theme().accent;
        let bracket_y = inner.top() - 8.0;

        painter.line_segment(
            [
                egui::pos2(x_in, inner.top()),
                egui::pos2(x_in, inner.bottom()),
            ],
            Stroke::new(2.5_f32, selection_color),
        );
        painter.line_segment(
            [
                egui::pos2(x_out, inner.top()),
                egui::pos2(x_out, inner.bottom()),
            ],
            Stroke::new(2.5_f32, selection_color),
        );
        painter.line_segment(
            [
                egui::pos2(x_in, bracket_y),
                egui::pos2(x_out, bracket_y),
            ],
            Stroke::new(2.0_f32, selection_color),
        );
    }

    // Scrub hint: a faint line where a click would move the playhead.
    if !response.is_pointer_button_down_on() {
        if let Some(fraction) = hover_fraction {
            let hover_x = inner.left() + fraction * inner.width();
            painter.line_segment(
                [
                    egui::pos2(hover_x, inner.top()),
                    egui::pos2(hover_x, inner.bottom()),
                ],
                Stroke::new(1.0_f32, theme().scrub_hint),
            );
        }
    }

    // Playhead (four times the original size).
    let x = inner.left() + playhead_fraction * inner.width();
    let playhead_color = theme().playhead;
    painter.line_segment(
        [
            egui::pos2(x, inner.top() - 16.0),
            egui::pos2(x, inner.bottom() + 16.0),
        ],
        Stroke::new(14.0_f32, playhead_color),
    );
    if is_playing || response.is_pointer_button_down_on() {
        painter.circle_filled(egui::pos2(x, inner.top() - 20.0), 24.0, playhead_color);
    }

    if endpoint_dragged {
        None
    } else if response.is_pointer_button_down_on() || response.clicked() {
        response.interact_pointer_pos().map(|pos| {
            ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0)
        })
    } else {
        None
    }
}
// ---------------------------------------------------------------------------
// File discovery + decoding
// ---------------------------------------------------------------------------

fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        })
        .unwrap_or(false)
}

fn collect_audio_files(folder: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = WalkDir::new(folder)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
        .filter(|path| is_audio_file(path))
        .map(|path| fs::canonicalize(&path).unwrap_or_else(|_| path.to_path_buf()))
        .collect();
    paths.sort();
    paths
}

fn collect_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for path in paths {
        if path.is_dir() {
            out.extend(collect_audio_files(&path));
        } else if is_audio_file(&path) {
            // Canonicalisation happens once, in `load_paths`.
            out.push(path);
        }
    }
    out.sort();
    out
}

/// Opens the folder that contains `path` and selects the file in it.
fn open_containing_folder(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;

        // Explorer expects the comma to touch the quoted path: /select,"C:\dir\file.wav".
        // `raw_arg` keeps that exact form; `arg` would re-quote the whole switch.
        let target = plain_path(path);
        let _ = std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", target.display()))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
    }
}

/// File name alone, for status messages.
fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| plain_path(path).display().to_string())
}

/// Folder holding the WAV excerpts written when a selection is dragged out.
fn excerpts_folder() -> Option<PathBuf> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Some(
            PathBuf::from(appdata)
                .join("SoundFinder")
                .join("Excerpts"),
        );
    }
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join(".config")
            .join("soundfinder")
            .join("Excerpts")
    })
}

/// `00-01.2`: minutes, seconds and tenths, with a dash instead of the colon
/// that Windows forbids in file names.
fn stamp(seconds: f32) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    let whole = tenths / 10;
    format!("{:02}-{:02}.{}", whole / 60, whole % 60, tenths % 10)
}

/// Stable short key for a source path, used as a sub-folder so two sounds with
/// the same name never overwrite each other's excerpt.
fn source_key(path: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    library_key(path).hash(&mut hasher);
    format!("{:08x}", hasher.finish() & 0xFFFF_FFFF)
}

/// Where the excerpt of `[start, end]` from `entry` is written. Deterministic,
/// so dragging the same selection twice reuses one file instead of piling up
/// copies that a project might later point at.
fn excerpt_path(entry: &SoundEntry, start: f32, end: f32) -> Option<PathBuf> {
    let folder = excerpts_folder()?;
    let stem = Path::new(&entry.name)
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| entry.name.clone());
    let safe: String = stem
        .chars()
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            other => other,
        })
        .collect();
    let file = format!(
        "{} [{} - {}].wav",
        safe.trim(),
        stamp(start),
        stamp(end)
    );
    Some(folder.join(source_key(&entry.path)).join(file))
}

fn path_key(path: &Path) -> String {
    let mut canonical = fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_string();
    #[cfg(target_os = "windows")]
    {
        canonical = canonical.to_lowercase();
    }
    canonical
}

/// Key for a path already inside the library. Every library path went through
/// `prepare_paths`, so it is canonical: re-canonicalising it would cost a
/// syscall per row and per frame for an identical string.
fn library_key(path: &Path) -> String {
    let text = path.to_string_lossy().to_string();
    #[cfg(target_os = "windows")]
    {
        text.to_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        text
    }
}

/// Path without the `\\?\` verbatim prefix. `canonicalize` adds it, but
/// Explorer and most audio applications refuse to open such a path.
fn plain_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        if let Some(unc) = rest.strip_prefix(r"UNC\") {
            return PathBuf::from(format!(r"\\{unc}"));
        }
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

/// Location of the file that remembers the loaded sound paths between runs.
fn library_state_path() -> Option<PathBuf> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Some(
            PathBuf::from(appdata)
                .join("SoundFinder")
                .join("library.txt"),
        );
    }
    if let Some(home) = std::env::var_os("HOME") {
        return Some(
            PathBuf::from(home)
                .join(".config")
                .join("soundfinder")
                .join("library.txt"),
        );
    }
    None
}

/// Reads the paths saved by a previous run, skipping files that no longer
/// exist. Each path is canonicalised once and de-duplicated here, so the
/// caller never has to touch the filesystem again for the same entry.
fn load_saved_library() -> Vec<PathBuf> {
    let Some(path) = library_state_path() else {
        return Vec::new();
    };
    let Ok(contents) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let lines: Vec<PathBuf> = contents
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect();
    prepare_paths(lines)
}

/// Canonicalises, de-duplicates and drops files that no longer exist.
fn prepare_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for path in paths {
        if !is_audio_file(&path) {
            continue;
        }
        let key = path_key(&path);
        if !seen.insert(key) {
            continue;
        }
        if path.is_file() {
            out.push(path);
        }
    }
    out
}

/// Location of the file that remembers tagged sound keys between runs.
fn favorites_state_path() -> Option<PathBuf> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Some(
            PathBuf::from(appdata)
                .join("SoundFinder")
                .join("favorites.txt"),
        );
    }
    if let Some(home) = std::env::var_os("HOME") {
        return Some(
            PathBuf::from(home)
                .join(".config")
                .join("soundfinder")
                .join("favorites.txt"),
        );
    }
    None
}

/// Reads saved tag keys. The files are not re-checked until a row is shown.
fn load_saved_favorites() -> Vec<String> {
    let Some(path) = favorites_state_path() else {
        return Vec::new();
    };
    let Ok(contents) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    contents
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| line.to_string())
        .collect()
}

/// Location of the file remembering which folders are folded.
fn collapsed_state_path() -> Option<PathBuf> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Some(
            PathBuf::from(appdata)
                .join("SoundFinder")
                .join("collapsed.txt"),
        );
    }
    if let Some(home) = std::env::var_os("HOME") {
        return Some(
            PathBuf::from(home)
                .join(".config")
                .join("soundfinder")
                .join("collapsed.txt"),
        );
    }
    None
}

/// Reads the folded folder keys saved by a previous run.
fn load_collapsed_folders() -> std::collections::HashSet<String> {
    let Some(path) = collapsed_state_path() else {
        return std::collections::HashSet::new();
    };
    let Ok(contents) = fs::read_to_string(&path) else {
        return std::collections::HashSet::new();
    };
    contents
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| line.to_string())
        .collect()
}

fn decode_entry(path: &Path) -> Result<SoundEntry, String> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("sound")
        .to_owned();

    let file = File::open(path).map_err(|err| err.to_string())?;
    let decoder = Decoder::new(BufReader::new(file)).map_err(|err| err.to_string())?;

    let sample_rate = decoder.sample_rate();
    let channels = decoder.channels().max(1) as usize;

    let mut peaks: Vec<f32> = Vec::new();
    let mut block_peak = 0.0_f32;
    let mut frames_in_block = 0_u32;
    let mut channel_position = 0_usize;
    let mut total_frames = 0_u64;

    for sample in decoder {
        let value = (sample as f32 / 32768.0).abs();
        if value > block_peak {
            block_peak = value;
        }

        channel_position += 1;
        if channel_position >= channels {
            channel_position = 0;
            total_frames += 1;
            frames_in_block += 1;
            if frames_in_block >= 64 {
                peaks.push(block_peak);
                block_peak = 0.0;
                frames_in_block = 0;
            }
        }
    }
    if frames_in_block > 0 {
        peaks.push(block_peak);
    }

    let duration_secs = if sample_rate > 0 {
        total_frames as f32 / sample_rate as f32
    } else {
        0.0
    };

    let is_wav = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("wav"))
        .unwrap_or(false);

    let bitrate_kbps = if is_wav {
        wav_bitrate_kbps(path).unwrap_or_else(|| average_bitrate_kbps(path, duration_secs))
    } else {
        average_bitrate_kbps(path, duration_secs)
    };

    Ok(SoundEntry {
        name,
        path: path.to_path_buf(),
        sample_rate,
        channels: channels as u16,
        bitrate_kbps,
        duration_secs,
        waveform: downsample(&peaks, WAVEFORM_POINTS),
    })
}

/// Decodes `[start, end]` from `entry` and returns a complete 16-bit PCM WAV
/// file. Kept free of UI concerns so it can be tested directly.
fn encode_wav_excerpt(entry: &SoundEntry, start: f32, end: f32) -> Result<Vec<u8>, String> {
    let duration = entry.duration_secs.max(0.0);
    let start = start.clamp(0.0, duration);
    let end = end.clamp(0.0, duration);
    if end - start < 0.02 {
        return Err("the range is too short".to_owned());
    }

    let channels = entry.channels.max(1) as usize;
    let rate = entry.sample_rate.max(1);
    let target_samples = ((end - start) * rate as f32).round() as usize * channels;

    let file = File::open(&entry.path).map_err(|err| err.to_string())?;
    let source = Decoder::new(BufReader::new(file)).map_err(|err| err.to_string())?;
    let source = source.skip_duration(Duration::from_secs_f32(start));

    let mut samples = Vec::with_capacity(target_samples * 2);
    for sample in source.take(target_samples) {
        let raw = (sample as i32) & 0xFFFF;
        samples.push((raw & 0xFF) as u8);
        samples.push(((raw >> 8) & 0xFF) as u8);
    }

    let data_size = samples.len() as u32;
    let mut bytes = Vec::with_capacity(44 + samples.len());
    append_ascii(&mut bytes, "RIFF");
    append_u32_le(&mut bytes, 36 + data_size);
    append_ascii(&mut bytes, "WAVE");
    append_ascii(&mut bytes, "fmt ");
    append_u32_le(&mut bytes, 16);
    append_u16_le(&mut bytes, 1); // PCM
    append_u16_le(&mut bytes, entry.channels);
    append_u32_le(&mut bytes, rate);
    append_u32_le(&mut bytes, rate * entry.channels as u32 * 2);
    append_u16_le(&mut bytes, entry.channels.max(1) * 2);
    append_u16_le(&mut bytes, 16);
    append_ascii(&mut bytes, "data");
    append_u32_le(&mut bytes, data_size);
    bytes.extend_from_slice(&samples);
    Ok(bytes)
}

/// Writes the excerpt, falling back to a numbered name when the first choice is
/// locked by an application that still has it open (a DAW that imported it).
fn write_excerpt(output: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let stem = output
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| "excerpt".to_owned());

    let mut last = String::new();
    for attempt in 0..20 {
        let candidate = if attempt == 0 {
            output.to_path_buf()
        } else {
            output.with_file_name(format!("{stem} ({attempt}).wav"))
        };
        match fs::write(&candidate, bytes) {
            Ok(()) => return Ok(candidate),
            Err(err) => last = err.to_string(),
        }
    }
    Err(last)
}

fn downsample(peaks: &[f32], target: usize) -> Vec<f32> {
    if peaks.len() <= target {
        return peaks.to_vec();
    }

    let mut out = Vec::with_capacity(target);
    for index in 0..target {
        let start = index * peaks.len() / target;
        let end = ((index + 1) * peaks.len() / target).max(start + 1);
        let peak = peaks[start..end]
            .iter()
            .copied()
            .fold(0.0_f32, f32::max);
        out.push(peak);
    }
    out
}

fn average_bitrate_kbps(path: &Path, duration_secs: f32) -> u32 {
    if duration_secs <= 0.0 {
        return 0;
    }
    match fs::metadata(path) {
        Ok(metadata) => {
            let bits = metadata.len() as f64 * 8.0;
            (bits / duration_secs as f64 / 1000.0).round() as u32
        }
        Err(_) => 0,
    }
}

/// Reads the byte rate from a PCM WAV header so the bit rate is exact even
/// for very short files where the container overhead would skew the average.
fn wav_bitrate_kbps(path: &Path) -> Option<u32> {
    let mut file = File::open(path).ok()?;
    let mut riff = [0_u8; 12];
    file.read_exact(&mut riff).ok()?;
    if &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
        return None;
    }

    loop {
        let mut header = [0_u8; 8];
        file.read_exact(&mut header).ok()?;
        let id = &header[0..4];
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]])
            as usize;

        if id == b"fmt " {
            let mut format = vec![0_u8; size.min(64)];
            file.read_exact(&mut format).ok()?;
            if format.len() >= 12 {
                let byte_rate = u32::from_le_bytes([
                    format[8],
                    format[9],
                    format[10],
                    format[11],
                ]);
                if byte_rate == 0 {
                    return None;
                }
                return Some(byte_rate.saturating_mul(8) / 1000);
            }
            return None;
        }

        file.seek(SeekFrom::Current(
            size as i64 + (size & 1) as i64,
        ))
        .ok()?;
    }
}

// ---------------------------------------------------------------------------
// Formatting
// ---------------------------------------------------------------------------

fn format_time(seconds: f32) -> String {
    let seconds = seconds.max(0.0);
    let total_tenths = (seconds * 10.0).round() as u64;
    let tenths = total_tenths % 10;
    let total_seconds = total_tenths / 10;
    let secs = total_seconds % 60;
    let mins = (total_seconds / 60) % 60;
    let hours = total_seconds / 3600;

    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}.{tenths}")
    }
}

fn append_u16_le(bytes: &mut Vec<u8>, value: u16) {
    bytes.push((value & 0xFF) as u8);
    bytes.push((value >> 8) as u8);
}

fn append_u32_le(bytes: &mut Vec<u8>, value: u32) {
    bytes.push((value & 0xFF) as u8);
    bytes.push(((value >> 8) & 0xFF) as u8);
    bytes.push(((value >> 16) & 0xFF) as u8);
    bytes.push((value >> 24) as u8);
}

fn append_ascii(bytes: &mut Vec<u8>, text: &str) {
    for ch in text.bytes() {
        bytes.push(ch);
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
fn apply_titlebar(frame: &eframe::Frame, dark: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(window) = handle.as_raw() else {
        return;
    };

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: *mut core::ffi::c_void,
            attribute: u32,
            value: *const core::ffi::c_void,
            size: u32,
        ) -> i32;
    }

    let hwnd = window.hwnd.get() as *mut core::ffi::c_void;
    let enabled: i32 = if dark { 1 } else { 0 };
    let value = &enabled as *const i32 as *const core::ffi::c_void;
    let size = std::mem::size_of::<i32>() as u32;

    unsafe {
        // 20 works on Windows 10 20H1+ and Windows 11; 19 covers older Win10.
        if DwmSetWindowAttribute(hwnd, 20, value, size) != 0 {
            let _ = DwmSetWindowAttribute(hwnd, 19, value, size);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn apply_titlebar(_frame: &eframe::Frame, _dark: bool) {}

fn title_family() -> FontFamily {
    FontFamily::Name("Herkules".into())
}

fn configure_style(ctx: &egui::Context, light: bool) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Herkules".to_owned(),
        egui::FontData::from_static(include_bytes!("../assets/Herkules.ttf")),
    );
    fonts
        .families
        .insert(title_family(), vec!["Herkules".to_owned()]);
    ctx.set_fonts(fonts);

    ctx.set_visuals_of(egui::Theme::Dark, style_visuals(Palette::DARK, false));
    ctx.set_visuals_of(egui::Theme::Light, style_visuals(Palette::LIGHT, true));
    ctx.set_theme(if light {
        egui::Theme::Light
    } else {
        egui::Theme::Dark
    });

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 6.0);
    });
}

fn style_visuals(p: Palette, light: bool) -> egui::Visuals {
    let mut visuals = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.player_bg;
    visuals.extreme_bg_color = p.extreme_bg;
    visuals.faint_bg_color = p.header_bg;
    visuals.override_text_color = Some(p.text);
    visuals.hyperlink_color = p.accent;
    visuals.selection.bg_fill = p.selected_bg;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.noninteractive.bg_fill = p.header_bg;
    visuals.widgets.noninteractive.weak_bg_fill = p.header_bg;
    visuals.widgets.inactive.bg_fill = p.widget_bg;
    visuals.widgets.inactive.weak_bg_fill = p.widget_weak;
    visuals.widgets.hovered.bg_fill = p.widget_hover_bg;
    visuals.widgets.hovered.weak_bg_fill = p.widget_hover_weak;
    visuals.widgets.active.bg_fill = p.widget_active_bg;
    visuals.widgets.active.weak_bg_fill = p.widget_active_weak;
    visuals
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `--tagged` opens straight on the tagged sounds, handy when the library
    // is already loaded and that is all you want to work with.
    let open_tagged = args.iter().any(|arg| arg == "--tagged");
    let initial = collect_paths(
        args.iter()
            .filter(|arg| !arg.starts_with("--"))
            .map(PathBuf::from)
            .collect(),
    );

    let icon = eframe::icon_data::from_png_bytes(include_bytes!(
        "../assets/soundfinder_256.png"
    ))
    .unwrap_or_default();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Sound Finder v0.10.1")
            .with_app_id("SoundFinder")
            .with_icon(icon)
            .with_inner_size([1080.0, 760.0])
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Sound Finder v0.10.1",
        options,
        Box::new(move |cc| {
            configure_style(&cc.egui_ctx, false);
            let mut app = SoundFinderApp::new(initial);
            app.show_favorites = open_tagged;
            Ok(Box::new(app))
        }),
    )
}
               
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn entry(name: &str, path: &str) -> SoundEntry {
        SoundEntry {
            name: name.to_owned(),
            path: PathBuf::from(path),
            sample_rate: 48_000,
            channels: 2,
            bitrate_kbps: 1411,
            duration_secs: 10.0,
            waveform: Vec::new(),
        }
    }

    #[test]
    fn excerpt_stamps_avoid_colons() {
        assert_eq!(stamp(0.0), "00-00.0");
        assert_eq!(stamp(1.2), "00-01.2");
        assert_eq!(stamp(61.25), "01-01.3");
        assert_eq!(stamp(3725.4), "62-05.4");
        assert!(!stamp(125.9).contains(':'));
    }

    #[test]
    fn excerpt_path_is_stable_for_the_same_selection() {
        let sound = entry("05 Smooth Hector.wav", r"\\?\f:/sound/a/05 Smooth Hector.wav");
        let first = excerpt_path(&sound, 1.2, 3.4).expect("excerpt path");
        let again = excerpt_path(&sound, 1.2, 3.4).expect("excerpt path");
        assert_eq!(first, again, "the same selection must reuse one file");

        let name = first.file_name().unwrap().to_string_lossy().to_string();
        assert_eq!(name, "05 Smooth Hector [00-01.2 - 00-03.4].wav");
    }

    #[test]
    fn same_name_in_another_folder_does_not_collide() {
        let a = entry("hit.wav", r"\\?\f:/sound/a/hit.wav");
        let b = entry("hit.wav", r"\\?\f:/sound/b/hit.wav");
        let first = excerpt_path(&a, 1.0, 2.0).expect("excerpt path");
        let other = excerpt_path(&b, 1.0, 2.0).expect("excerpt path");
        assert_ne!(first, other, "two different sources must not share a file");
        assert_eq!(first.file_name(), other.file_name());
    }

    #[test]
    fn forbidden_characters_are_replaced() {
        // A colon cannot be used here: Rust reads it as a drive prefix, so the
        // stem would not be what the test means to check.
        let sound = entry("a|b*c?.wav", r"f:/x/a|b*c?.wav");
        let path = excerpt_path(&sound, 0.0, 1.0).expect("excerpt path");
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.starts_with("a_b_c_"), "got {name}");
        for bad in [':', '/', '\\', '?', '*', '"', '<', '>', '|'] {
            assert!(!name.contains(bad), "{name} still contains {bad}");
        }
    }

    fn headings(rows: &[TableRow]) -> Vec<(String, usize)> {
        rows.iter()
            .filter_map(|row| match row {
                TableRow::Group { label, count, .. } => Some((label.clone(), *count)),
                TableRow::Sound { .. } => None,
            })
            .collect()
    }

    fn sound_order(rows: &[TableRow]) -> Vec<usize> {
        rows.iter()
            .filter_map(|row| match row {
                TableRow::Sound { index } => Some(*index),
                TableRow::Group { .. } => None,
            })
            .collect()
    }

    #[test]
    fn sounds_are_grouped_under_their_folder() {
        let library = vec![
            entry("b.wav", "f:/lib/Wind/b.wav"),
            entry("a.wav", "f:/lib/Rain/a.wav"),
            entry("c.wav", "f:/lib/Wind/c.wav"),
        ];

        let rows = build_table_rows(&library, &[0, 1, 2], true, &HashSet::new());

        assert_eq!(
            headings(&rows),
            vec![("Rain".to_owned(), 1), ("Wind".to_owned(), 2)],
            "groups follow the folder name, alphabetically"
        );
        assert_eq!(
            sound_order(&rows),
            vec![1, 0, 2],
            "sounds stay under their folder and are sorted by name"
        );
    }

    #[test]
    fn folders_sharing_a_name_keep_their_parent() {
        let library = vec![
            entry("a.wav", "f:/lib/FX/Wind/a.wav"),
            entry("b.wav", "f:/lib/Ambience/Wind/b.wav"),
        ];

        let rows = build_table_rows(&library, &[0, 1], true, &HashSet::new());

        assert_eq!(
            headings(&rows),
            vec![
                ("Ambience / Wind".to_owned(), 1),
                ("FX / Wind".to_owned(), 1),
            ],
            "a shared folder name must not merge two different folders"
        );
    }

    #[test]
    fn groups_only_contain_the_visible_sounds() {
        let library = vec![
            entry("a.wav", "f:/lib/Wind/a.wav"),
            entry("b.wav", "f:/lib/Rain/b.wav"),
        ];

        let rows = build_table_rows(&library, &[1], true, &HashSet::new());

        assert_eq!(headings(&rows), vec![("Rain".to_owned(), 1)]);
        assert_eq!(sound_order(&rows), vec![1]);
    }

    #[test]
    fn folding_a_folder_hides_its_sounds_but_keeps_the_heading() {
        let library = vec![
            entry("a.wav", "f:/lib/Wind/a.wav"),
            entry("b.wav", "f:/lib/Rain/b.wav"),
        ];
        let mut folded = HashSet::new();
        folded.insert(library_key(Path::new("f:/lib/Wind")));

        let rows = build_table_rows(&library, &[0, 1], true, &folded);

        assert_eq!(
            headings(&rows),
            vec![("Rain".to_owned(), 1), ("Wind".to_owned(), 1)],
            "a folded folder keeps its heading and its count"
        );
        assert_eq!(
            sound_order(&rows),
            vec![1],
            "the folded folder's sounds must be hidden"
        );
        let wind = rows
            .iter()
            .find(|row| {
                matches!(row, TableRow::Group { label, .. } if label.as_str() == "Wind")
            })
            .expect("the Wind heading");
        assert!(matches!(
            wind,
            TableRow::Group {
                collapsed: true,
                ..
            }
        ));
    }

    #[test]
    fn grouping_can_be_switched_off() {
        let library = vec![
            entry("b.wav", "f:/lib/Wind/b.wav"),
            entry("a.wav", "f:/lib/Rain/a.wav"),
        ];

        let rows = build_table_rows(&library, &[0, 1], false, &HashSet::new());

        assert!(headings(&rows).is_empty(), "no folder headings without grouping");
        assert_eq!(
            sound_order(&rows),
            vec![0, 1],
            "the ungrouped list keeps the library order"
        );
    }

    #[test]
    fn keyboard_steps_stop_at_both_ends() {
        let order = [5, 9, 12];

        assert_eq!(step_index(&order, Some(9), 1), Some(12));
        assert_eq!(step_index(&order, Some(9), -1), Some(5));
        assert_eq!(step_index(&order, Some(12), 1), None, "no wrap at the end");
        assert_eq!(step_index(&order, Some(5), -1), None, "no wrap at the start");
        assert_eq!(step_index(&order, None, 1), Some(5), "Down starts at the top");
        assert_eq!(step_index(&order, None, -1), Some(12), "Up starts at the bottom");
        assert_eq!(step_index(&[], None, 1), None, "an empty table cannot move");
    }

    #[test]
    fn excerpt_write_falls_back_when_the_name_is_taken() {
        let folder = std::env::temp_dir().join("soundfinder_excerpt_write_test");
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("taken.wav")).expect("blocking folder");

        let written =
            write_excerpt(&folder.join("taken.wav"), b"RIFFdata").expect("fallback name");

        assert_eq!(
            written.file_name().unwrap().to_string_lossy(),
            "taken (1).wav",
            "a blocked name must not stop the drag"
        );
        assert_eq!(fs::read(&written).unwrap(), b"RIFFdata");
        let _ = fs::remove_dir_all(&folder);
    }
}
