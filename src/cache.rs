//! Binary cache of decoded sound metadata.
//!
//! Decoding 6,850 files takes several minutes. Since only the paths were
//! persisted, every launch used to decode the whole library again. This cache
//! stores the samples' metadata and waveform so a restart is nearly instant.
//!
//! Format (all integers little-endian):
//!   "SFCACHE1" (8 bytes), version u32, count u32,
//!   then per entry: path_len u16, path bytes,
//!   sample_rate u32, channels u16, bitrate u32, duration f32,
//!   file_size u64, mtime_secs u64, wave_len u16, waveform u16[wave_len].
//!
//! Waveform samples are quantized to u16 (1/65535 precision) to keep the file
//! small. Any malformed or stale entry makes the whole cache be ignored.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const MAGIC: &[u8; 8] = b"SFCACHE1";
const VERSION: u32 = 1;
pub const MAX_WAVE_POINTS: usize = 4096;

#[derive(Debug, Clone, PartialEq)]
pub struct CachedEntry {
    pub path: PathBuf,
    pub sample_rate: u32,
    pub channels: u16,
    pub bitrate_kbps: u32,
    pub duration_secs: f32,
    pub waveform: Vec<f32>,
    file_size: u64,
    mtime_secs: u64,
}

impl CachedEntry {
    pub fn new(
        path: PathBuf,
        sample_rate: u32,
        channels: u16,
        bitrate_kbps: u32,
        duration_secs: f32,
        waveform: Vec<f32>,
    ) -> Self {
        let (file_size, mtime_secs) = file_stamp(&path);
        Self {
            path,
            sample_rate,
            channels,
            bitrate_kbps,
            duration_secs,
            waveform,
            file_size,
            mtime_secs,
        }
    }

    /// True when the file still matches what was decoded (size + mtime).
    pub fn matches_file(&self) -> bool {
        let (size, mtime) = file_stamp(&self.path);
        size == self.file_size && mtime == self.mtime_secs
    }

    pub fn key(&self) -> String {
        crate::path_key(&self.path)
    }
}

fn file_stamp(path: &Path) -> (u64, u64) {
    match fs::metadata(path) {
        Ok(meta) => {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (meta.len(), mtime)
        }
        Err(_) => (u64::MAX, u64::MAX),
    }
}

fn quantize(value: f32) -> u16 {
    (value.clamp(0.0, 1.0) * u16::MAX as f32).round() as u16
}

fn dequantize(value: u16) -> f32 {
    value as f32 / u16::MAX as f32
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn cache_path() -> Option<PathBuf> {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return Some(
            PathBuf::from(appdata)
                .join("SoundFinder")
                .join("decoded.cache"),
        );
    }
    if let Some(home) = std::env::var_os("HOME") {
        return Some(
            PathBuf::from(home)
                .join(".config")
                .join("soundfinder")
                .join("decoded.cache"),
        );
    }
    None
}

/// Serialises the entries to `path`. Returns the number of bytes written.
pub fn save_to(path: &Path, entries: &[CachedEntry]) -> Result<usize, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }

    let usable: Vec<&CachedEntry> = entries
        .iter()
        .filter(|entry| {
            entry.path.to_string_lossy().len() <= u16::MAX as usize
                && entry.waveform.len() <= MAX_WAVE_POINTS
        })
        .collect();

    let mut out = Vec::with_capacity(usable.len() * 2900);
    out.extend_from_slice(MAGIC);
    put_u32(&mut out, VERSION);
    put_u32(&mut out, usable.len() as u32);

    for entry in usable {
        let raw = entry.path.to_string_lossy();
        let bytes = raw.as_bytes();
        put_u16(&mut out, bytes.len() as u16);
        out.extend_from_slice(bytes);
        put_u32(&mut out, entry.sample_rate);
        put_u16(&mut out, entry.channels);
        put_u32(&mut out, entry.bitrate_kbps);
        put_f32(&mut out, entry.duration_secs);
        put_u64(&mut out, entry.file_size);
        put_u64(&mut out, entry.mtime_secs);
        put_u16(&mut out, entry.waveform.len() as u16);
        for &sample in &entry.waveform {
            put_u16(&mut out, quantize(sample));
        }
    }

    // Write to a temporary file then rename, so an interrupted write cannot
    // leave a half-written cache that would be trusted on the next launch.
    let temp = path.with_extension("cache.tmp");
    fs::write(&temp, &out).map_err(|err| err.to_string())?;
    fs::rename(&temp, &path).map_err(|err| err.to_string())?;
    Ok(out.len())
}

