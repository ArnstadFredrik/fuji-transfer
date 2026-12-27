//! Smal FFI mot libfuji + libpict (C).
//!
//! `PtpRuntime`, `PtpObjectInfo` og `PtpArray` holdes **opake** — alle
//! felttilganger går via `shim_*`-funksjonene i `c/shim.c` slik at
//! struct-layout aldri replikeres i Rust.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_long, c_uchar, c_uint, c_ulong, c_ushort, c_void};

pub type PtpRuntime = c_void;
pub type PtpObjectInfo = c_void;
pub type PtpArray = c_void;

/* ---- konstanter fra libpict.h / fujiptp.h ---- */

/// PtpConnType: TCP med USB-stil PTP-pakker (Fujifilm)
pub const PTP_IP_USB: c_int = 1 << 1;
/// fujiptp.h: kommando/data-port på kameraets AP
pub const FUJI_CMD_IP_PORT: c_int = 55740;

/// enum FujiTransport (rekkefølge fra fujiptp.h)
pub const FUJI_FEATURE_AUTOSAVE: c_int = 0;
pub const FUJI_FEATURE_WIRELESS_TETHER: c_int = 1;
pub const FUJI_FEATURE_WIRELESS_COMM: c_int = 2;

/// enum FujiCameraState
pub const FUJI_MULTIPLE_TRANSFER: c_int = 1;
pub const FUJI_FULL_ACCESS: c_int = 2;
pub const FUJI_PC_AUTO_SAVE: c_int = 3;
pub const FUJI_REMOTE_ACCESS: c_int = 6;

/* ---- libpict ---- */

extern "C" {
    pub fn ptp_new(options: c_int) -> *mut PtpRuntime;
    pub fn ptpip_connect(
        r: *mut PtpRuntime,
        addr: *const c_char,
        port: c_int,
        flags: c_int,
    ) -> c_int;
    pub fn ptpip_device_close(r: *mut PtpRuntime);
    pub fn ptp_close_session(r: *mut PtpRuntime) -> c_int;
    pub fn ptp_get_payload_length(r: *mut PtpRuntime) -> c_uint;
    pub fn ptp_get_return_code(r: *mut PtpRuntime) -> c_uint;
    pub fn ptp_report_error(r: *mut PtpRuntime, reason: *const c_char, code: c_int);

    pub fn ptp_get_object_info(r: *mut PtpRuntime, handle: c_int, oi: *mut PtpObjectInfo) -> c_int;
    pub fn ptp_get_thumbnail(r: *mut PtpRuntime, handle: c_int) -> c_int;
    pub fn ptp_get_storage_ids(r: *mut PtpRuntime, a: *mut *mut PtpArray) -> c_int;
    pub fn ptp_set_prop_value16(r: *mut PtpRuntime, code: c_uint, value: c_ushort) -> c_int;
    pub fn ptp_get_object_handles(
        r: *mut PtpRuntime,
        id: c_int,
        format: c_int,
        assoc: c_int,
        a: *mut *mut PtpArray,
    ) -> c_int;
    pub fn ptp_get_device_info(r: *mut PtpRuntime, di: *mut c_void) -> c_int;
    pub fn ptp_device_info_json(di: *mut c_void, buf: *mut c_char, max: c_uint) -> c_int;
}

/* ---- libfuji ---- */

/// Callback for `fuji_download_file`: mottar én chunk per kall.
pub type FujiDownloadCallback = Option<
    unsafe extern "C" fn(
        arg: *mut c_void,
        buf: *mut c_void,
        len: c_uint,
        offset: c_uint,
        total_size: c_uint,
    ) -> c_int,
>;

extern "C" {
    pub fn fuji_ptp_new(options: c_int) -> *mut PtpRuntime;
    pub fn fuji_ptp_close(r: *mut PtpRuntime);
    pub fn fuji_reset_ptp(r: *mut PtpRuntime) -> c_int;
    pub fn fuji_setup(r: *mut PtpRuntime, client_name: *const c_char) -> c_int;
    pub fn fuji_get_events(r: *mut PtpRuntime) -> c_int;
    pub fn fuji_config_image_gallery(r: *mut PtpRuntime) -> c_int;
    pub fn fuji_get_thumb(
        r: *mut PtpRuntime,
        handle: c_int,
        offset: *mut c_uint,
        length: *mut c_uint,
    ) -> c_int;
    pub fn fuji_download_file(
        r: *mut PtpRuntime,
        handle: c_int,
        handle_add: FujiDownloadCallback,
        arg: *mut c_void,
    ) -> c_int;
    pub fn ptp_fuji_get_object_handles(r: *mut PtpRuntime, a: *mut *mut PtpArray) -> c_int;
    pub fn fuji_discover_thread(
        r: *mut PtpRuntime,
        info: *mut DiscoverInfo,
        client_name: *const c_char,
    ) -> c_int;
}

