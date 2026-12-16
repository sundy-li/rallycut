fn main() {
    #[cfg(feature = "coreml")]
    {
        assert_eq!(std::env::var("CARGO_CFG_TARGET_OS").unwrap(), "macos");
        println!("cargo:rerun-if-changed=src/coreml.m");
        cc::Build::new()
            .file("src/coreml.m")
            .flag("-fobjc-arc")
            .compile("rc_coreml");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=CoreML");
        println!("cargo:rustc-link-lib=objc");
    }
}
