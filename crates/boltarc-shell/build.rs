fn main() {
    // Embed the msix identity manifest + BoltArc icon into the DLL.
    // Only meaningful (and only possible) when building for Windows;
    // the cfg is the build-script host, which is the Windows runner in CI.
    #[cfg(target_os = "windows")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("boltarc-shell.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
    println!("cargo:rerun-if-changed=boltarc-shell.rc");
    println!("cargo:rerun-if-changed=boltarc-shell.manifest");
}
