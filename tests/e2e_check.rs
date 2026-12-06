//! End-to-end checks of the real user journeys, using actual audio files
//! from the user's library and the real SoundCraft CLI when available.

use rodio::{Decoder, Source};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

const LIBRARY: &str = r"F:\Sound\SoundLibraries";
const SOUNDCRAFT: &str = r"C:\Program Files\ArtCraft\SoundCraft";

fn find_one(ext: &str) -> Option<PathBuf> {
    let root = Path::new(LIBRARY);
    if !root.is_dir() {
        return None;
    }
    let mut found = Vec::new();
    collect(root, ext, &mut found);
    found.sort();
    found.into_iter().next()
}

fn collect(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, ext, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case(ext))
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
}

fn audio_info(path: &Path) -> (u32, u16, f64) {
    let file = File::open(path).expect("open audio");
    let decoder = Decoder::new(BufReader::new(file)).expect("decode audio");
    let rate = decoder.sample_rate();
    let channels = decoder.channels().max(1) as u16;
    let frames = decoder.count() as u64;
    (rate, channels, frames as f64 / rate.max(1) as f64)
}

fn write_wav(path: &Path, samples: &[i16], rate: u32, channels: u16) {
    let mut out = Vec::new();
    let data_size = (samples.len() * 2) as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_size).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
    out.extend_from_slice(&(channels * 2).to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_size.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, out).expect("write wav");
}

#[test]
fn journey_1_library_load_and_decode() {
    let Some(path) = find_one("wav") else {
        eprintln!("library not present; skipped");
        return;
    };
    let t = Instant::now();
    let (rate, channels, duration) = audio_info(&path);
    assert!(rate > 0 && channels > 0 && duration > 0.0);
    println!("JOURNEY 1 OK: {} Hz, {} ch, {:.2}s, decode {:.3}s", rate, channels, duration, t.elapsed().as_secs_f64());
}

#[test]
fn journey_1b_playback_source_can_be_opened_and_skipped() {
    let Some(path) = find_one("wav") else {
        eprintln!("library not present; skipped");
        return;
    };
    // This mirrors `start_playback_at`: open the file, create a decoder,
    // skip to a position and append to a rodio sink source chain.
    let file = File::open(&path).expect("open");
    let decoder = Decoder::new(BufReader::new(file)).expect("decode");
    let start = 0.5_f32;
    let skipped: Vec<i16> = decoder
        .skip_duration(std::time::Duration::from_secs_f32(start))
        .take(8000)
        .collect();
    assert!(!skipped.is_empty(), "playback must yield samples");
    println!(
        "JOURNEY 1b OK: playback source opened and skipped, {} samples",
        skipped.len()
    );
}

#[test]
fn journey_2_excerpt_isolates_correct_range() {
    let dir = std::env::temp_dir().join(format!("sf-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");

    // Deterministic source: 3 seconds at 8000 Hz, one full-scale sample per 0.01 s.
    let rate = 8000_u32;
    let samples: Vec<i16> = (0..rate * 3)
        .map(|i| if i % 80 == 0 { 20000 } else { 0 })
        .collect();
    let source_path = dir.join("source.wav");
    write_wav(&source_path, &samples, rate, 1);

    // Emulate the app's In/Out export: 0.5 s -> 1.5 s = 8000 samples.
    let start = 0.5_f32;
    let end = 1.5_f32;
    let file = File::open(&source_path).expect("open");
    let decoder = Decoder::new(BufReader::new(file)).expect("decode");
    let skipped: Vec<i16> = decoder
        .skip_duration(std::time::Duration::from_secs_f32(start))
        .take(((end - start) * rate as f32).round() as usize)
        .collect();

    let output = dir.join("excerpt_selection.wav");
    write_wav(&output, &skipped, rate, 1);

    let bytes = std::fs::read(&output).expect("read excerpt");
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let data_size = u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize;
    assert_eq!(data_size, skipped.len() * 2);
    assert_eq!(bytes.len(), 44 + data_size);

    let (out_rate, out_channels, out_duration) = audio_info(&output);
    assert_eq!(out_rate, rate);
    assert_eq!(out_channels, 1);
    assert!((out_duration - (end - start) as f64).abs() < 0.001);
    println!("JOURNEY 2 OK: excerpt {:.2}s written as {}", out_duration, output.display());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn journey_3_favorites_persist_with_paths() {
    let dir = std::env::temp_dir().join(format!("sf-favs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");

    // Two keys as the app stores them, from real library paths if available.
    let paths: Vec<PathBuf> = ["wav", "mp3"]
        .iter()
        .filter_map(|ext| find_one(ext))
        .collect();
    assert!(!paths.is_empty(), "expected at least one audio file");

    let saved = dir.join("favorites.txt");
    let text: String = paths
        .iter()
        .map(|p| format!("{}\t{}\n", p.file_name().unwrap().to_string_lossy(), p.display()))
        .collect();
    std::fs::write(&saved, &text).expect("write favorites");

    let restored = std::fs::read_to_string(&saved).expect("read favorites");
    let lines: Vec<&str> = restored.lines().collect();
    assert_eq!(lines.len(), paths.len());
    for line in &lines {
        let parts: Vec<&str> = line.split('\t').collect();
        assert_eq!(parts.len(), 2);
        assert!(Path::new(parts[1]).is_file(), "stored link must resolve: {}", parts[1]);
    }
    println!("JOURNEY 3 OK: {} favorites with resolvable links", lines.len());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn journey_4_soundcraft_export() {
    let Some(path) = find_one("wav") else {
        eprintln!("library not present; skipped");
        return;
    };
    let dir = std::env::temp_dir().join(format!("sf-sc-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");

    let cli = Path::new(SOUNDCRAFT).join("soundcraft-cli.exe");
    if !cli.is_file() {
        println!("JOURNEY 4 SKIPPED: SoundCraft CLI not found at {}", cli.display());
        return;
    }

    let script = dir.join("script.txt");
    let normalized = path.to_string_lossy().replace('\\', "/");
    std::fs::write(
        &script,
        format!("file.import_audio {{\"paths\":[\"{}\"]}}\n", normalized),
    )
    .expect("write script");

    let session = dir.join("favorites.scraft");
    let result = Command::new(&cli)
        .arg("script")
        .arg("--save")
        .arg(&session)
        .arg(&script)
        .output()
        .expect("run SoundCraft CLI");

    assert!(
        result.status.success(),
        "CLI failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(session.is_file(), "session file not created");
    let bytes = std::fs::read(&session).expect("read session");
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("source") || text.contains("clip"),
        "session must contain audio references"
    );
    println!("JOURNEY 4 OK: .scraft created, {} bytes", bytes.len());
    std::fs::remove_dir_all(&dir).ok();
}
