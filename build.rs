fn main() {
    println!("cargo:rerun-if-changed=build/icons/app.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // Embed only the application icon and version metadata here; gpui_platform
    // already links gpui's Windows manifest (DPI awareness + Common Controls v6),
    // so adding a manifest here would cause a duplicate RT_MANIFEST link error.
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("build/icons/app.ico");
    resource.set("ProductName", "Apiary");
    resource.set("FileDescription", "Apiary");
    if let Err(error) = resource.compile() {
        println!("cargo:warning=failed to embed the Windows application icon: {error}");
    }
}
