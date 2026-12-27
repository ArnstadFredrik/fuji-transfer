use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../../libfuji")
        .canonicalize()
        .expect("libfuji-submodule mangler — klon med --recurse-submodules");

    let libpict_src = root.join("libpict/src");
    let fuji_src = root.join("src");
    let fp_src = root.join("fp/src");

    // Speiler libfuji/CMakeLists.txt: FUJI_CORE + libpict (med no_usb-backend
    // i stedet for libusb — vi bruker kun WiFi/TCP) + fp.
    let mut build = cc::Build::new();
    build
        .include(&libpict_src)
        .include(&fuji_src)
        .include(&fp_src)
        .define("VERBOSE", Some("1"))
        .define("EZXML_NOMMAP", Some("1"))
        .define("_GNU_SOURCE", Some("1"))
        .warnings(false)
        .flag_if_supported("-Wno-unused-parameter");

    // libpict-kjerne (PTP_NO_TCP er av, ip.c gir TCP/PTP-IP; log.c gir
    // svake standardimplementasjoner av ptp_verbose_log/ptp_panic)
    for f in [
        "operations.c",
        "packet.c",
        "enums.c",
        "data.c",
        "enum_dump.c",
        "lib.c",
        "canon.c",
        "liveview.c",
        "ml.c",
        "conv.c",
        "generic.c",
        "transport.c",
        "ip.c",
        "bind.c",
        "stuff.c",
        "log.c",
        "no_usb.c",
    ] {
        build.file(libpict_src.join(f));
    }

    // libfuji-kjerne
    for f in ["fuji.c", "data.c", "discovery.c", "fuji_usb.c", "exif.c"] {
        build.file(fuji_src.join(f));
    }

    // fp (Fujifilm-profilparser, lenket av libfuji)
    for f in ["d185.c", "data.c", "xml.c", "ezxml.c"] {
        build.file(fp_src.join(f));
    }

    // Vår shim: frontend-hooks + layout-sikre accessorer
    build.file("c/shim.c");

    build.compile("fuji");

    println!("cargo:rerun-if-changed=c/shim.c");
    println!("cargo:rerun-if-changed=build.rs");
    println!(
        "cargo:rerun-if-changed={}",
        root.join("src/fuji.c").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        root.join("src/data.c").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        root.join("src/discovery.c").display()
    );
}