/// enum DiscoverRet (fuji.h)
pub const FUJI_D_REGISTERED: c_int = 1;
pub const FUJI_D_GO_PTP: c_int = 2;
pub const FUJI_D_CANCELED: c_int = 3;
pub const FUJI_D_IO_ERR: c_int = 4;
pub const FUJI_D_OPEN_DENIED: c_int = 5;
pub const FUJI_D_INVALID_NETWORK: c_int = 6;

/// struct DiscoverInfo — enkel POD (c_int + char[64]*4 + tre c_int), ingen
/// pekere, dermed trygg å definere i Rust.
#[repr(C)]
pub struct DiscoverInfo {
    pub transport: c_int,
    pub camera_ip: [c_char; 64],
    pub camera_name: [c_char; 64],
    pub camera_model: [c_char; 64],
    pub client_name: [c_char; 64],
    pub camera_port: c_int,
    pub vendor_id: c_int,
    pub product_id: c_int,
}

unsafe fn cstr_arr(buf: &[c_char]) -> String {
    let bytes: Vec<u8> = buf
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}
unsafe impl Send for DiscoverInfo {}

impl DiscoverInfo {
    pub fn camera_ip_str(&self) -> String {
        unsafe { cstr_arr(&self.camera_ip) }
    }
    pub fn camera_name_str(&self) -> String {
        unsafe { cstr_arr(&self.camera_name) }
    }
}

/* ---- shim (c/shim.c) ---- */

extern "C" {
    pub fn shim_set_cancel(v: c_int);
    pub fn shim_get_cancel() -> c_int;
    pub fn shim_last_cam_name() -> *const c_char;

    pub fn shim_priv_transport(r: *mut PtpRuntime) -> c_int;
    pub fn shim_priv_set_transport(r: *mut PtpRuntime, t: c_int);
    pub fn shim_priv_set_ip(r: *mut PtpRuntime, ip: *const c_char);
    pub fn shim_priv_num_objects(r: *mut PtpRuntime) -> c_int;
    pub fn shim_priv_selected_imgs_mode(r: *mut PtpRuntime) -> c_int;
    pub fn shim_priv_camera_state(r: *mut PtpRuntime) -> c_int;
    pub fn shim_priv_card_id(r: *mut PtpRuntime) -> c_int;

    pub fn shim_array_len(a: *const PtpArray) -> c_int;
    pub fn shim_array_get(a: *const PtpArray, i: c_int) -> c_uint;
    pub fn shim_array_free(a: *mut PtpArray);

    pub fn shim_oi_new() -> *mut PtpObjectInfo;
    pub fn shim_oi_free(oi: *mut PtpObjectInfo);
    pub fn shim_oi_filename(oi: *const PtpObjectInfo) -> *const c_char;
    pub fn shim_oi_size(oi: *const PtpObjectInfo) -> c_uint;
    pub fn shim_oi_format(oi: *const PtpObjectInfo) -> c_uint;
    pub fn shim_oi_date_created(oi: *const PtpObjectInfo) -> *const c_char;
    pub fn shim_oi_date_modified(oi: *const PtpObjectInfo) -> *const c_char;

    pub fn shim_payload_copy(r: *mut PtpRuntime, out: *mut c_uchar, length: c_uint);
    pub fn shim_camera_json(r: *mut PtpRuntime, buf: *mut c_char, max: c_uint);
}

/// PTP return codes brukt av libfuji/libpict
pub const PTP_CHECK_CODE: c_int = -2;

/// `size_t`-alias for shim-signaturer som mikser med c_long i hooks
pub type c_size = c_ulong;

#[allow(dead_code)]
fn _unused(_: c_long) {}
