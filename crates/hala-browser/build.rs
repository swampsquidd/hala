fn main() {
    let icon = "../../HalaBrowser/branding/hala.ico";
    println!("cargo::rerun-if-changed={icon}");
    println!("cargo::rerun-if-changed=app.manifest");
    winresource::WindowsResource::new()
        .set_icon(icon)
        .set_manifest_file("app.manifest")
        .set("ProductName", "Hala Browser")
        .set("FileDescription", "Hala Browser")
        .set("CompanyName", "Hala Browser")
        .set("OriginalFilename", "HalaBrowser.exe")
        .set("InternalName", "HalaBrowser.exe")
        .compile()
        .expect("the Windows SDK resource compiler (rc.exe) is required");
}
