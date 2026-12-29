fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        use embed_manifest::{
            embed_manifest,
            manifest::{DpiAwareness, Setting, SupportedOS::*},
            new_manifest,
        };
        let app = new_manifest("Orinks.AccessiClock")
            .supported_os(Windows7..=Windows10)
            .dpi_awareness(DpiAwareness::PerMonitorV2)
            .long_path_aware(Setting::Enabled);
        embed_manifest(app).expect("Embed Windows common controls and DPI manifest");
    }
}
