/**
 * Shim mellom libfuji (C) og Rust:
 *
 * 1. Implementerer frontend-hookene libfuji krever av vertsapplikasjonen
 *    (app.h / fuji.h): progress, avbrudd, kameranavn osv.
 * 2. Layout-sikre accessorer for strukturer Rust ikke skal replikere
 *    (PtpRuntime, PtpObjectInfo, PtpArray) — alt holdes opak i Rust.
 */

#include <libpict.h>
#include <fuji.h>
#include <app.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#include <stdatomic.h>

/* ---------- avbrudd (kanselleringskanal) ---------- */

static atomic_int g_cancel = 0;

void shim_set_cancel(int v) { atomic_store(&g_cancel, v); }
int shim_get_cancel(void) { return atomic_load(&g_cancel); }

int app_check_thread_cancel(struct PtpRuntime *r) {
	(void)r;
	return atomic_load(&g_cancel);
}

int fuji_discovery_check_cancel(struct PtpRuntime *r) {
	(void)r;
	return atomic_load(&g_cancel);
}

/* ---------- kameranavn fra handshaken ---------- */

static char g_cam_name[64];

void app_send_cam_name(struct PtpRuntime *r, const char *name) {
	(void)r;
	if (name == NULL) return;
	snprintf(g_cam_name, sizeof(g_cam_name), "%s", name);
}

const char *shim_last_cam_name(void) {
	return g_cam_name;
}

/* ---------- øvrige hooks (no-op / minimale) ---------- */

void app_update_storage_info(struct PtpRuntime *r) { (void)r; }

void app_report_download_speed(struct PtpRuntime *r, long time, size_t size) {
	(void)r; (void)time; (void)size;
}

int plat_update_object_info(struct PtpRuntime *r, int handle, const struct PtpObjectInfo *oi) {
	(void)r; (void)handle; (void)oi;
	return 0;
}

int app_ptp_download_file(struct PtpRuntime *r, struct PtpObjectInfo *oi, int object_id,
			  unsigned int max_chunk_size, int index) {
	(void)r; (void)oi; (void)object_id; (void)max_chunk_size; (void)index;
	return 0;
}

int app_queue_file_for_download(struct PtpRuntime *r, int object_id) {
	(void)r; (void)object_id;
	return -1;
}

/* ---------- logging fra C-siden ---------- */

void plat_dbg(char *fmt, ...) {
	if (getenv("FUJI_DEBUG") == NULL) return;
	va_list a;
	va_start(a, fmt);
	vfprintf(stderr, fmt, a);
	va_end(a);
	fputc('\n', stderr);
}

void app_print(struct PtpRuntime *r, char *fmt, ...) {
	(void)r;
	if (getenv("FUJI_DEBUG") == NULL) return;
	va_list a;
	va_start(a, fmt);
	vfprintf(stderr, fmt, a);
	va_end(a);
	fputc('\n', stderr);
}

/* ---------- PtpUserPriv-accessorer ---------- */

int shim_priv_transport(struct PtpRuntime *r) { return fuji_get(r)->transport; }
void shim_priv_set_transport(struct PtpRuntime *r, int t) { fuji_get(r)->transport = t; }

void shim_priv_set_ip(struct PtpRuntime *r, const char *ip) {
	snprintf(fuji_get(r)->ip_address, sizeof(fuji_get(r)->ip_address), "%s", ip);
}

int shim_priv_num_objects(struct PtpRuntime *r) { return fuji_get(r)->num_objects; }
int shim_priv_selected_imgs_mode(struct PtpRuntime *r) { return fuji_get(r)->selected_imgs_mode; }
int shim_priv_camera_state(struct PtpRuntime *r) { return fuji_get(r)->camera_state; }
int shim_priv_card_id(struct PtpRuntime *r) { return fuji_get(r)->card_id; }

/* ---------- PtpArray-accessorer ---------- */

int shim_array_len(const struct PtpArray *a) { return (int)a->length; }
uint32_t shim_array_get(const struct PtpArray *a, int i) { return a->data[i]; }
void shim_array_free(struct PtpArray *a) { free(a); }

/* ---------- PtpObjectInfo-accessorer ---------- */

struct PtpObjectInfo *shim_oi_new(void) { return calloc(1, sizeof(struct PtpObjectInfo)); }
void shim_oi_free(struct PtpObjectInfo *oi) { free(oi); }
const char *shim_oi_filename(const struct PtpObjectInfo *oi) { return oi->filename; }
uint32_t shim_oi_size(const struct PtpObjectInfo *oi) { return oi->compressed_size; }
uint16_t shim_oi_format(const struct PtpObjectInfo *oi) { return oi->obj_format; }
const char *shim_oi_date_created(const struct PtpObjectInfo *oi) { return oi->date_created; }
const char *shim_oi_date_modified(const struct PtpObjectInfo *oi) { return oi->date_modified; }

/* ---------- payload / device info ---------- */

void shim_payload_copy(struct PtpRuntime *r, uint8_t *out, unsigned int length) {
	memcpy(out, r->data, length);
}

void shim_camera_json(struct PtpRuntime *r, char *buf, unsigned int max) {
	struct PtpDeviceInfo di;
	if (ptp_get_device_info(r, &di)) {
		buf[0] = '\0';
		return;
	}
	ptp_device_info_json(&di, buf, max);
}
