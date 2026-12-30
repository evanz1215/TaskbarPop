//! 在看不見的桌面上執行真的程式：不會出現在使用者的畫面上，也不會搶走焦點。
//! 桌面上沒有工作列，所以群組在滑鼠的位置展開；流暢度與焦點要另外在真的畫面上量。

use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use taskbarpop_core::testing::TempFolder;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, HSTRING, PWSTR, w};

const LIMIT: Duration = Duration::from_secs(10);

struct Running {
    process: HANDLE,
    id: u32,
}

impl Running {
    fn has_exited(&self) -> bool {
        unsafe { WaitForSingleObject(self.process, 0) == WAIT_OBJECT_0 }
    }

    fn private_mb(&self) -> f64 {
        let mut memory = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
        unsafe { GetProcessMemoryInfo(self.process, (&raw mut memory).cast(), memory.cb) }.unwrap();
        memory.PrivateWorkingSetSize as f64 / 1048576.0
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        unsafe {
            let _ = TerminateProcess(self.process, 1);
            let _ = CloseHandle(self.process);
        }
    }
}

struct Desktop {
    desktop: HDESK,
    name: String,
    automation: IUIAutomation,
}

impl Desktop {
    /// 之後這個執行緒看到的視窗都在新的桌面上。
    fn new() -> Self {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let name = format!("TaskbarPop.Tests.{}", std::process::id());
            const GENERIC_ALL_ACCESS: u32 = 0x10000000;
            let desktop = CreateDesktopW(&HSTRING::from(&name), None, None, Default::default(), GENERIC_ALL_ACCESS, None).unwrap();
            SetThreadDesktop(desktop).unwrap();
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            let automation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).unwrap();
            Self { desktop, name, automation }
        }
    }

    fn start(&self, arguments: &str) -> Running {
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let mut desktop = wide(&self.name);
        let mut command = wide(&format!("\"{}\" {arguments}", env!("CARGO_BIN_EXE_TaskbarPop")));
        let info = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(desktop.as_mut_ptr()), ..Default::default() };
        let mut process = PROCESS_INFORMATION::default();
        unsafe {
            CreateProcessW(None, Some(PWSTR(command.as_mut_ptr())), None, None, false, Default::default(), None, None, &info, &mut process)
                .unwrap();
            let _ = CloseHandle(process.hThread);
        }
        Running { process: process.hProcess, id: process.dwProcessId }
    }

    /// 執行到結束，傳回結束代碼。
    fn run(&self, arguments: &str) -> u32 {
        let running = self.start(arguments);
        until("程式結束", || running.has_exited().then_some(()));
        let mut code = 0;
        unsafe { GetExitCodeProcess(running.process, &mut code) }.unwrap();
        code
    }

    fn visible_window(&self, class: &str) -> Option<HWND> {
        unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
            unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
            BOOL(1)
        }
        let mut windows: Vec<HWND> = Vec::new();
        let _ = unsafe { EnumDesktopWindows(Some(self.desktop), Some(add), LPARAM(&raw mut windows as isize)) };
        windows.into_iter().find(|&window| {
            let mut name = [0; 64];
            let length = unsafe { GetClassNameW(window, &mut name) } as usize;
            String::from_utf16_lossy(&name[..length]) == class && unsafe { IsWindowVisible(window) }.as_bool()
        })
    }

    fn wait_for(&self, class: &str) -> HWND {
        until(class, || self.visible_window(class))
    }

    fn wait_until_gone(&self, class: &str) {
        until(&format!("{class} 消失"), || self.visible_window(class).is_none().then_some(()));
    }

    fn element(&self, window: HWND) -> IUIAutomationElement {
        unsafe { self.automation.ElementFromHandle(window) }.unwrap()
    }

    fn children(&self, window: HWND) -> Vec<IUIAutomationElement> {
        unsafe {
            let all = self.element(window).FindAll(TreeScope_Children, &self.automation.ControlViewCondition().unwrap()).unwrap();
            (0..all.Length().unwrap()).map(|i| all.GetElement(i).unwrap()).collect()
        }
    }
}

fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let waiting = Instant::now();
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(waiting.elapsed() < LIMIT, "等不到：{what}");
        sleep(Duration::from_millis(10));
    }
}

fn post(window: HWND, message: u32, wparam: usize, lparam: isize) {
    unsafe { PostMessageW(Some(window), message, WPARAM(wparam), LPARAM(lparam)) }.unwrap();
}

fn key(window: HWND, key: VIRTUAL_KEY) {
    post(window, WM_KEYDOWN, key.0 as usize, 0);
}

fn name(item: &IUIAutomationElement) -> String {
    String::from_utf16_lossy(&unsafe { item.CurrentName() }.unwrap())
}

fn focused(items: &[IUIAutomationElement]) -> Option<usize> {
    items.iter().position(|item| unsafe { item.CurrentHasKeyboardFocus() }.unwrap().as_bool())
}

/// 項目中心在視窗裡的位置，滑鼠訊息的格式。
fn middle(window: HWND, item: &IUIAutomationElement) -> isize {
    let mut own = RECT::default();
    unsafe { GetWindowRect(window, &mut own) }.unwrap();
    let area = unsafe { item.CurrentBoundingRectangle() }.unwrap();
    let (x, y) = ((area.left + area.right) / 2 - own.left, (area.top + area.bottom) / 2 - own.top);
    (y << 16 | x) as isize
}

/// 按住 from 拖到 to，還沒放開；位置是滑鼠訊息的格式。
fn drag(window: HWND, from: isize, to: isize) {
    const LEFT_HELD: usize = 1;
    post(window, WM_LBUTTONDOWN, LEFT_HELD, from);
    post(window, WM_MOUSEMOVE, LEFT_HELD, to);
}

/// 設定檔裡第一個群組的項目名稱，照檔案的順序。
fn saved_names(file: &Path) -> Vec<String> {
    let group = taskbarpop_core::config::load(file).groups.into_iter().next().unwrap();
    group.items.into_iter().map(|item| item.name).collect()
}

