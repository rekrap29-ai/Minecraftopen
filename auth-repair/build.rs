fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        let version = env!("CARGO_PKG_VERSION");
        res.set("CompanyName", "OneClient Auth Repair contributors");
        res.set("ProductName", "OneClient Auth Repair");
        res.set(
            "FileDescription",
            "Checks the Microsoft, Xbox and Minecraft sign-in servers",
        );
        res.set(
            "LegalCopyright",
            "GPL-3.0-only. A separate project; not affiliated with Mojang, Microsoft or Polyfrost.",
        );
        res.set("OriginalFilename", "OneClientAuthRepair.exe");
        res.set("InternalName", "OneClientAuthRepair");
        res.set("FileVersion", version);
        res.set("ProductVersion", version);
        // Never asks for administrator rights
        res.set_manifest(
            r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
<requestedExecutionLevel level="asInvoker" uiAccess="false"/>
</requestedPrivileges></security></trustInfo>
</assembly>"#,
        );
        res.compile()
            .expect("failed to embed the Windows version information");
    }
}
