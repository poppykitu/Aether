fn main() {
    println!("cargo:rerun-if-changed=cpp/CMakeLists.txt");
    println!("cargo:rerun-if-changed=cpp/aether_native.h");
    println!("cargo:rerun-if-changed=cpp/aether_native.cpp");
    println!("cargo:rerun-if-changed=cpp/display_enum.cpp");
    println!("cargo:rerun-if-changed=cpp/dxgi_capture.cpp");
    println!("cargo:rerun-if-changed=cpp/nvenc_encoder.cpp");
    println!("cargo:rerun-if-changed=cpp/d3d11_renderer.cpp");
    println!("cargo:rerun-if-changed=cpp/input_injection.cpp");
    println!("cargo:rerun-if-changed=cpp/audio_wasapi.cpp");
    println!("cargo:rerun-if-changed=cpp/tablet_mode.cpp");
    println!("cargo:rerun-if-changed=cpp/vmulti_client.hpp");
    println!("cargo:rerun-if-changed=cpp/desktop_switch.hpp");

    #[cfg(target_os = "windows")]
    {
        let dst = cmake::Config::new("cpp").profile("Release").build();
        println!("cargo:rustc-link-search=native={}/lib", dst.display());
        println!("cargo:rustc-link-lib=static=aether_win_native");
        println!("cargo:rustc-link-lib=dylib=advapi32");
        println!("cargo:rustc-link-lib=dylib=wtsapi32");
        println!("cargo:rustc-link-lib=dylib=d3d11");
        println!("cargo:rustc-link-lib=dylib=dxgi");
        println!("cargo:rustc-link-lib=dylib=ole32");
        println!("cargo:rustc-link-lib=dylib=user32");
        println!("cargo:rustc-link-lib=dylib=avrt");
        println!("cargo:rustc-link-lib=dylib=mfplat");
        println!("cargo:rustc-link-lib=dylib=mfuuid");
        println!("cargo:rustc-link-lib=dylib=hid");
        println!("cargo:rustc-link-lib=dylib=setupapi");
        println!("cargo:rustc-link-lib=dylib=cfgmgr32");
    }
}
