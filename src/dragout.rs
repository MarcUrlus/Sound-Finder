//! Outgoing drag and drop of sound files to other applications.
//!
//! egui only supports files being dropped *onto* the window. To drag a sound
//! out to a DAW (Resolve/Fairlight, Reaper, Explorer...) the application has to
//! start an OLE drag itself: build a `CF_HDROP` data object holding the file
//! paths, provide an `IDropSource`, and call `DoDragDrop`.
//!
//! The data object is implemented here rather than obtained from
//! `SHCreateDataObject`: the shell's item-array object refuses to render
//! `CF_HDROP` for plain file paths (it answers `DV_E_FORMATETC`), while a
//! hand-built `DROPFILES` payload is accepted by every drop target that
//! understands file drops.
//!
//! `DoDragDrop` runs its own message loop and only returns once the user drops
//! or cancels, so the caller must invoke this at the very end of a frame.

use std::path::PathBuf;

/// Starts a drag of `paths`. Blocks until the drop completes.
#[cfg(windows)]
pub fn drag_files(paths: &[PathBuf]) -> Result<(), String> {
    imp::drag_files(paths)
}

/// Reads back the payload a drag of `paths` would offer, for testing.
#[cfg(all(windows, test))]
pub fn debug_data_object_paths(paths: &[PathBuf]) -> Result<Vec<String>, String> {
    imp::debug_data_object_paths(paths)
}

#[cfg(not(windows))]
pub fn drag_files(_paths: &[PathBuf]) -> Result<(), String> {
    Err("dragging files out is only implemented on Windows".to_owned())
}

#[cfg(windows)]
mod imp {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    use windows::core::{implement, Error, HRESULT};
    use windows::Win32::Foundation::{
        BOOL, DATA_S_SAMEFORMATETC, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP,
        DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC, E_NOTIMPL, GlobalFree, HGLOBAL, POINT,
    };
    use windows::Win32::System::Com::{
        IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA,
        DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::{
        DoDragDrop, IDropSource, IDropSource_Impl, CF_HDROP, DROPEFFECT,
        DROPEFFECT_COPY, OleInitialize,
    };
    use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::Shell::{SHCreateStdEnumFmtEtc, DROPFILES};

    /// The one format this data object offers.
    fn hdrop_format() -> FORMATETC {
        FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        }
    }

