fn main() {
    println!("cargo:rerun-if-changed=build/icons/app.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("build/icons/app.ico");
    resource.set("ProductName", "Apiary");
    resource.set("FileDescription", "Apiary");
    if let Err(error) = resource.compile() {
        println!("cargo:warning=failed to embed the Windows application icon: {error}");
    }
}
