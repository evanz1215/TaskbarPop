//! 執行檔的圖示、版本資訊與資訊清單。

fn main() {
    println!("cargo:rerun-if-changed=TaskbarPop.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    winresource::WindowsResource::new()
        .set_icon("TaskbarPop.ico")
        .set_manifest_file("app.manifest")
        .set("ProductName", "TaskbarPop")
        .set("FileDescription", "TaskbarPop")
        .set("CompanyName", "TaskbarPop")
        .set("OriginalFilename", "TaskbarPop.exe")
        .compile()
        .expect("Windows SDK 的 rc.exe 要能用");
}
