fn main() {
    println!("cargo:rerun-if-changed=objc/aether_mac_native.h");
    println!("cargo:rerun-if-changed=objc/mac_bitstream.hpp");
    println!("cargo:rerun-if-changed=objc/mac_bitstream.mm");
    println!("cargo:rerun-if-changed=objc/mac_vt_decoder.hpp");
    println!("cargo:rerun-if-changed=objc/mac_vt_decoder.mm");
    println!("cargo:rerun-if-changed=objc/mac_metal_view.hpp");
    println!("cargo:rerun-if-changed=objc/mac_metal_view.mm");
    println!("cargo:rerun-if-changed=objc/mac_keymap.hpp");
    println!("cargo:rerun-if-changed=objc/mac_keymap.mm");
    println!("cargo:rerun-if-changed=objc/mac_hud.hpp");
    println!("cargo:rerun-if-changed=objc/mac_hud.mm");
    println!("cargo:rerun-if-changed=objc/mac_menu.hpp");
    println!("cargo:rerun-if-changed=objc/mac_menu.mm");
    println!("cargo:rerun-if-changed=objc/mac_renderer_ctx.hpp");
    println!("cargo:rerun-if-changed=objc/mac_stream_view.hpp");
    println!("cargo:rerun-if-changed=objc/mac_stream_view.mm");
    println!("cargo:rerun-if-changed=objc/mac_renderer.mm");
    println!("cargo:rerun-if-changed=objc/mac_audio.mm");
    println!("cargo:rerun-if-changed=objc/mac_system.mm");

    #[cfg(target_os = "macos")]
    {
        cc::Build::new()
            .cpp(true)
            .flag("-std=c++17")
            .flag("-fobjc-arc")
            .flag("-mmacosx-version-min=12.0")
            .flag("-Wno-deprecated-declarations")
            .include("objc")
            .file("objc/mac_bitstream.mm")
            .file("objc/mac_vt_decoder.mm")
            .file("objc/mac_metal_view.mm")
            .file("objc/mac_keymap.mm")
            .file("objc/mac_hud.mm")
            .file("objc/mac_menu.mm")
            .file("objc/mac_stream_view.mm")
            .file("objc/mac_renderer.mm")
            .file("objc/mac_audio.mm")
            .file("objc/mac_system.mm")
            .compile("aether_mac_native");

        for fw in [
            "AppKit",
            "Foundation",
            "Metal",
            "QuartzCore",
            "CoreGraphics",
            "CoreVideo",
            "CoreMedia",
            "VideoToolbox",
            "AudioToolbox",
            "Carbon",
        ] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
    }
}
