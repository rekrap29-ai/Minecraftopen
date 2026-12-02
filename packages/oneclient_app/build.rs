fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icons/icon.ico");

        let version = env!("CARGO_PKG_VERSION");
        // Cargo exposes enabled features to build scripts as environment variables.
        let portable = std::env::var_os("CARGO_FEATURE_PORTABLE").is_some();
        let (product, original) = if portable {
            ("Minecraft OneClick", "MinecraftOneClick.exe")
        } else {
            ("OneClient", "oneclient_app.exe")
        };
        res.set("CompanyName", "Polyfrost Inc.");
        res.set("ProductName", product);
        res.set("FileDescription", product);
        res.set(
            "LegalCopyright",
            "© 2026 Polyfrost Inc. and contributors. GPL-3.0-only.",
        );
        res.set("OriginalFilename", original);
        res.set("InternalName", "oneclient_app");
        res.set("FileVersion", version);
        res.set("ProductVersion", version);

        res.compile()
            .expect("failed to embed Windows icon resource");
    }
}
