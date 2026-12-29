fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/app.ico");
        res.set_manifest_file("../../assets/app.manifest");
        res.set("ProductName", "Peripheral Battery & Device Hub");
        res.set("FileDescription", "Lightweight native Windows 11 peripheral battery & connection hub.");
        res.set("CompanyName", "PeripheralHub");
        res.set("FileVersion", "2.0.0.0");
        res.set("ProductVersion", "2.0.0");
        if let Err(e) = res.compile() {
            println!("cargo:warning=winresource skipped: {}", e);
        }
    }
}
