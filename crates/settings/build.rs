//! 執行檔的圖示與版本資訊。資訊清單由 GPUI 放，再放一份會連結失敗。

fn main() {
    println!("cargo:rerun-if-changed=../app/TaskbarPop.ico");
    winresource::WindowsResource::new()
        .set_icon("../app/TaskbarPop.ico")
        .set("ProductName", "TaskbarPop")
        .set("FileDescription", "TaskbarPop")
        .set("CompanyName", "TaskbarPop")
        .set("OriginalFilename", "TaskbarPopSettings.exe")
        .compile()
        .expect("Windows SDK 的 rc.exe 要能用");
}
