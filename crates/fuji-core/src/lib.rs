//! Trygt lag over libfuji (C): koble til X-T1 over WiFi, liste bilder,
//! hente thumbnails og laste ned filer.
//!
//! Alle kall mot C er blokkerende og må skje på én tråd per `Camera`.
//! Avbrudd gjøres med [`Camera::cancel`], som libfuji sjekker i
//! nedlastings- og oppsettsløkkene via shim-hookene.

use std::ffi::{c_int, CStr, CString};
use std::path::Path;
use std::ptr;

use fuji_sys as sys;

pub mod ar;
pub mod hash;
pub mod katalog;
pub mod preview;
pub mod rrdata;
pub mod slett;
pub mod sidecar;
pub mod sync;
pub use ar::{year_from_file, year_from_mtime, year_from_ptp_date, year_from_unix};
pub use hash::sha256_fil;
pub use preview::{
    generer_previews_prosjekt, les_sidecar_meta, list_prosjekt_bilder, mark_uploaded_file,
    preview_bytes, LokalBilde, PreviewFremdrift,
};
pub use rrdata::{les_rrdata, rrdata_path, skriv_rrdata};
pub use sidecar::{oppdater_sidecar, sidecar_path, unescape_xml, BildeMeta};
pub use sync::{
    classify, flytt_staging_til_prosjekt, list_local_projects, load_state, push_all_pending,
    push_pending_project, push_single_file, refresh_server_tree, run_camera_sync, run_files_import,
    run_folder_import, today_date, AppState, ProjectInfo, ServerTree, ServerTreeEntry, SyncConfig,
    SyncEvent, UploadedFile,
};

/// Sett avbruddsflagget — avbryter pågående synk/oppsett/nedlasting.
pub fn cancel_sync() {
    unsafe { sys::shim_set_cancel(1) }
}

/// Nullstill avbruddsflagget (kjøres ved oppstart av ny synk).
pub fn reset_cancel() {
    unsafe { sys::shim_set_cancel(0) }
}