fn picture(window: HWND) -> Vec<u32> {
    unsafe {
        let mut area = RECT::default();
        GetWindowRect(window, &mut area).unwrap();
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let context = CreateCompatibleDC(None);
        let header = BITMAPINFOHEADER { biSize: 40, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let bitmap = CreateDIBSection(Some(context), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        SelectObject(context, bitmap.into());
        const RENDER_FULL_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
        assert!(PrintWindow(window, context, RENDER_FULL_CONTENT).as_bool());
        let pixels = std::slice::from_raw_parts(bits as *const u32, (width * height) as usize).to_vec();
        let _ = DeleteDC(context);
        let _ = DeleteObject(bitmap.into());
        if let Some(folder) = std::env::var_os("TASKBARPOP_SCREENS") {
            let mut file = Vec::from(*b"BM");
            file.extend((54 + pixels.len() as u32 * 4).to_le_bytes());
            file.extend([0; 4]);
            file.extend(54u32.to_le_bytes());
            file.extend(40u32.to_le_bytes());
            file.extend(width.to_le_bytes());
            file.extend((-height).to_le_bytes());
            file.extend([1, 0, 32, 0]);
            file.extend([0; 24]);
            file.extend(pixels.iter().flat_map(|p| p.to_le_bytes()));
            std::fs::write(Path::new(&folder).join("hidden-desktop.bmp"), file).unwrap();
        }
        pixels
    }
}

/// 一啟動就留下檔案的「App」。
fn app(temp: &TempFolder, name: &str) -> (PathBuf, PathBuf) {
    let (script, mark) = (temp.file(&format!("{name}.cmd")), temp.file(&format!("{name}.txt")));
    std::fs::write(&script, format!("@echo x>>\"%~dp0{name}.txt\"\r\n")).unwrap();
    (script, mark)
}

const FAN: &str = "TaskbarPop.Fan";
const MENU: &str = "#32768";
const LABEL: &str = "TaskbarPop.DragLabel";

#[test]
fn resident_opens_and_closes_groups_and_launches_apps() {
    let temp = TempFolder::new();
    let (first, first_mark) = app(&temp, "first");
    let (second, second_mark) = app(&temp, "second");
    let item = |name: &str, path: &Path| format!(r#"{{"name":"{name}","path":"{}"}}"#, path.display().to_string().replace('\\', "/"));
    let items = [item("甲", &first), item("乙", &second), item("丙", Path::new("C:/Windows/explorer.exe"))].join(",");
    std::fs::write(
        temp.file("groups.json"),
        format!(r#"{{"groups":[{{"id":"dev","name":"開發","items":[{items}]}},{{"id":"chat","name":"聊天","items":[{}]}}]}}"#, item("丁", &first)),
    )
    .unwrap();
    // 這個程式裡只有這一個測試。自訂的資料夾有自己的名稱，不會碰到使用者正在用的那一份，也不放右下角的圖示。
    unsafe {
        std::env::set_var("TASKBARPOP_HOME", temp.path());
    }
    let desktop = Desktop::new();

    // 還沒有執行時也能結束。
    assert_eq!(desktop.run("--exit"), 0);
    let resident = desktop.start("--background");
    sleep(Duration::from_secs(1));
    assert!(!resident.has_exited());
    println!("閒置 {:.1} MB", resident.private_mb());

    // 展開：輔助工具讀得到標題與每個 App。
    let clicked = Instant::now();
    assert_eq!(desktop.run("--group dev"), 0);
    let fan = desktop.wait_for(FAN);
    println!("點擊到出現 {:?}", clicked.elapsed());
    let mut owner = 0;
    unsafe { GetWindowThreadProcessId(fan, Some(&mut owner)) };
    assert_eq!(owner, resident.id);
    sleep(Duration::from_millis(900));
    let items = desktop.children(fan);
    let names: Vec<String> = items.iter().map(name).collect();
    assert_eq!(names, ["甲", "乙", "丙"]);
    assert!(items.iter().all(|item| unsafe { item.CurrentControlType() }.unwrap() == UIA_ButtonControlTypeId));
    assert_eq!(name(&desktop.element(fan)), "TaskbarPop - 開發");
    assert!(picture(fan).iter().filter(|&&pixel| pixel >> 24 == 0xFF).count() > 1000, "畫面上有東西");

    // 展開的視窗登記了接收拖曳；跨程序拿不到接收的那一端，放下檔案由 fan_window 的測試檢查。
    until("登記接收拖曳", || (!unsafe { GetPropW(fan, w!("OleDropTargetInterface")) }.is_invalid()).then_some(()));

    // 鍵盤：左右移動焦點，並循環。
    assert_eq!(focused(&items), None);
    for (pressed, expected) in [(VK_RIGHT, 0), (VK_RIGHT, 1), (VK_LEFT, 0), (VK_LEFT, 2), (VK_TAB, 0)] {
        key(fan, pressed);
        until("焦點移動", || (focused(&items) == Some(expected)).then_some(()));
    }

    // 拖圖示：按 Esc 與放在外面都不改，也不收合。
    let groups = temp.file("groups.json");
    let original = std::fs::read(&groups).unwrap();
    let (first_at, last_at) = (middle(fan, &items[0]), middle(fan, &items[2]));
    drag(fan, first_at, last_at);
    desktop.wait_for(LABEL);
    key(fan, VK_ESCAPE);
    desktop.wait_until_gone(LABEL);
    post(fan, WM_LBUTTONUP, 0, last_at);
    drag(fan, first_at, last_at);
    desktop.wait_for(LABEL);
    const OUTSIDE: isize = 0xFC00_FC00;
    post(fan, WM_LBUTTONUP, 0, OUTSIDE);
    desktop.wait_until_gone(LABEL);
    sleep(Duration::from_millis(300));
    assert_eq!(desktop.visible_window(FAN), Some(fan), "沒有收合，也沒有換成新的視窗");
    assert_eq!(std::fs::read(&groups).unwrap(), original);

    // 放在別的位置：存成新的順序，群組留著；再拖回來就和原本一樣。
    let mut fan = fan;
    for (from, to, expected) in [(0, 2, ["乙", "丙", "甲"]), (2, 0, ["甲", "乙", "丙"])] {
        let items = desktop.children(fan);
        let (start, end) = (middle(fan, &items[from]), middle(fan, &items[to]));
        drag(fan, start, end);
        desktop.wait_for(LABEL);
        post(fan, WM_LBUTTONUP, 0, end);
        until("存成新的順序", || (saved_names(&groups) == expected).then_some(()));
        fan = until("換成新的視窗", || desktop.visible_window(FAN).filter(|&window| window != fan));
        until("說明消失", || desktop.visible_window(LABEL).is_none().then_some(()));
        let names: Vec<String> = desktop.children(fan).iter().map(name).collect();
        assert_eq!(names, expected);
    }
    assert!(!first_mark.exists() && !second_mark.exists(), "拖曳不會啟動 App");
    let items = desktop.children(fan);

    // 右鍵選單：收到新的要求時會收起來。再點一次同一個群組是收合。
    let at = middle(fan, &items[1]);
    post(fan, WM_RBUTTONDOWN, 0, at);
    post(fan, WM_RBUTTONUP, 0, at);
    let menu = desktop.wait_for(MENU);
    let labels: Vec<String> = desktop.children(menu).iter().map(name).collect();
    println!("選單 {labels:?}");
    assert!(labels.len() >= 4, "{labels:?}");
    assert_eq!(desktop.run("--group dev"), 0);
    desktop.wait_until_gone(MENU);
    desktop.wait_until_gone(FAN);

    // 滑鼠左鍵啟動 App 並收合。
    assert_eq!(desktop.run("--group dev"), 0);
    let fan = desktop.wait_for(FAN);
    sleep(Duration::from_millis(900));
    let items = desktop.children(fan);
    let at = middle(fan, &items[1]);
    for message in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
        post(fan, message, 0, at);
    }
    until("乙啟動", || second_mark.exists().then_some(()));
    desktop.wait_until_gone(FAN);
    assert!(!first_mark.exists());

    // 輔助工具按下按鈕；換群組時舊的收合、新的展開。
    assert_eq!(desktop.run("--group dev"), 0);
    let old = desktop.wait_for(FAN);
    sleep(Duration::from_millis(300));
    assert_eq!(desktop.run("--group chat"), 0);
    until("舊的群組關閉", || (!unsafe { IsWindow(Some(old)) }.as_bool()).then_some(()));
    let fan = desktop.wait_for(FAN);
    assert_eq!(name(&desktop.element(fan)), "TaskbarPop - 聊天");
    let invoke: IUIAutomationInvokePattern = unsafe { desktop.children(fan)[0].GetCurrentPatternAs(UIA_InvokePatternId) }.unwrap();
    unsafe { invoke.Invoke() }.unwrap();
    until("丁啟動", || first_mark.exists().then_some(()));
    desktop.wait_until_gone(FAN);

    // 反覆展開收合，記憶體不會一直增加。
    let before = resident.private_mb();
    for _ in 0..10 {
        for expected in [true, false] {
            assert_eq!(desktop.run("--group dev"), 0);
            until("展開或收合", || (desktop.visible_window(FAN).is_some() == expected).then_some(()));
        }
    }
    sleep(Duration::from_millis(500));
    println!("展開 10 次：{before:.1} → {:.1} MB", resident.private_mb());
    assert!(resident.private_mb() < before + 5.0);

    let trouble = std::fs::read_to_string(temp.file("error.log")).unwrap_or_default();
    assert_eq!(trouble, "");
    assert_eq!(desktop.run("--exit"), 0);
    assert!(resident.has_exited(), "--exit 等到程式真的結束才回來");
}
