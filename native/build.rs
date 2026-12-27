fn main() {
    println!("cargo:rerun-if-changed=../dist");
    println!("cargo:rerun-if-changed=../public/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../public/icon.ico")
        .set("ProductName", "BiliDesk")
        .set("OriginalFilename", "BiliDesk.exe")
        .set("FileDescription", "BiliDesk")
        .compile()
        .unwrap();
}