#[derive(Debug)]
pub enum Error {
    /// C-siden returnerte ikke-null (ptp/libfuji-returkode)
    Ptp(i32),
    /// Kameraet svarte med en PTP-feilkode (sjekket return-kode)
    PtpCheck(u32),
    Io(std::io::Error),
    /// Tom/ugyldig respons der vi forventet data
    InvalidResponse(&'static str),
    /// Ugyldig/ikke-serderbart innhold (f.eks. .rrdata-JSON)
    Json(String),
    /// Avbrutt
    Cancelled,
    /// Feil fra HTTP-klienten (bilde-inject-push)
    Http(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Ptp(rc) => write!(f, "PTP-feil (returkode {rc})"),
            Error::PtpCheck(code) => write!(f, "Kameraet svarte med PTP-feilkode {code:#x}"),
            Error::Io(e) => write!(f, "I/O-feil: {e}"),
            Error::InvalidResponse(m) => write!(f, "Ugyldig respons: {m}"),
            Error::Cancelled => write!(f, "Avbrutt"),
            Error::Http(m) => write!(f, "HTTP-feil: {m}"),
            Error::Json(m) => write!(f, "JSON-feil: {m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

fn rc(res: i32) -> Result<(), Error> {
    if res == 0 {
        Ok(())
    } else if res == sys::PTP_CHECK_CODE {
        // Returkoden ligger i runtime — leses av kalleren ved behov
        Err(Error::Ptp(sys::PTP_CHECK_CODE))
    } else {
        Err(Error::Ptp(res))
    }
}

#[derive(Debug, Clone)]
pub struct FileInfo {
    pub handle: u32,
    pub filename: String,
    /// stor filstørrelse i bytes (PTP compressed_size)
    pub size: u64,
    /// PTP-objektformat (0x3801 = EXIF/JPEG, 0xb002 = Fuji RAW o.l.)
    pub object_format: u16,
    pub date_created: String,
    pub date_modified: String,
}

impl FileInfo {
    /// PTP-objektformat 0x3001 = Association (mappe)
    pub fn is_directory(&self) -> bool {
        self.object_format == 0x3001
    }
    pub fn is_raw(&self) -> bool {
        self.filename.to_ascii_uppercase().ends_with(".RAF")
    }
    pub fn is_jpeg(&self) -> bool {
        let n = self.filename.to_ascii_uppercase();
        n.ends_with(".JPG") || n.ends_with(".JPEG")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraState {
    /// Kameraet har en kø med valgte bilder (objekt 1 byttes ut etter hver nedlasting)
    MultipleTransfer,
    /// Hele kortet er tilgjengelig for browsing
    FullAccess,
    Other(i32),
}

impl From<i32> for CameraState {
    fn from(v: i32) -> Self {
        match v {
            sys::FUJI_MULTIPLE_TRANSFER => CameraState::MultipleTransfer,
            sys::FUJI_FULL_ACCESS => CameraState::FullAccess,
            other => CameraState::Other(other),
        }
    }
}

/// Tilkobling til et kamera på `192.168.0.1` (kameraets WiFi-AP).
pub struct Camera {
    r: *mut sys::PtpRuntime,
}

// PtpRuntime er kun berørt via én &mut Camera om gangen (libfuji har en
// intern mutex, men vi serialiserer uansett på vår side).
unsafe impl Send for Camera {}

impl Camera {
    /// Koble til og konfigurer bildegalleriet («WIRELESS TRANSFER»-modus).
    ///
    /// OBS: kameraet viser klientnavnet sitt på skjermen — brukeren må
    /// trykke OK på kameraet mens dette kaller blokkerer.
    pub fn connect(ip: &str, client_name: &str) -> Result<Self, Error> {
        unsafe {
            // fuji_ptp_new = ptp_new + fuji_reset_ptp (allokerer priv)
            let r = sys::fuji_ptp_new(sys::PTP_IP_USB);
            if r.is_null() {
                return Err(Error::InvalidResponse("ptp_new ga null"));
            }
            sys::shim_priv_set_transport(r, sys::FUJI_FEATURE_WIRELESS_COMM);
            let ip_c = CString::new(ip).map_err(|_| Error::InvalidResponse("ugyldig ip"))?;
            sys::shim_priv_set_ip(r, ip_c.as_ptr());

            if let Err(e) = rc(sys::ptpip_connect(
                r,
                ip_c.as_ptr(),
                sys::FUJI_CMD_IP_PORT,
                0,
            )) {
                return Err(e);
            }

            let name_c =
                CString::new(client_name).map_err(|_| Error::InvalidResponse("ugyldig navn"))?;
            if let Err(e) = rc(sys::fuji_setup(r, name_c.as_ptr())) {
                return Err(e);
            }
            Ok(Camera { r })
        }
    }

    /// Vent på at kameraet kobler til via PC AutoSave (SSDP på hjemmenettet).
    ///
    /// Kameraet må være konfigurert for samme nettverk som Mac-en
    /// (meny: PC AUTO SAVE SETTING), og brukeren velger «PC AUTO SAVE»
    /// på kameraet. Blokkerer til kameraet dukker opp; avbryt med
    /// [`Camera::cancel`] fra en annen tråd.
    pub fn wait_autosave(
        client_name: &str,
        on_event: &dyn Fn(crate::sync::SyncEvent),
    ) -> Result<Self, Error> {
        unsafe {
            let r = sys::fuji_ptp_new(sys::PTP_IP_USB);
            if r.is_null() {
                return Err(Error::InvalidResponse("ptp_new ga null"));
            }

            let name_c =
                CString::new(client_name).map_err(|_| Error::InvalidResponse("ugyldig navn"))?;

            // Første gjennomløp er ofte REGISTER (parkobling); selve
            // overføringen starter når kameraet sender CONNECT-datagrammet
            // (51541) etter at brukeren har bekreftet på kameraet.
            let info = loop {
                let mut info: sys::DiscoverInfo = std::mem::zeroed();
                let drc = sys::fuji_discover_thread(r, &mut info, name_c.as_ptr());
                match drc {
                    sys::FUJI_D_GO_PTP => break info,
                    sys::FUJI_D_REGISTERED => {
                        // Parkobling ferdig — kameraet venter nå på at
                        // brukeren starter overføringen på kameraskjermen.
                        on_event(crate::sync::SyncEvent::Registered);
                        continue;
                    }
                    sys::FUJI_D_CANCELED => return Err(Error::Cancelled),
                    other => return Err(Error::Ptp(other)),
                }
            };
            let ip = info.camera_ip_str();
            let ip_c =
                CString::new(ip.clone()).map_err(|_| Error::InvalidResponse("ugyldig ip"))?;
            sys::shim_priv_set_ip(r, ip_c.as_ptr());
            let port = if info.camera_port > 0 {
                info.camera_port
            } else {
                sys::FUJI_CMD_IP_PORT
            };

            // Porten kommer fra kameraets DSCPORT i IMPORT-forespørselen;
            // serveren kan trenge et øyeblikk, så prøv igjen ved timeout.
            let mut connect_err = None;
            for attempt in 0..5 {
                if attempt > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                }
                match rc(sys::ptpip_connect(r, ip_c.as_ptr(), port, 0)) {
                    Ok(()) => {
                        connect_err = None;
                        break;
                    }
                    Err(Error::Ptp(-5)) | Err(Error::Ptp(-1)) => {
                        connect_err = Some(Error::Ptp(-1));
                    }
                    Err(e) => return Err(e),
                }
            }
            if let Some(e) = connect_err {
                return Err(e);
            }
            if let Err(e) = rc(sys::fuji_setup(r, name_c.as_ptr())) {
                return Err(e);
            }
            Ok(Camera { r })
        }
    }

    /// Kameranavn rapportert under handshaken («X-T1-XXXX» o.l.)
    pub fn camera_name(&self) -> String {
        unsafe {
            let p = sys::shim_last_cam_name();
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }

    pub fn camera_state(&self) -> CameraState {
        CameraState::from(unsafe { sys::shim_priv_camera_state(self.r) })
    }

    /// Antall objekter i galleriet (-1 i MultipleTransfer-modus, 0 ved tom kort)
    pub fn num_objects(&self) -> i32 {
        unsafe { sys::shim_priv_num_objects(self.r) }
    }

    /// Rå JSON-oppsummering av PTP DeviceInfo (debug/CLI)
    pub fn device_info_json(&self) -> String {
        let mut buf = vec![0u8; 8192];
        unsafe {
            sys::shim_camera_json(
                self.r,
                buf.as_mut_ptr() as *mut std::ffi::c_char,
                buf.len() as u32,
            );
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[..end]).into_owned()
    }

    /// Liste alle objekter kameraet eksponerer i gjeldende modus.
    pub fn list_files(&self) -> Result<Vec<FileInfo>, Error> {
        unsafe {
            let a = self.object_handles()?;
            let len = sys::shim_array_len(a);
            let mut out = Vec::with_capacity(len.max(0) as usize);
            let oi = sys::shim_oi_new();
            for i in 0..len {
                let handle = sys::shim_array_get(a, i);
                let oi_rc = sys::ptp_get_object_info(self.r, handle as i32, oi);
                if oi_rc == sys::PTP_CHECK_CODE {
                    // Objektet lot seg ikke lese — hopp over, prøv resten
                    continue;
                }
                rc(oi_rc)?;
                out.push(FileInfo {
                    handle,
                    filename: cstr(sys::shim_oi_filename(oi)),
                    size: sys::shim_oi_size(oi) as u64,
                    object_format: sys::shim_oi_format(oi) as u16,
                    date_created: cstr(sys::shim_oi_date_created(oi)),
                    date_modified: cstr(sys::shim_oi_date_modified(oi)),
                });
            }
            sys::shim_oi_free(oi);
            sys::shim_array_free(a);
            Ok(out)
        }
    }

    /// Hent objekt-handleliste med fallback for gamle kameraer der
    /// ObjectCount (D222) ikke rapporteres i events (f.eks. X-T1):
    ///  1. libfuji-veien (implisitte handles fra num_objects)
    ///  2. ekstra events-poll — X-T1 kan rapportere antallet sent
    ///  3. standard PTP GetObjectHandles (0x1007)
    unsafe fn object_handles(&self) -> Result<*mut sys::PtpArray, Error> {
        let mut a: *mut sys::PtpArray = ptr::null_mut();
        if sys::ptp_fuji_get_object_handles(self.r, &mut a) == 0 && !a.is_null() {
            return Ok(a);
        }

        let _ = sys::fuji_get_events(self.r);
        let mut b: *mut sys::PtpArray = ptr::null_mut();
        if sys::ptp_fuji_get_object_handles(self.r, &mut b) == 0 && !b.is_null() {
            return Ok(b);
        }

        let mut c: *mut sys::PtpArray = ptr::null_mut();
        rc(sys::ptp_get_object_handles(self.r, -1, 0, 0, &mut c))?;
        if c.is_null() {
            return Err(Error::InvalidResponse("tom handleliste"));
        }
        Ok(c)
    }

    /// Diagnostikk for listing på ulike kameragenerasjoner. Kjøres i én
    /// sesjon (kameraøkter er kostbare — OK-trykk per tilkobling).
    pub fn probe(&self) -> Vec<String> {
        let mut out = Vec::new();
        unsafe {
            out.push(format!(
                "state={:?} num_objects={} selected_imgs_mode={}",
                self.camera_state(),
                sys::shim_priv_num_objects(self.r),
                sys::shim_priv_selected_imgs_mode(self.r),
            ));

            // 1) Standard GetStorageIDs (0x1004)
            let mut ids: *mut sys::PtpArray = ptr::null_mut();
            let rc1 = sys::ptp_get_storage_ids(self.r, &mut ids);
            if rc1 == 0 && !ids.is_null() {
                let n = sys::shim_array_len(ids);
                out.push(format!("GetStorageIDs: rc=0 antall={n}"));
                for i in 0..n.min(4) {
                    let id = sys::shim_array_get(ids, i);
                    out.push(format!("  storage-id[{i}] = {id:#010x}"));

                    // 2) GetObjectHandles per storage-id
                    let mut a: *mut sys::PtpArray = ptr::null_mut();
                    let rc2 = sys::ptp_get_object_handles(self.r, id as i32, 0, 0, &mut a);
                    if rc2 == 0 && !a.is_null() {
                        out.push(format!(
                            "  GetObjectHandles(id={id:#010x}): {} handles",
                            sys::shim_array_len(a)
                        ));
                        sys::shim_array_free(a);
                    } else {
                        out.push(format!("  GetObjectHandles(id={id:#010x}): feil rc={rc2}"));
                    }
                }
                sys::shim_array_free(ids);
            } else {
                out.push(format!("GetStorageIDs: rc={rc1} (feil/tomt)"));
            }

            // 3) D220=1 (SelectedImgsMode «alle bilder»?) → events-poll
            let rc3 = sys::ptp_set_prop_value16(self.r, 0xd220, 1);
            out.push(format!("Set D220=1: rc={rc3}"));
            for _ in 0..3 {
                let rc4 = sys::fuji_get_events(self.r);
                out.push(format!(
                    "events-poll: rc={rc4} num_objects={} selected_imgs_mode={} state={:?}",
                    sys::shim_priv_num_objects(self.r),
                    sys::shim_priv_selected_imgs_mode(self.r),
                    self.camera_state()
                ));
                if sys::shim_priv_num_objects(self.r) > 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            }

            // 4) Implisitte handles 1..6 —GetObjectInfo direkte
            let oi = sys::shim_oi_new();
            for h in 1u32..=6 {
                let rci = sys::ptp_get_object_info(self.r, h as i32, oi);
                if rci == 0 {
                    out.push(format!(
                        "  handle {h}: {} ({} B)",
                        cstr(sys::shim_oi_filename(oi)),
                        sys::shim_oi_size(oi)
                    ));
                } else {
                    out.push(format!("  handle {h}: rc={rci}"));
                    break;
                }
            }
            sys::shim_oi_free(oi);

            // 4b) Magiske pseudo-handles (0xfffffff1 = kortbeskrivelse?)
            let oi = sys::shim_oi_new();
            for magic in [0xfffffff1u32, 0xfffffff0] {
                let rcm = sys::ptp_get_object_info(self.r, magic as i32, oi);
                if rcm == 0 {
                    out.push(format!(
                        "  handle {magic:#x}: {} ({} B)",
                        cstr(sys::shim_oi_filename(oi)),
                        sys::shim_oi_size(oi)
                    ));
                } else {
                    out.push(format!("  handle {magic:#x}: rc={rcm}"));
                }
            }
            sys::shim_oi_free(oi);

            // 5) Tilstandseksperimenter: kanskje det er IMG_VIEW-modus (11)
            //    som nekter korttilgang — prøv FULL_ACCESS (DF00=2).
            self.state_battery(&mut out, "DF01=0 (forlat img-view)", || {
                sys::ptp_set_prop_value16(self.r, 0xdf01, 0)
            });
            self.state_battery(&mut out, "DF00=2 (FULL_ACCESS)", || {
                sys::ptp_set_prop_value16(self.r, 0xdf00, 2)
            });
            // 6) Gammel protokoll: «View & obtain images» ↔ DF01=2
            //    (VIEW_ALL_IMGS). X-T1 (remote_version 0x20001) skal iflg.
            //    Fudge-writeupen bruke standard PTP uten remote-modus.
            self.state_battery(&mut out, "DF01=2 (VIEW_ALL_IMGS, gammel flyt)", || {
                sys::ptp_set_prop_value16(self.r, 0xdf01, 2)
            });
        }
        out
    }

    /// Sett prop, poll events, og gjenta listing-batteriet.
    unsafe fn state_battery(
        &self,
        out: &mut Vec<String>,
        label: &str,
        set: impl FnOnce() -> c_int,
    ) {
        let rc = set();
        out.push(format!("--- {label}: rc={rc}"));
        for _ in 0..2 {
            let _ = sys::fuji_get_events(self.r);
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        out.push(format!(
            "  nå: state={:?} num_objects={} mode={}",
            self.camera_state(),
            sys::shim_priv_num_objects(self.r),
            sys::shim_priv_selected_imgs_mode(self.r)
        ));

        let mut ids: *mut sys::PtpArray = ptr::null_mut();
        if sys::ptp_get_storage_ids(self.r, &mut ids) == 0 && !ids.is_null() {
            let n = sys::shim_array_len(ids);
            out.push(format!("  GetStorageIDs: {n}"));
            if n > 0 {
                let id = sys::shim_array_get(ids, 0);
                let mut a: *mut sys::PtpArray = ptr::null_mut();
                if sys::ptp_get_object_handles(self.r, id as i32, 0, 0, &mut a) == 0 && !a.is_null()
                {
                    let hlen = sys::shim_array_len(a);
                    out.push(format!("  GetObjectHandles({id:#x}): {hlen}"));
                    if hlen > 0 {
                        let oi = sys::shim_oi_new();
                        for i in 0..hlen.min(3) {
                            let h = sys::shim_array_get(a, i);
                            let rci = sys::ptp_get_object_info(self.r, h as i32, oi);
                            if rci == 0 {
                                out.push(format!(
                                    "    {} ({} B)",
                                    cstr(sys::shim_oi_filename(oi)),
                                    sys::shim_oi_size(oi)
                                ));
                            } else {
                                out.push(format!("    handle {h:#x}: rc={rci}"));
                            }
                        }
                        sys::shim_oi_free(oi);
                    }
                    sys::shim_array_free(a);
                } else {
                    out.push(format!("  GetObjectHandles({id:#x}): feil"));
                }
            }
            sys::shim_array_free(ids);
        } else {
            out.push("  GetStorageIDs: feil".into());
        }
    }

    /// JPEG-thumbnail for et objekt.
    pub fn thumbnail(&self, handle: u32) -> Result<Vec<u8>, Error> {
        unsafe {
            let mut offset: std::ffi::c_uint = 0;
            let mut length: std::ffi::c_uint = 0;
            let res = sys::fuji_get_thumb(self.r, handle as i32, &mut offset, &mut length);
            if res == sys::PTP_CHECK_CODE {
                return Err(Error::PtpCheck(sys::ptp_get_return_code(self.r)));
            }
            rc(res)?;
            if length == 0 {
                return Err(Error::InvalidResponse("thumbnail var tom"));
            }
            let mut out = vec![0u8; length as usize];
            sys::shim_payload_copy(self.r, out.as_mut_ptr(), length);
            // Normaliser: noen responser (og vcam-emulasjonen) legger en
            // container/header foran JPEG-dataene — trim til SOI-marker.
            if let Some(soi) = out.windows(3).position(|w| w == [0xff, 0xd8, 0xff]) {
                if soi > 0 {
                    out.drain(..soi);
                }
            }
            Ok(out)
        }
    }

    /// Last ned en fil. `progress` kalles per chunk med (overført, totalt).
    pub fn download<F: FnMut(u64, u64)>(
        &mut self,
        handle: u32,
        out_path: &Path,
        mut progress: F,
    ) -> Result<(), Error> {
        let file = std::fs::File::create(out_path)?;
        let mut ctx = DownloadCtx {
            file,
            progress: &mut progress,
            io_err: None,
        };

        unsafe {
            let arg = &mut ctx as *mut DownloadCtx as *mut std::ffi::c_void;
            let cb: sys::FujiDownloadCallback = Some(download_cb);
            let res = sys::fuji_download_file(self.r, handle as i32, cb, arg);
            if let Some(io) = ctx.io_err.take() {
                return Err(Error::Io(io));
            }
            if res == sys::PTP_CHECK_CODE {
                return Err(Error::PtpCheck(sys::ptp_get_return_code(self.r)));
            }
            rc(res)?;
        }
        Ok(())
    }

    /// Sett avbruddsflagget — libfuji aborterer nedlasting/oppsett.
    pub fn cancel(&self) {
        unsafe { sys::shim_set_cancel(1) }
    }

    pub fn reset_cancel(&self) {
        unsafe { sys::shim_set_cancel(0) }
    }
}

impl Camera {
    /// PENT frakobling: send PTP CloseSession (kameraet fyr beskjed om at
    /// overfringen er fullfrt) og lukk forbindelsen. Returnerer true hvis
    /// kameraet bekreftet. Konsumerer kameraet — Drop kalles ikke dobbelt.
    pub fn frakobl(mut self) -> bool {
        let ok = unsafe { sys::ptp_close_session(self.r) == 0 };
        unsafe {
            sys::ptpip_device_close(self.r);
            sys::fuji_ptp_close(self.r);
        }
        std::mem::forget(self);
        ok
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        unsafe {
            let _ = sys::ptp_close_session(self.r);
            sys::ptpip_device_close(self.r);
            sys::fuji_ptp_close(self.r);
        }
    }
}

struct DownloadCtx<'a> {
    file: std::fs::File,
    progress: &'a mut dyn FnMut(u64, u64),
    io_err: Option<std::io::Error>,
}

unsafe extern "C" fn download_cb(
    arg: *mut std::ffi::c_void,
    buf: *mut std::ffi::c_void,
    len: std::ffi::c_uint,
    offset: std::ffi::c_uint,
    total: std::ffi::c_uint,
) -> std::ffi::c_int {
    use std::io::{Seek, SeekFrom, Write};
    let ctx = &mut *(arg as *mut DownloadCtx);
    let slice = std::slice::from_raw_parts(buf as *const u8, len as usize);
    let res = (|| -> std::io::Result<()> {
        ctx.file.seek(SeekFrom::Start(offset as u64))?;
        ctx.file.write_all(slice)?;
        Ok(())
    })();
    match res {
        Ok(()) => {
            (ctx.progress)(offset as u64 + len as u64, total as u64);
            0
        }
        Err(e) => {
            ctx.io_err = Some(e);
            1
        }
    }
}

unsafe fn cstr(p: *const std::ffi::c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}
