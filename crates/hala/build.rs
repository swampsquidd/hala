fn main() {
    let icon = "../../HalaBrowser/branding/hala.ico";
    println!("cargo::rerun-if-changed={icon}");
    println!("cargo::rerun-if-changed=app.manifest");
    winresource::WindowsResource::new()
        .set_icon(icon)
        .set_manifest_file("app.manifest")
        .set("ProductName", "Hala Browser")
        .set("FileDescription", "Hala Browser command line")
        .set("CompanyName", "Hala Browser")
        .set("OriginalFilename", "hala.exe")
        .set("InternalName", "hala.exe")
        .compile()
        .expect("the Windows SDK resource compiler (rc.exe) is required");
}