    /// Drops the `\\?\` verbatim prefix. Receivers such as Explorer or a DAW
    /// reject those paths, and the library stores every path that way.
    pub fn plain(path: &Path) -> PathBuf {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            if let Some(unc) = rest.strip_prefix(r"UNC\") {
                return PathBuf::from(format!(r"\\{unc}"));
            }
            return PathBuf::from(rest);
        }
        path.to_path_buf()
    }

    /// Absolute form of `path`, so the receiver can always resolve it.
    fn absolute(path: &Path) -> PathBuf {
        let path = plain(path);
        if path.is_absolute() {
            path
        } else {
            std::fs::canonicalize(&path).unwrap_or(path)
        }
    }

    /// Serialises `paths` into a `DROPFILES` block: a fixed header followed by
    /// a double-null-terminated list of wide strings.
    fn drop_payload(paths: &[PathBuf]) -> Vec<u8> {
        let mut text: Vec<u16> = Vec::new();
        for path in paths {
            text.extend(OsStr::new(path).encode_wide());
            text.push(0);
        }
        text.push(0); // an empty entry closes the list

        let header = DROPFILES {
            pFiles: std::mem::size_of::<DROPFILES>() as u32,
            pt: POINT { x: 0, y: 0 },
            fNC: BOOL(0),
            fWide: BOOL(1),
        };

        let header_size = std::mem::size_of::<DROPFILES>();
        let text_size = std::mem::size_of_val(text.as_slice());
        let mut bytes = vec![0u8; header_size + text_size];
        unsafe {
            std::ptr::write_unaligned(bytes.as_mut_ptr() as *mut DROPFILES, header);
            std::ptr::copy_nonoverlapping(
                text.as_ptr() as *const u8,
                bytes.as_mut_ptr().add(header_size),
                text_size,
            );
        }
        bytes
    }

    /// Copies `bytes` into a new movable global block. The caller owns it.
    fn global_copy(bytes: &[u8]) -> Result<HGLOBAL, String> {
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|err| err.to_string())?;
            let target = GlobalLock(handle);
            if target.is_null() {
                let _ = GlobalFree(handle);
                return Err("could not lock the drag buffer".to_owned());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target as *mut u8, bytes.len());
            // Unlocking a movable block only decrements the lock count; the
            // NO_ERROR case surfaces as an error value and is harmless.
            let _ = GlobalUnlock(handle);
            Ok(handle)
        }
    }

    /// Offers file paths as `CF_HDROP`. Each `GetData` call hands the receiver
    /// its own copy of the buffer, as the protocol requires.
    #[implement(IDataObject)]
    struct FileDrop {
        payload: Vec<u8>,
    }

    impl IDataObject_Impl for FileDrop_Impl {
        fn GetData(&self, format: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
            if format.is_null() {
                return Err(Error::from_hresult(DV_E_FORMATETC));
            }
            let requested = unsafe { *format };
            if requested.cfFormat != CF_HDROP.0
                || requested.tymed & TYMED_HGLOBAL.0 as u32 == 0
            {
                return Err(Error::from_hresult(DV_E_FORMATETC));
            }
            let handle = global_copy(&self.payload).map_err(|_| Error::from_hresult(E_NOTIMPL))?;
            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: handle },
                pUnkForRelease: std::mem::ManuallyDrop::new(None),
            })
        }

        fn GetDataHere(
            &self,
            _format: *const FORMATETC,
            _medium: *mut STGMEDIUM,
        ) -> windows::core::Result<()> {
            Err(Error::from_hresult(E_NOTIMPL))
        }

        fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
            if format.is_null() {
                return DV_E_FORMATETC;
            }
            let requested = unsafe { *format };
            if requested.cfFormat == CF_HDROP.0
                && requested.tymed & TYMED_HGLOBAL.0 as u32 != 0
            {
                HRESULT(0)
            } else {
                DV_E_FORMATETC
            }
        }

        fn GetCanonicalFormatEtc(
            &self,
            _format_in: *const FORMATETC,
            format_out: *mut FORMATETC,
        ) -> HRESULT {
            if !format_out.is_null() {
                unsafe {
                    (*format_out).ptd = std::ptr::null_mut();
                }
            }
            DATA_S_SAMEFORMATETC
        }

        fn SetData(
            &self,
            _format: *const FORMATETC,
            _medium: *const STGMEDIUM,
            _release: BOOL,
        ) -> windows::core::Result<()> {
            Err(Error::from_hresult(E_NOTIMPL))
        }

        fn EnumFormatEtc(&self, direction: u32) -> windows::core::Result<IEnumFORMATETC> {
            // DATADIR_GET == 1: the only direction a drag source must support.
            if direction != 1 {
                return Err(Error::from_hresult(E_NOTIMPL));
            }
            unsafe { SHCreateStdEnumFmtEtc(&[hdrop_format()]) }
        }

        fn DAdvise(
            &self,
            _format: *const FORMATETC,
            _flags: u32,
            _sink: Option<&IAdviseSink>,
        ) -> windows::core::Result<u32> {
            // OLE_E_ADVISENOTSUPPORTED
            Err(Error::from_hresult(HRESULT(0x8004_0003u32 as i32)))
        }

        fn DUnadvise(&self, _connection: u32) -> windows::core::Result<()> {
            Err(Error::from_hresult(HRESULT(0x8004_0003u32 as i32)))
        }

        fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
            Err(Error::from_hresult(HRESULT(0x8004_0003u32 as i32)))
        }
    }

    /// Minimal drop source: the default cursor, and the drag ends when the left
    /// button is released (or Escape cancels).
    #[implement(IDropSource)]
    struct FileDropSource;

    impl IDropSource_Impl for FileDropSource_Impl {
        fn QueryContinueDrag(
            &self,
            escape_pressed: BOOL,
            key_state: MODIFIERKEYS_FLAGS,
        ) -> HRESULT {
            if escape_pressed.as_bool() {
                DRAGDROP_S_CANCEL
            } else if !key_state.contains(MK_LBUTTON) {
                DRAGDROP_S_DROP
            } else {
                HRESULT(0) // S_OK: keep dragging
            }
        }

        fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
            DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    fn data_object(paths: &[PathBuf]) -> Result<IDataObject, String> {
        if paths.is_empty() {
            return Err("nothing to drag".to_owned());
        }
        let resolved: Vec<PathBuf> = paths.iter().map(|path| absolute(path)).collect();
        let object: IDataObject = FileDrop {
            payload: drop_payload(&resolved),
        }
        .into();
        Ok(object)
    }

    #[cfg(test)]
    pub fn debug_data_object(paths: &[PathBuf]) -> Result<IDataObject, String> {
        data_object(paths)
    }

    pub fn drag_files(paths: &[PathBuf]) -> Result<(), String> {
        unsafe {
            // DoDragDrop needs OLE on the calling thread. Repeating the call is
            // harmless: it returns S_FALSE when already initialised.
            let init = OleInitialize(None);
            if init.is_err() {
                return Err(format!("OLE could not start on this thread: {init:?}"));
            }

            let data = data_object(paths)?;
            let source: IDropSource = FileDropSource.into();
            let mut effect = DROPEFFECT(0);
            // Copy only: a sound library must never be moved or deleted by a
            // drop target that decided the drag was a move.
            let hr = DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect);
            // DRAGDROP_S_DROP and DRAGDROP_S_CANCEL are success codes.
            if hr.is_err() {
                return Err(format!("drag failed: {hr:?}"));
            }
        }
        Ok(())
    }

    /// Pulls the `CF_HDROP` list back out of a freshly built data object, so the
    /// payload can be checked without performing an actual drag.
    #[cfg(test)]
    pub fn debug_data_object_paths(paths: &[PathBuf]) -> Result<Vec<String>, String> {
        use windows::Win32::System::Ole::ReleaseStgMedium;
        use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

        unsafe {
            let _ = OleInitialize(None);
            let data = data_object(paths)?;

            let format = hdrop_format();
            let mut medium = data
                .GetData(&format)
                .map_err(|err| format!("GetData(CF_HDROP) failed: {err}"))?;

            let handle = HDROP(medium.u.hGlobal.0);
            let mut out = Vec::new();
            let count = DragQueryFileW(handle, 0xFFFF_FFFF, None);
            for index in 0..count {
                let mut buffer = vec![0u16; 1024];
                let written = DragQueryFileW(handle, index, Some(&mut buffer));
                if written > 0 {
                    out.push(String::from_utf16_lossy(&buffer[..written as usize]));
                }
            }
            ReleaseStgMedium(&mut medium);
            Ok(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_drag_is_rejected() {
        assert!(drag_files(&[]).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn data_object_exposes_file_paths() {
        let media = std::path::Path::new(r"C:\Windows\Media");
        let first = media.join("ding.wav");
        let second = media.join("chimes.wav");
        if !first.is_file() || !second.is_file() {
            eprintln!("sample sounds missing; skipped");
            return;
        }
        let paths = vec![first.clone(), second.clone()];
        let listed = match debug_data_object_paths(&paths) {
            Ok(listed) => listed,
            Err(err) => panic!("data object failed: {err}"),
        };
        assert_eq!(listed.len(), 2, "both files must be in the payload");
        assert!(listed[0].ends_with("ding.wav"), "got {:?}", listed);
        assert!(listed[1].ends_with("chimes.wav"), "got {:?}", listed);
        assert!(
            listed.iter().all(|path| !path.starts_with(r"\\?\")),
            "the verbatim prefix must not reach the receiver: {listed:?}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn canonical_paths_arrive_openable() {
        // The library stores paths produced by `fs::canonicalize`, which adds a
        // `\\?\` prefix. A receiver must get a path it can actually open.
        let media = std::path::Path::new(r"C:\Windows\Media");
        let Ok(canonical) = std::fs::canonicalize(media.join("ding.wav")) else {
            eprintln!("sample sound missing; skipped");
            return;
        };
        assert!(
            canonical.to_string_lossy().starts_with(r"\\?\"),
            "precondition: canonicalize adds the verbatim prefix, got {}",
            canonical.display()
        );

        let listed = debug_data_object_paths(&[canonical]).expect("data object");
        assert_eq!(listed.len(), 1);
        let received = std::path::PathBuf::from(&listed[0]);
        assert!(
            received.is_file(),
            "the receiver must be able to open {received:?}"
        );
        assert!(!listed[0].starts_with(r"\\?\"));
    }

    #[cfg(windows)]
    #[test]
    fn data_object_answers_like_a_drop_target() {
        use windows::Win32::System::Com::{
            IDataObject, DATADIR_GET, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL, TYMED_ISTREAM,
        };
        use windows::Win32::System::Ole::{ReleaseStgMedium, CF_HDROP};

        let media = std::path::Path::new(r"C:\Windows\Media");
        let path = media.join("ding.wav");
        if !path.is_file() {
            eprintln!("sample sound missing; skipped");
            return;
        }

        let data: IDataObject = imp::debug_data_object(&[path]).expect("data object");
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };

        unsafe {
            // 1. The target asks whether the format is available at all.
            assert!(
                data.QueryGetData(&format).is_ok(),
                "a target must see CF_HDROP as available"
            );

            // 2. Some targets enumerate the offered formats first.
            let enumerator = data
                .EnumFormatEtc(DATADIR_GET.0 as u32)
                .expect("enumeration must be supported for DATADIR_GET");
            let mut offered = [FORMATETC::default(); 4];
            let mut fetched = 0u32;
            enumerator
                .Next(&mut offered, Some(&mut fetched))
                .ok()
                .expect("enumeration must return the formats");
            assert_eq!(fetched, 1, "exactly one format is offered");
            assert_eq!(offered[0].cfFormat, CF_HDROP.0);

            // 3. A format we do not offer must be refused, not silently served.
            let wrong = FORMATETC {
                cfFormat: CF_HDROP.0,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_ISTREAM.0 as u32,
            };
            assert!(
                data.GetData(&wrong).is_err(),
                "an unsupported storage medium must be refused"
            );

            // 4. The real request: hand over the file list.
            let mut medium = data.GetData(&format).expect("CF_HDROP must be served");
            assert_eq!(medium.tymed, TYMED_HGLOBAL.0 as u32);
            ReleaseStgMedium(&mut medium);
        }
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_prefixes_are_stripped() {
        use imp::plain;
        assert_eq!(
            plain(std::path::Path::new(r"\\?\F:\Sound\a.wav")),
            std::path::PathBuf::from(r"F:\Sound\a.wav")
        );
        assert_eq!(
            plain(std::path::Path::new(r"\\?\UNC\server\share\a.wav")),
            std::path::PathBuf::from(r"\\server\share\a.wav")
        );
        // A normal path is returned untouched.
        assert_eq!(
            plain(std::path::Path::new(r"F:\Sound\a.wav")),
            std::path::PathBuf::from(r"F:\Sound\a.wav")
        );
    }
}