/// Serialises to the configured cache path.
pub fn save(entries: &[CachedEntry]) -> Result<usize, String> {
    let path = cache_path().ok_or_else(|| "no configuration folder available".to_owned())?;
    save_to(&path, entries)
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let slice = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn u16(&mut self) -> Option<u16> {
        let b = self.take(2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Option<u64> {
        let b = self.take(8)?;
        Some(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn f32(&mut self) -> Option<f32> {
        let b = self.take(4)?;
        Some(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

/// Loads the cache from `path`. Any problem returns an empty map; decoding
/// will redo the work, which is slow but safe.
pub fn load_from(path: &Path) -> HashMap<String, CachedEntry> {
    let Ok(mut file) = fs::File::open(path) else {
        return HashMap::new();
    };
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return HashMap::new();
    }

    let mut reader = Reader::new(&bytes);
    if reader.take(8) != Some(MAGIC.as_slice()) || reader.u32() != Some(VERSION) {
        return HashMap::new();
    }
    let Some(count) = reader.u32() else {
        return HashMap::new();
    };
    if count > 200_000 {
        return HashMap::new();
    }

    let mut map = HashMap::with_capacity(count as usize);
    for _ in 0..count {
        let Some(len) = reader.u16() else { break };
        if len == 0 {
            break;
        }
        let Some(raw) = reader.take(len as usize) else { break };
        let Ok(path_text) = std::str::from_utf8(raw) else { break };
        let Some(sample_rate) = reader.u32() else { break };
        let Some(channels) = reader.u16() else { break };
        let Some(bitrate_kbps) = reader.u32() else { break };
        let Some(duration_secs) = reader.f32() else { break };
        let Some(file_size) = reader.u64() else { break };
        let Some(mtime_secs) = reader.u64() else { break };
        let Some(wave_len) = reader.u16() else { break };
        if wave_len as usize > MAX_WAVE_POINTS {
            break;
        }
        let Some(raw_wave) = reader.take(wave_len as usize * 2) else { break };

        let waveform: Vec<f32> = raw_wave
            .chunks_exact(2)
            .map(|b| dequantize(u16::from_le_bytes([b[0], b[1]])))
            .collect();

        if !duration_secs.is_finite() || duration_secs < 0.0 {
            continue;
        }

        let entry = CachedEntry {
            path: PathBuf::from(path_text),
            sample_rate,
            channels,
            bitrate_kbps,
            duration_secs,
            waveform,
            file_size,
            mtime_secs,
        };
        map.insert(entry.key(), entry);
    }

    // The header count must match the number of complete entries.
    if map.len() != count as usize {
        return HashMap::new();
    }
    map
}

/// Loads from the configured cache path.
pub fn load() -> HashMap<String, CachedEntry> {
    match cache_path() {
        Some(path) => load_from(&path),
        None => HashMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantization_roundtrip() {
        for value in [0.0_f32, 0.5, 1.0, 0.12345, 0.9999] {
            let restored = dequantize(quantize(value));
            assert!((restored - value).abs() < 1.0 / u16::MAX as f32);
        }
    }

    #[test]
    fn reader_rejects_short_data() {
        let mut r = Reader::new(&[1, 2]);
        assert_eq!(r.u32(), None);
    }

    #[test]
    fn cache_file_roundtrip() {
        // Never touch the real configuration: tests use a temp directory.
        let dir = std::env::temp_dir().join(format!("soundfinder-test-{}", std::process::id()));
        let path = dir.join("decoded.cache");
        let entries = vec![CachedEntry {
            path: PathBuf::from("F:/test/sound.wav"),
            sample_rate: 44100,
            channels: 2,
            bitrate_kbps: 1411,
            duration_secs: 12.5,
            waveform: vec![0.0, 0.5, 1.0],
            file_size: 1234,
            mtime_secs: 42,
        }];
        save_to(&path, &entries).expect("save");
        let loaded = load_from(&path);
        let key = entries[0].key();
        let got = loaded.get(&key).expect("entry present");
        assert_eq!(got.sample_rate, 44100);
        assert_eq!(got.channels, 2);
        assert_eq!(got.bitrate_kbps, 1411);
        assert!((got.duration_secs - 12.5).abs() < 0.0001);
        assert_eq!(got.waveform.len(), 3);
        assert!((got.waveform[1] - 0.5).abs() < 0.001);

        let _ = fs::remove_dir_all(&dir);
    }
}
