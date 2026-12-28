//! 執行檔的圖示與版本資訊。資訊清單由 GPUI 放，再放一份會連結失敗。

fn main() {
    println!("cargo:rerun-if-changed=../app/TaskbarPop.ico");
    println!("cargo:rerun-if-env-changed=TASKBARPOP_VERSION");
    let mut resource = winresource::WindowsResource::new();
    // 測試版可以指定版本，和程式裡的相同。
    if let (Some(_), Ok(version)) = (std::env::var_os("CARGO_FEATURE_UPDATE_TEST"), std::env::var("TASKBARPOP_VERSION")) {
        let number = version.split('.').fold(0, |number, part| number << 16 | part.parse::<u64>().expect("版本要是 x.y.z")) << 16;
        resource
            .set("ProductVersion", &version)
            .set("FileVersion", &version)
            .set_version_info(winresource::VersionInfo::PRODUCTVERSION, number)
            .set_version_info(winresource::VersionInfo::FILEVERSION, number);
    }
    resource
        .set_icon("../app/TaskbarPop.ico")
        .set("ProductName", "TaskbarPop")
        .set("FileDescription", "TaskbarPop")
        .set("CompanyName", "TaskbarPop")
        .set("OriginalFilename", "TaskbarPopSettings.exe")
        .compile()
        .expect("Windows SDK 的 rc.exe 要能用");
}
