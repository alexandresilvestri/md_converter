fn main() {
    slint_build::compile("ui/app.slint").expect("compile ui/app.slint");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if cfg!(windows) {
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "MD Converter")
            .set("FileDescription", "MD Converter")
            .set("OriginalFilename", "md-converter.exe")
            .set_language(0x0416)
            .compile()
            .expect("embed the icon and version info");
    }
}
