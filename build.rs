fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icons/zitie.ico");

    // 只在 Windows 目标上嵌入 exe 图标与版本资源；其他平台直接跳过。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icons/zitie.ico");
    res.set("ProductName", "Zitie");
    res.set("FileDescription", "Zitie - Chinese Copybook PDF Generator");
    res.set("CompanyName", "Zitie");
    res.set("LegalCopyright", "MIT License");
    if let Err(err) = res.compile() {
        panic!("编译 Windows 资源失败（需要 rc.exe 或 windres）: {err}");
    }
}
