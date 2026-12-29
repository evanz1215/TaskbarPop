# TaskbarPop 規格

設定視窗、動畫手感、主題、空的群組、備份、開機啟動與「顯示在工作列」是後來加的，規格在 `docs/settings-spec.md`；兩份不同時以那份為準，下面有改到的地方都有註明。

介面有 9 種語言，規格在 `docs/i18n-spec.md`。這份文件裡寫的都是繁體中文的文字。

## 專案

- Rust，cargo workspace，`crates` 底下六個套件：`core`（資料、版面與動畫的計算、文字，不碰畫面）、`pop`（畫展開的群組）、`shell`（捷徑、圖示、工作列、視窗等 Windows 功能）、`update`（自動更新）、`app`（常駐程式）、`settings`（設定視窗）。
- 兩個執行檔：`TaskbarPop.exe` 是常駐程式，也收所有的命令列；`TaskbarPopSettings.exe` 是設定視窗，由前者啟動。設定視窗用的 GPUI Kit 很大，分開才不會占用常駐程式的記憶體。兩者的清單檔都宣告 PerMonitorV2。
- 測試和程式放在一起，用 `cargo test`。設定視窗的整體測試不開真的視窗；`crates/app/tests/hidden_desktop.rs` 在看不見的桌面執行真的程式。
- 版本號只寫在 `Cargo.toml` 的 `workspace.package`，執行檔與安裝檔共用。
- 常駐程式只用微軟的 `windows` 與 `windows-core`，設定視窗另外用 `gpui-kit`，版本都固定。圖片、簽章、連網路與 JSON 用 Windows 內建的功能或自己寫。做安裝檔用的 Inno Setup 由 `scripts/pack.ps1` 下載，不加進專案。
- 使用者看得到的文字放在 `crates/core/locales`，每種語言一個 JSON 檔，程式從 `texts.rs` 取用（見 `docs/i18n-spec.md`）；程式碼識別字用英文；註解只寫看不出來的原因。
- 測試斷言比對具體值，不用只驗非空的斷言。

## 使用者資料夾

`%USERPROFILE%\.taskbarpop`；環境變數 `TASKBARPOP_HOME` 有值時改用它（測試一律用暫存資料夾，不碰真的使用者資料夾）。
內容：`groups.json`、`settings.json`、`shortcuts\<群組名稱>.lnk`、`shortcuts\TaskbarPop 設定.lnk`（檔名跟著語言，英文是 `TaskbarPop Settings.lnk`）、`icons\<id>.ico`、`custom-icons\`（自訂的圖示）、`backups\`、`app\`（發佈的執行檔）、`updates\`（見「自動更新」）、`error.log`。安裝檔正在換檔案或沒有裝完時，另外有 `app-old\`（見「安裝檔」）。用「顯示在工作列」釘選的群組，在開始功能表的 `TaskbarPop` 資料夾另外有一個捷徑。

## Core

### GroupConfig
```json
{ "groups": [ { "id": "dev", "name": "開發", "items": [
  { "name": "VS Code", "appId": "Microsoft.VisualStudioCode" },
  { "name": "My App", "path": "C:\\...\\x.lnk" } ] } ] }
```
- 允許註解與結尾逗號，屬性名不分大小寫，UTF-8 有無 BOM 都可以。
- 解析設定檔不會失敗，結果是群組與錯誤清單；有任何錯誤時仍包含沒有問題的群組。
- 錯誤訊息（逐字）：
  - 語法：`groups.json 第 {行} 行第 {欄} 個字附近的格式有誤。`（1 起算）
  - 缺 groups：`groups.json 裡沒有 groups 清單。`
  - id 不合 `^[a-z0-9-]{1,32}$`：`第 {n} 個群組的 id「{id}」不能用，只能是小寫英數字和連字號，最多 32 個字。`
  - id 重複：`群組 id「{id}」重複了，只會使用第一個。`
  - 沒名稱：用 id 當名稱，不算錯誤。
  - 沒有可用項目：`群組「{name}」裡沒有可以用的 App。`（該群組不納入）；`"items": []` 是空的群組，不算錯誤，也不會展開
  - 超過 12 個：`群組「{name}」最多放 12 個 App，後面的不會顯示。`（取前 12 個）
  - 項目沒有 appId 也沒有 path：`群組「{name}」的「{項目名稱}」沒有填 appId 或 path。`（跳過該項；項目沒名稱時顯示 `第 {n} 個項目`）
  - 兩者都有時用 appId。path 支援環境變數展開，可為檔案、資料夾、.lnk 或網址。
- 群組名稱會當檔名：另提供把檔名不允許的字元換成 `_` 的方法；兩個群組換完同名時加上 ` (id)`。

### PopSettings
`settings.json`：`{ "style": "circle", "feel": "soft", "theme": "system", "language": "system", "whenRunning": "switch", "autoUpdate": "on" }`，`style` 為 `circle`／`fan`／`bare`，`feel` 為 `smooth`／`soft`／`bouncy`，`theme` 為 `system`／`light`／`dark`，`language` 為 `system` 或 9 種語言之一（值見 `docs/i18n-spec.md`），`whenRunning` 為 `switch`／`launch`（見「開著的 App」），`autoUpdate` 為 `on`／`off`（見「自動更新」）。檔案不存在、壞掉、值不認得 → `circle`、`soft`、`system`、`system`、`switch` 與 `on`，六欄各自判斷，不丟例外。儲存用先寫暫存檔再取代，只改自己那一欄，其他內容不動。

### FanLayout（純函式，單位 DIP）
輸入：項目數 1..12、圖示中心 X、工作區左右邊界、項目直徑 58。輸出：每個項目中心相對「圖示中心 X、工作列上緣 Y」的位置（Y 向上為負）、每圈的弧（圓心、半徑、起迄角，供扇形底板用）、整體外框。
- 一圈最多 6 個，R 為 132，圓心在工作列上緣往上 18，相鄰弦長 68，左右對稱，順序由左到右。
- 7 個以上分兩圈：內圈 R 132 放 `floor(n/2)` 但至多 5 個，其餘放外圈；外圈 R 206、弦長 68。
- 項目最低點不得低於工作列上緣；相鄰項目中心距離至少 62（含不同圈之間）。放不下時調整的是該圈個數分配或半徑，不縮小項目。
- 太靠左右邊界時整組水平平移，讓外框（項目半徑加 11 的留白）留在工作區內；平移只影響目標位置，彈出起點仍是圖示中心。

### PopSpring（純函式）
- W 為 17，使用欠阻尼公式（見 `Core/PopSpring`）；t ≤ 0 回 0，結束時強制等於 1。阻尼與開啟全長依手感：絲滑 1、700ms（用臨界阻尼公式），絲滑微彈 0.74、620ms，Q 彈 0.52、950ms。
- 圓形底與只有圖示：第 k 個延遲 `|k - (n-1)/2| × 16ms`，Y 用 spring(t-d)，X 用 spring((t-d)×0.9)，縮放 0.35 + 0.65×Y 進度；不透明度在 50ms 內到 1。
- 扇形底板：底板與項目共用 spring(t)、無延遲，都以圖示中心為原點縮放（底板最小 0.02）。
- 收合 210ms：`easeIn(u) = u²(2.2u − 1.2)`，由目前的位置與縮放走到圖示中心；最後 20% 淡出。

### 再點同一個圖示（`gate.rs`，時間由參數傳入）
展開中按到同一個工作列圖示時，視窗會先因失焦而收合，接著才收到開啟要求；這個要求要當成「收合」而不是重開。
- 因失焦而收合時記下群組、時間與游標是不是在自己的按鈕上；同群組、當時游標在自己的按鈕上、1000ms 內的開啟要求不開，只算一次；其餘照常打開。

## Shell

- App 的圖示（`shell_icon.rs`）：`SHCreateItemFromParsingName` + `IShellItemImageFactory.GetImage`（SIIGBF_ICONONLY 0x4）取 96px 以上 32 位元含透明圖，appId 用 `shell:AppsFolder\{appId}`；HBITMAP 要釋放。失敗時用內建的通用圖示（用向量畫的方框）。網址項目用通用圖示；用設定視窗的「加入網站…」加入時會試著抓網站的圖示，存成自訂的圖示，見 `docs/settings-spec.md` 的「加入網站面板」。
- 淺色圖示的判斷：縮成 24×24，alpha > 60 的像素中亮度 < 190 的比例 < 4%。
- 啟動 App（`launcher.rs`）：ShellExecute，用系統管理員身分時動詞是 `runas`；使用者在 Windows 的確認選「否」時不顯示訊息；失敗時的訊息是 `打不開「{name}」：{原因}`。
- 群組的圖示（`group_icon.rs`）：256、64、48、40、32、24、20、16 的多尺寸 .ico（PNG 編碼）；深色圓角底（#2C2C2C，1px #4A4A4A 邊）加前四個 App 的 2×2 圖示。一到三個時照順序填格。群組有自訂圖示時只畫那張圖，沒有底板。檔案最後面接一段記號（`TaskbarPop group icon`），解除安裝時用來分辨。
- 自訂的圖示（`custom_icons.rs`）：使用者自己選的圖示，畫成 256×256 的 PNG 存在 `custom-icons`，每次都用新的檔名，所以再選一次同一張圖也會重新整理各處的圖示。
  - 不是正方形的圖完整置中，其餘透明；照片依 EXIF 的方向轉正；`.ico` 用最大的一張。`.exe`、`.lnk`、`.url` 用 Windows 顯示的圖示。
  - `groups.json` 的群組與項目各有一個選填的 `icon`，只能是檔名（英數字與連字號，加上 `.png`），其他的都當成沒寫。
  - 檔案不見或壞掉時，App 用原本的圖示，群組用前四個 App 拼成的圖示，不顯示錯誤。
  - 換掉或恢復後不刪除舊的圖片，備份的 `groups.json` 可能還會用到。
- 項目還在不在（`presence.rs`）：設定視窗用它標出找不到的項目（見 `docs/settings-spec.md` 的「群組頁」），結果是「在、找不到、沒有檢查」三種。常駐程式不檢查，展開與啟動都和以前一樣。要在 STA 的背景執行緒呼叫。
  - `appId`：用和啟動時相同的名稱 `shell:AppsFolder\{appId}` 問 Shell（`SHCreateItemFromParsingName`）。錯誤是找不到檔案（0x80070002）或找不到路徑才算找不到；其他錯誤不能確定，算沒有檢查。
  - `path`：只檢查本機磁碟上的完整路徑，也就是 `X:\` 或 `X:/` 開頭，而且 `GetDriveTypeW` 回報是抽取式、固定或記憶體磁碟。檔案與資料夾都算在。錯誤是找不到檔案或找不到路徑才算找不到；沒有權限、裝置還沒準備好等其他錯誤算沒有檢查。
  - 不檢查的：網址、只有檔名或相對路徑、網路位置（`\\server\…` 與網路磁碟機）、光碟機、不存在的磁碟機。這些可能只是現在連不到，所以不標記。
- 捷徑（`shortcuts.rs`）：IShellLink + IPersistFile + IPropertyStore，目標為指定的 exe，參數 `--group <id>`，設定圖示、工作資料夾與 `PKEY_AppUserModel_ID`（{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, 5）為 `TaskbarPop.Group.<id>`。只覆寫自己產生的檔案：重建時移除 `shortcuts` 中參數為 `--group` 且目標為 TaskbarPop.exe、但群組已不存在的捷徑，其他檔案不動。

## UI

- 找工作列上的按鈕（`taskbar.rs`）：在 `Shell_TrayWnd` 與 `Shell_SecondaryTrayWnd` 下用 UI Automation 找 ClassName `Taskbar.TaskListButtonAutomationPeer` 且 AutomationId 為 `Appid: TaskbarPop.Group.<id>` 的按鈕；多個時取離游標最近的。找不到或逾時 400ms → 用游標位置，工作列上緣取該螢幕工作區下緣。座標是實體像素，要依該螢幕 DPI 換算。只處理底部工作列。
- 展開視窗（`fan_window.rs`）：無邊框、透明、在最上層、不在工作列出現，標題 為 `TaskbarPop - {群組名稱}`。視窗下緣對齊工作列上緣，讓項目從工作列後方冒出。輔助工具看到的項目是按鈕，名稱是設定檔的名稱，ItemStatus 在 App 開著時是 `執行中`（跟著語言），沒開時是空的；停留提示顯示時是排在最後的一段文字。
- 視窗是分層視窗，每一格由 CPU 畫好再交給 Windows。動畫依實際經過時間計算，跟著螢幕更新的時間畫。陰影與圖示預先畫成點陣圖，動畫中只搬動與縮放。
- 系統關閉動畫（`SPI_GETCLIENTAREAANIMATION`）時直接顯示與關閉。
- 收合條件：失焦、Esc、點 App、同圖示再點、開啟別的群組。展開途中收合從當下位置折返。若視窗沒拿到焦點，展開期間每 30ms 檢查滑鼠按鍵，在視窗項目外按下就收合。
- 鍵盤：左右鍵移動、Enter 等於點選、Esc 收合；用鍵盤時要看得到焦點框。
- 三種風格的尺寸如下，顏色見 `UI/PopTheme`：圓形底 58 圓、圖示 32；扇形底板寬 56、圖示 32；只有圖示 42。深淺色照 `settings.json` 的主題：`light`、`dark` 直接決定，`system` 才跟 `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` 的 `SystemUsesLightTheme`；強調色不管哪個主題都用系統強調色。白色圖示在淺色模式的圓形底與扇形底板上改用深色圓底。滑過顯示名稱並放大圖示 1.12。
- 右鍵：選單有「圓形底／扇形底板／只有圖示」（目前的打勾），選了立即以新風格重畫並存檔；分隔線下面的「設定…」會收合並打開設定視窗。在開著的 App 上打開時，最上面另有「開新視窗」（見「開著的 App」），可以用系統管理員身分的 App 再多兩項（見「系統管理員身分」）。選單開著時不能因失焦而收合視窗。
- 中鍵：在同一個項目上按下又放開，就照常啟動並收合，不管 App 有沒有開著；在別的項目上放開不算，已經在收合時不理會。在項目外按下就收合，和左鍵、右鍵相同。
- 記錄每次動畫的畫面間隔，環境變數 `TASKBARPOP_TRACE=1` 時附加到 `trace.log`：開啟耗時、畫面數、間隔中位數、p95、螢幕更新週期。

## 開著的 App

開著的 App 下面有一個小點，點了就把它的視窗叫到最前面，不再啟動一次。視窗與 App 的比對、挑選規則在 `Core/WindowMatch`，列視窗在 `Shell/OpenWindows`，切換在 `Shell/WindowSwitcher`。只讀視窗的識別碼、執行檔路徑與狀態，不讀標題。

- 點群組時，查詢視窗和找工作列按鈕同時在背景開始，展開不等查詢；結果晚到時小點直接出現，已經在收合就不理會。點的時候還沒有結果，就照沒有開著處理。查詢失敗時當作都沒開，原因寫進 `error.log`。
- 項目的識別碼和圖示一樣先查好並暫存，groups.json 變了才重查；視窗每次展開都重新列。預演不畫小點。
- 沒查到的項目（Shell 找不到的 appId、讀不到的捷徑）可能只是暫時的，例如網路連不上，所以在閒置時重查，查到就換掉暫存的。展開時不重查也不等它，直接用暫存的結果，免得一個連不上的捷徑拖慢整組的小點。
- 路徑不合法的項目（含空字元，或超過 Windows 的長度上限）當作對不到任何視窗，不重查，也不影響其他項目。
- 小點只在展開時決定，展開後才開或才關的 App 要下次展開才對。
- 算開著的視窗：會出現在工作列上的。看得到，而且不是工具視窗、不能啟用的視窗或有擁有者的視窗，除非 App 自己要求放上工作列。被 Windows 隱藏的（cloak 為 2）要有虛擬桌面編號才算，也就是在別的虛擬桌面；沒有編號的是 App 關閉後留下的。App 自己隱藏的不算。所以縮到右下角、沒有視窗的 App 沒有小點，點了照常啟動。
- 視窗的識別碼用工作列自己的判斷方式（`IApplicationResolver`）。它不是正式的 API，不能用時改用視窗自己設定的識別碼，再來是套件的識別碼。識別碼開頭是 `{GUID}\` 的已知資料夾時，換成實際路徑再比。
- 視窗屬於哪個項目，依序看，對到就停，都不分大小寫：
  1. 視窗的識別碼等於項目的識別碼。
  2. 項目的啟動目標不帶參數，而且視窗的識別碼等於那個目標的路徑。
  3. 項目是 `.exe`，或不帶參數、指向 `.exe` 的捷徑時，視窗的執行檔等於那個路徑。appId 項目不比執行檔，否則 Edge 的網頁 App 會被當成 Edge；只有查不到視窗的識別碼時才比。
- 啟動目標帶參數的項目（例如遊戲啟動器）只比識別碼，因為好幾個項目可能共用同一個執行檔。檔案、資料夾與網址對不到任何視窗，照常開啟。
- 有好幾個視窗時：由前到後第一個不是置頂、也不是最小化的視窗，當成最前面的視窗（點群組時前景已經是工作列，不能用前景視窗判斷）。它不屬於這個 App 時，選這個 App 排在最前的，也就是最近用的；它就是這個 App 的時，選這個 App 其他視窗裡排最後的，所以連點會輪流換，沒有別的就還是它。
- 切換：最小化的先還原，最多等 0.5 秒；系統管理員身分的視窗不接受 `ShowWindowAsync`，改送 `WM_SYSCOMMAND` 的 `SC_RESTORE`；視窗被自己的對話框擋住時，叫出來的是對話框。要在使用者點選的當下做，展開的視窗還在前景時 Windows 才允許。視窗已經關掉、還原不了或 Windows 不允許時，改成照常啟動。
- 照常啟動，不切換：按住 Shift 點、用滑鼠中鍵點、從右鍵選單選「開新視窗」，或 `whenRunning` 是 `launch`。`launch` 時小點照樣顯示，Shift 沒有作用。只允許開一份的 App 再啟動時會做什麼，由它自己決定。
- 「開新視窗」與停留提示只在直接點會切換視窗時才有，也就是有小點而且 `whenRunning` 是 `switch`：
  - 「開新視窗」在右鍵選單最上面，右邊寫「Shift + 點選」，下面一條分隔線（中間可能有系統管理員身分的項目）；用鍵盤打開選單也有。有沒有這一項在選單打開前決定，打開後小點才出現的要下次打開才有。選了就啟動並收合；選單收起時視窗已經因失焦先開始收合的，照樣啟動。
  - 滑鼠停在 App 上 0.5 秒後，整組圖示的正上方多一行「按住 Shift 點可開新視窗」，不擋滑鼠，也不蓋到名稱與圖示。離開、換到別的 App 或收合就消失，換到別的 App 重新計時；停留後小點才出現的，那時就顯示。用鍵盤選到時不出現，寬度放不下時也不顯示。
- 小點在項目中心下方，半徑 2；圓形底與扇形底板是 21，只有圖示是 26，不碰到放大的圖示與鍵盤的焦點框。設定視窗的預覽不畫小點。

## 系統管理員身分

- 右鍵選單在「開新視窗」下面、分隔線上面多兩項：`以系統管理員身分執行`（只有這一次，不管有沒有開著都啟動）與可以打勾的 `永遠以系統管理員身分執行`。已經是「永遠」時只留後面那一項。
- 「永遠」存在 `groups.json` 項目的 `"admin": true`，每個 App 分開；沒有這一欄或不是 `true` 就是一般身分，關掉時刪掉這一欄。從選單改的時候重新讀檔，用 appId 或 path 找項目，照設定視窗的方式備份與存檔。設定檔有錯、找不到項目或存不成時顯示原因，勾選不變。改了之後不收合，馬上有作用。
- 「永遠」的 App 不管用什麼方式啟動都用系統管理員身分；已經開著時照樣切換，不管那個視窗是什麼身分，也不重開。
- 要不要跳出 Windows 的確認由電腦的設定決定，程式不繞過，也不用排程工作這類方法避開。
- 只有可以用系統管理員身分啟動的項目才有這兩項；已經是「永遠」的一定有，才能取消。和項目的身分一起在背景查好（`open_windows.rs`），不去問 Shell 的右鍵選單，因為會載入別的程式的外掛：
  - 路徑是 `.exe`、`.com`、`.bat`、`.cmd`、`.msc`，或指向這些檔案的捷徑：可以。資料夾、網址與其他檔案：不行。
  - appId 看 `System.AppUserModel.HostEnvironment`：1（一般的商店 App）不行，2（包成商店 App 的桌面程式）可以，其他的看啟動目標的副檔名。

## 執行方式

- 進入點先處理命令列。`--group <id>`：連具名管道（名稱含使用者 SID，只允許目前使用者），先 `AllowSetForegroundWindow` 給常駐程序再送出；連不到就自己成為常駐並直接展開。兩份同時啟動時以 Mutex 決定，輸的改當用戶端。
- 沒有參數：使用者打開 TaskbarPop。沒有 groups.json 時顯示歡迎畫面，已經有的話確定常駐程式在執行並打開設定視窗，見 `docs/settings-spec.md` 的「歡迎畫面」。
- `--install`：沒有 groups.json 時寫入全部的建議群組（見「建議的群組」，名稱用當時的語言）；沒有畫面可以勾選，所以只找到一個 App 的也寫入。接著產生圖示與捷徑，用檔案總管打開 `shortcuts`，`--no-open` 可不開檔案總管。列不出已安裝的 App 時算失敗，不寫入 groups.json。給手動改 groups.json 的人更新捷徑用。
- `--exit`：請常駐程式與設定視窗結束，等它們真的結束才回來。
- `--after-install`：安裝檔複製完檔案後呼叫。有 groups.json 時更新圖示與捷徑，做法和 `--install` 相同；沒有時不產生任何檔案。不開檔案總管，也不顯示訊息：失敗與 groups.json 的格式錯誤都寫進 `error.log`，結束碼一律 0。設定有錯時捷徑的處理和 `--install` 相同，不移除任何捷徑。
- `--desktop-shortcut`：安裝最後一頁勾選桌面捷徑時呼叫。在桌面寫 `TaskbarPop.lnk`，內容和開始功能表的 `TaskbarPop` 相同；指向別的 `TaskbarPop.exe` 的直接換掉，同名的檔案不是 TaskbarPop 的捷徑時不覆寫，算失敗。桌面的位置向 Windows 查；設定了 `TASKBARPOP_HOME` 時改放在那個資料夾的 `desktop`，不碰真的桌面。不顯示訊息，失敗寫進 `error.log`，結束碼 1。
- `--before-uninstall`：解除安裝刪除檔案前呼叫。先做和 `--exit` 相同的事，結束不了就回 1，什麼都不移除；結束後才清掉自己產生的東西（見「安裝檔」），其中一樣清不掉時其他的照樣清，結束碼仍是 0，所以 1 只代表程式結束不了。不顯示訊息，原因都寫進 `error.log`。這三個指令只給安裝檔用，不列在用法說明裡。
- `--settings [群組 id]`：打開設定視窗，和常駐程式是不同的程序，只會有一份。`--background`：成為常駐程式並預先載入圖示，不顯示視窗，開機自動啟動時使用。
- 常駐程式啟動後預先載入圖示，並先找一次工作列；每次開啟時若 groups.json 的修改時間變了就重新載入。設定有錯時顯示一次訊息視窗，列出所有錯誤，仍可用的群組照常運作。
- 要成為常駐程式或設定視窗的那一份，發現安裝檔正在換檔案（看得到它的互斥鎖，而且有 `app-old`）時，不顯示任何東西直接結束，才不會占用正在換的檔案。只送出要求的那條路不多做這個檢查。
- 具名管道另外收三種更新的要求：檢查、立即更新、取消，由設定視窗送出。
- 未處理例外寫進 `error.log`，不讓常駐程式直接消失。
- README：預設英文，其他 8 種語言在 `docs/readme`。內容是安裝、更新（預設會連到 GitHub，以及怎麼關掉）、釘選、改群組（含怎麼查 appId：`Get-StartApps`）、切換風格、移除。開發說明在 `docs/development.md`（英文）與 `docs/development.zh-Hant.md`。

## 補充

- 12 個 App 排成內圈 5、外圈 7；「一圈最多 6 個」只適用單圈。
- 扇形底板不管幾圈，寬都是 56，圖示上下各留 12；滑過的亮圓直徑 48，用鍵盤選到的外框也在底板裡；兩圈之間的縫另外用底板的顏色補滿。
- 使用者在 UAC 視窗按「否」（錯誤碼 1223）時不顯示「打不開」訊息；其他啟動失敗要讓使用者看得到訊息。
- 實測時不要點會開出使用者 App 的項目；用暫存設定檔放無害的項目（例如 `path` 指向暫存資料夾裡的 .cmd，寫一個標記檔）證明點擊會啟動。不要對別的程式送按鍵或滑鼠點擊；要模擬操作時優先用 UI Automation 的 Invoke。
- `Rebuild` 前若 `GroupConfig.Errors` 不是空的，照樣為有效群組產生捷徑，但不移除任何既有捷徑。群組改名後，移除同一 id 的舊檔名捷徑。重建圖示後呼叫 `SHChangeNotify` 讓圖示更新。
- 動畫暖機：展開與收合開始移動前，先連續做幾格「真的有變化但看不出來」的畫面更新（例如某個元素的不透明度在 0.999 與 1 之間切換），等連續 3 個間隔都不超過更新週期的 1.5 倍才開始計時移動，最多等 60ms 就開始。暖機的格不計入動畫的畫面間隔，但暖機時間要另外記在 trace.log；開啟耗時算到第一格真正移動為止。靜止展開時不持續要求畫面更新，閒置不耗 CPU。
- 每一格等 Windows 的合成時脈（`DCompositionWaitForCompositorClock`，Windows 11 才有），間隔比 `DwmFlush` 平均。時脈到了之後再過 3ms（更新率很高時是半個更新週期）才畫並送出：一到就送會剛好碰上 Windows 收集畫面的時候，螢幕上反而會漏更新。沒有合成時脈時用 `DwmFlush`。負責動畫的執行緒優先權是最高（`THREAD_PRIORITY_HIGHEST`）。
- 流暢度的量測：每種風格展開、展開後收合、展開約 180ms 就中斷的收合各至少 5 次，用 Release 建置的 TaskbarPop.exe 執行；每次的 p95 都列出來。中斷的那段展開不到 25 格，不單獨判定。
- `AppLauncher` 直接用錯誤碼 1223 判斷使用者取消，回傳值要能分辨「成功」「使用者取消」「失敗訊息」，不要比對訊息文字。
- 預先暖機：常駐程式啟動後（包括由第一次點擊啟動、該次收合之後），在看不見、不搶焦點、不影響使用者的情況下完整跑過一次展開與收合，讓程式碼先編譯、圖示先載入、UI Automation 先連上。目標是之後第一次展開的開頭不再有一格 16ms 以上的停頓。暖機期間收到開啟要求時立刻讓路。
- 反應時間：從用戶端程序啟動（程序建立時間）算到第一格真正移動，10 次的中位數要在 300ms 以內，數字全部列出。用戶端把自己的程序建立時間傳給常駐程式，記在 trace.log。
- 實測時管道與 Mutex 名稱要跟 `TASKBARPOP_HOME` 有關（例如加上路徑的雜湊），暫存環境的測試才不會碰到使用者正式在跑的那一份。
- 量測腳本約一分半鐘內要跑完；互不相依的檢查可以同時跑，但量測動畫流暢度或反應時間時不要同時跑別的工作，以免數字失真。
- 「展開開頭不再有 16ms 以上停頓」改為觀察值：照樣記錄與列出，但不判定通過或失敗。流暢度以 p95 不超過更新週期 1.5 倍判定，`scripts/verify.ps1` 要對每次展開與收合檢查這一項。
- 切換視窗的檢查用 `scripts/verify.ps1` 自己編譯的小程式，不碰使用者的 App：它開兩個視窗；由群組啟動時不開視窗，只記下一次。依序看小點與 ItemStatus、滑鼠點、按 Enter 換到另一個視窗、還原最小化的視窗、按住 Shift 點、中鍵點、右鍵選單的「開新視窗」、停留提示、`whenRunning` 為 `launch`。展開的視窗在前景、滑鼠要點的位置也確定是它，才送出按鍵、點擊與滑鼠移動；Shift 在收合後一定放開，滑鼠每次都移回原位。

## 建議的群組

`Core/Suggestions`（純邏輯）：輸入已安裝的 App（`AppCatalog.List`），輸出有哪些群組、各放哪些 App、預設要不要勾選。

- 依序是下面七個群組，App 照清單的順序。每個群組先是下面這些主要的 App，之後才是多加的，所以放不下時不會擠掉主要的；多加的以 `suggestions.rs` 為準：
  - `browser` 瀏覽器：Google Chrome、Microsoft Edge、Firefox、Brave、Opera、Vivaldi
  - `chat` 通訊：LINE、Discord、Telegram、WhatsApp、Slack、Microsoft Teams、Zoom Workplace、Messenger
  - `work` 工作：Word、Excel、PowerPoint、Outlook、Outlook (classic)、OneNote、Notion、Obsidian、Adobe Acrobat
  - `media` 影音：Spotify、OBS Studio、VLC media player、iTunes、YouTube Music
  - `games` 遊戲：Steam、Epic Games Launcher、Battle.net、Ubisoft Connect、EA
  - `dev` 開發：Visual Studio Code、終端機、Visual Studio、Cursor、GitHub Desktop、Docker Desktop、Sourcetree、Navicat Premium、Navicat Premium Lite、Notepad++
  - `ai-design` AI 與設計：Claude、ChatGPT、Gemini、Muse、Figma、Pen、Canva、Adobe Photoshop、Blender
- 名稱或 appId 有一個和清單相同就算，都不分大小寫。名稱後面可以多一個版本號，例如 `Blender 5.3`、`Navicat Premium Lite 18`。所以 `Firefox Private Browsing`、`Steam Support Center`、`Visual Studio Installer` 都不算。
- 有寫 appId 的 App：Chrome `Chrome`、Edge `MSEdge`、Telegram `Telegram.TelegramDesktop`、VS Code `Microsoft.VisualStudioCode`、終端機 `Microsoft.WindowsTerminal_8wekyb3d8bbwe!App`、Claude `Claude_pzs8sxrjxfjjc!Claude`、ChatGPT `OpenAI.Codex_2p2nqsd0c76g0!App`、Gemini `com.google.gemini.windows`、Muse `Facebook.Muse_8xx8rvfyw5nnt!App`、Figma `com.squirrel.Figma.Figma`、Pen `electron.app.Pen`。終端機的名稱跟著 Windows 的語言，只看 appId。
- Outlook 與 Outlook (classic)、Navicat Premium 與 Navicat Premium Lite 是不同的 App，兩個都有時都列出。
- 同一個 App 有好幾個版本時只取一個：沒有版本號的優先，例如 `Blender` 與 `Blender 5.3` 都有時取 `Blender`；都有版本號時取最新的，版本照數字比，5.10 比 5.9 新。
- 每個群組最多 12 個，取前面的。
- 兩個以上才預設勾選；只有一個時列出來但不勾選（`--install` 照樣寫入）；一個都沒有就不列。
- 群組名稱用當時的語言，App 用電腦上的名稱。

## 安裝檔

- `scripts/pack.ps1`：先建置兩個執行檔（win-x64，C 執行階段包在裡面），再用 Inno Setup 編譯 `scripts/setup.iss`，產生 `artifacts\TaskbarPop-Setup-<版本>.exe`，不超過 15 MB。編譯器取自 NuGet 的 `Tools.InnoSetup`，版本與雜湊寫在腳本裡，只放在 `artifacts`。`-Version` 可以改版本號，`-Test` 做測試版，`-Output` 換位置。做完安裝檔再簽出 `TaskbarPop-update.json`，見「自動更新」。
- 裝好的 `app\licenses` 有 TaskbarPop 與所有用到的套件的授權聲明（`scripts/licenses.ps1` 收集），缺任何一份就不製作安裝檔。執行檔裡的原始碼路徑一律換掉，不會帶到建置的人電腦上的路徑。
- 不需要系統管理員，固定裝到 `%USERPROFILE%\.taskbarpop\app`，不問位置。支援 64 位元的 Windows 11 與 Windows 10 22H2（組建 19045），工作列要放在螢幕底部。安裝時不跳出選擇語言的視窗，每次都照現在 Windows 的語言，9 種和介面相同，都不符合時用英文。從雙擊到裝完最多按兩下。
- 安裝：
  1. 已經有 `app` 時先留一份舊程式，見「沒有裝完時還原」。留不了（例如磁碟滿了）就停止安裝，什麼都不改。
  2. 執行檔已經存在時，用它執行 `--exit`，再等到執行檔可以寫入，最多 25 秒。只看執行檔能不能寫入，所以不管是誰啟動的、用哪個資料夾都算；程式壞掉而打不開時會直接通過。
  3. 等不到就請使用者關掉它再重試；取消或安靜模式時停止安裝，`app` 裡的檔案都不動，結束碼 7。這一次留的舊程式刪掉，TaskbarPop 已經結束的話重新在背景啟動；之前就有的 `app-old` 留著，這時不重新啟動。
  4. 複製檔案，同版本也一律覆寫。都換好之後刪掉 `app-old`，再執行 `--after-install`。`app-old` 在 10 秒內刪不掉時照常往下走，安裝檔結束前再試，見「沒有裝完時還原」。
  5. 有 groups.json 時以 `--background` 啟動。安靜模式以外，最後一頁有兩個選項：建立桌面捷徑（執行 `--desktop-shortcut`，等它結束），以及啟動 TaskbarPop。
- 沒有裝完時還原，手動升級與自動更新都一樣：
  - `app` 先複製成 `app-old.part`，複製完才改名成 `app-old`。`app-old` 存在就代表上一次沒有裝完，這時它才是完整的舊版，不再複製一次。
  - 開始換檔案之後沒有裝完，先確定程式沒有在執行，再逐檔比 SHA-256：內容不同或少掉的從 `app-old` 複製回去，多出來的刪掉，相同的不碰，所以被占用而沒有換掉的檔案不影響還原。不用改資料夾名稱的方式，裡面有檔案開著時改不了。
  - 換不回去就重試，最多 10 秒。全部相同才刪掉 `app-old`，刪不掉就重試，最多 60 秒；刪掉之後，有 groups.json 時以 `--background` 啟動舊版。仍然換不回去或刪不掉時留著 `app-old`，寫進安裝記錄。
  - 檔案都換好了，只是 `app-old` 在 10 秒內刪不掉（例如防毒軟體開著裡面的檔案）時不還原。`app-old` 還在，安裝檔照常啟動的那一份會直接結束（見「執行方式」），所以安裝檔結束前再試著刪，最多 60 秒，這時安裝畫面已經關了；刪掉之後，有 groups.json 時以 `--background` 啟動新版。仍然刪不掉時留著 `app-old`，寫進安裝記錄。
  - 換到一半斷電時沒辦法馬上還原，程式可能打不開。留著的 `app-old` 讓下一次安裝知道要修：再執行一次安裝檔就會好，這次又失敗也會換回 `app-old` 的內容。
  - 第一次安裝還沒有 `app`，不留舊程式，失敗時照 Inno Setup 的方式清掉。
- 安裝檔執行時有互斥鎖 `TaskbarPop-Setup`，測試版是 `TaskbarPop-Test-Setup`，用途見「執行方式」。
- 桌面捷徑的選項第一次出現時預設勾選，包含從沒有這個選項的版本更新；之後預設不勾，使用者刪掉的桌面捷徑才不會又出現。有沒有問過記在解除安裝的登錄裡，解除安裝後重新算。安靜安裝沒有問，不會記成問過，也不會弄丟之前記的。
- 開始功能表有一個 `TaskbarPop`，不帶參數，AppUserModelID 為 `TaskbarPop.Settings`。
- 解除安裝：使用者確認後，用相同的方式等程式結束，等不到就停止，什麼都不刪。接著執行 `--before-uninstall`，再刪除自己裝的檔案；`--before-uninstall` 失敗時仍會繼續，程式壞掉打不開時也一樣，那時不會有 `error.log`。
- `--before-uninstall` 在程式結束後會移除：
  - `shortcuts` 與開始功能表的 `TaskbarPop` 資料夾裡，目標是這個執行檔的群組與設定捷徑。其中一個刪不掉時，其他的照樣移除。
  - 桌面的 `TaskbarPop.lnk`，目標是這個執行檔時才移除；桌面上其他檔案與桌面資料夾本身都不動。
  - `icons` 裡由 `GroupIcon` 產生的圖示，看最後面的記號；1.2.0 以前的沒有記號，看尺寸與底板的顏色。都不看檔名。
  - 指向這個執行檔的開機自動啟動；設定了 `TASKBARPOP_HOME` 時不碰。
  - `updates` 裡自己產生的檔案：安裝檔、`.part`、`state.json` 與 `install.log`。`app-old` 與 `app-old.part` 由解除安裝檔刪除。
  - 清完後是空的資料夾，桌面除外。
- 解除安裝後留下：`groups.json`、`settings.json`、`custom-icons`、`backups`、`error.log`、使用者自己放的檔案，以及目標是別的位置的 `TaskbarPop.exe` 的捷徑與自動啟動。再安裝時會重新產生 `shortcuts` 的捷徑，釘選與自動啟動要自己重做。
- 測試版解除安裝的登錄和正式版分開，在「已安裝的應用程式」裡叫 `TaskbarPop (Test) <版本>`，不放開始功能表的捷徑，桌面捷徑放在 `TASKBARPOP_HOME` 的 `desktop`，沒有設定 `TASKBARPOP_HOME` 就不安裝。解除安裝時也要設定，而且安裝的位置要就是它底下的 `app`（不分大小寫，展開成完整路徑再比），否則寫進記錄後直接結束，什麼都不刪，也不執行 `TaskbarPop.exe`。實測一律用測試版，加 `/VERYSILENT /SUPPRESSMSGBOXES`。

## 自動更新

背景程式每天向 GitHub 抓一份簽過名的小檔，簽章對而且版本比較新才下載安裝檔，核對後等電腦閒置再以安靜模式執行它。程式在 `crates/update`，由常駐程式負責；設定視窗只讀狀態檔並送出要求，更新的事不自己連網路，畫面見 `docs/settings-spec.md` 的「自動更新與版本」。1.0.0 沒有這個功能，要手動更新一次。

- 有沒有更新功能：執行檔就是 `app\TaskbarPop.exe`，而且使用者資料夾是預設的位置才有。從 `bin` 執行、`TASKBARPOP_HOME` 指到別的位置時，常駐程式完全不連網路，一般頁也不顯示這兩列。設定視窗抓網站的圖示不看這個條件（見「連線」）。
- 不影響使用：連線、下載與核對都在背景執行緒，自動更新全程不顯示視窗、不搶前景。點群組的那條路（只送出要求）不載入網路元件。連不上網路不寫 `error.log`，其他意外才寫。

### 小檔與安裝檔

- 小檔在 `https://github.com/evanz1215/TaskbarPop/releases/latest/download/TaskbarPop-update.json`，安裝檔在 `releases/download/v<版本>/TaskbarPop-Setup-<版本>.exe`，不用 GitHub API。只接受 https，轉址也不能變成 http。
- 小檔的欄位是 `version`（`x.y.z`）、`size`、`sha256`（小寫十六進位）、`signature`（Base64）。最多讀 64 KB，`size` 要在 1 到 300 MB 之間。缺欄位、格式不對、簽章不符都算檢查失敗，不下載任何東西。
- 簽章用 ECDSA P-256 與 SHA-256，簽的內容是 UTF-8 的 `TaskbarPop-update-v1\n<version>\n<size>\n<sha256>`。版本也在裡面，所以不能拿舊的安裝檔冒充新版。
- 版本和執行中的程式比，去掉 `+` 後面，逐段比數字：1.10.0 比 1.9.0 新。相同或較舊都算最新版。
- 下載存成 `updates\TaskbarPop-Setup-<版本>.exe.part`，超過 `size` 就停；大小與 SHA-256 都對才改名成 `.exe`，不對就刪掉。安裝前重新驗簽章並再核對一次，核對時開著檔案不讓別人寫入，直到安裝檔啟動。

### 什麼時候做

- 常駐程式啟動 5 分鐘後開始，每分鐘看一次。距離上次成功檢查滿 24 小時，或上次的時間在未來，就檢查；失敗 1 小時後再試。
- 有新版就下載。失敗 1 小時後再試；同一版連續失敗 3 次，就等下一次 24 小時的檢查才再試。
- 下載好了，鍵盤滑鼠閒置滿 5 分鐘、沒有全螢幕程式、沒有展開的群組、設定視窗沒開時安裝。
- 計量付費網路不自動檢查也不自動下載。`autoUpdate` 是 `off` 時不自己連線，也不自動安裝。自動下載途中變成這兩種情況，就停止並刪掉 `.part`，狀態回到有新版。使用者按按鈕要求的不受這兩項限制。
- 按「取消」後，同一版等下一次 24 小時的檢查才會再自動下載。

### 安裝

- 先把狀態寫成安裝中，再用 `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=<updates>\install.log` 執行安裝檔。工作目錄指定成 `updates`，不能繼承 `app`，否則安裝檔換不掉它。
- 新的常駐程式啟動時看到安裝中：版本已經到了，而且沒有 `app-old`，才算成功。成功後刪掉安裝檔與 `install.log`；它們還被安裝檔開著時，之後每分鐘再試，不寫 `error.log`。其他情況算失敗；安裝檔啟動不了，或它結束了而常駐程式還在，也算失敗。
- 自動安裝失敗後，等下一次 24 小時的檢查才再試。同一版失敗 3 次後不再自動安裝，按「再試一次」才會再裝。
- 立即更新：還沒下載就先下載，好了馬上安裝，不等閒置。安裝會關閉設定視窗，還沒存的先存；成功或失敗都會再打開設定視窗，讓使用者看到結果。

### 狀態檔

`updates\state.json` 只有常駐程式會寫：狀態、下載的百分比、上次成功檢查的時間、失敗的次數、整份小檔、寫的程序 id、裝完要不要打開設定視窗。

- 百分比每 1% 最多寫一次，而且間隔至少 500 毫秒，因為設定視窗要檔案安靜 200 毫秒才會更新。
- 寫的程序已經不在時，檢查中、下載中都當成沒有在做；設定視窗看到安裝中時怎麼判斷，見 `docs/settings-spec.md`。壞掉的狀態檔當成沒有。

### 金鑰與簽章

- 公鑰是 `crates/update/update-key.pub`，包在程式裡；私鑰預設在 `%USERPROFILE%\.taskbarpop-release\update-key.pem`，不放進專案。換了金鑰，已經安裝的程式就不能再自動更新，所以私鑰要備份。
- `scripts/new-update-key.ps1` 產生這一對，已經有檔案就停止，不會覆寫。
- `scripts/sign-update.ps1` 簽出小檔，再用公鑰驗一次，不成對就停止並刪掉小檔。`pack.ps1` 做正式版時會執行它；沒有私鑰或不是用 PowerShell 7 執行時只做安裝檔並顯示警告，那個安裝檔不能發布。
- 發布時安裝檔與小檔要一起上傳，步驟在 `docs/development.zh-Hant.md`。

### 測試版與檢查

- `pack.ps1 -Test` 用 cargo feature `update-test` 建置，可以用 `-PublicKey` 換公鑰。只有測試版會從環境變數讀網址、縮短等待時間、指定閒置與全螢幕的判斷結果，也只有它允許 http 與別的 `TASKBARPOP_HOME`。正式版的執行檔裡沒有這些環境變數的名稱。
- `scripts/verify-update.ps1` 打包 9.0.0 與 9.0.1 兩個測試版，在看不見的桌面用本機的伺服器檢查：真的更新、立即更新後再打開設定視窗、取消、安裝檔被改過、裝不了的兩種情況、換到一半斷電、換好之後 `app-old` 還被占用、解除安裝，以及點群組的那條路載入哪些元件。包含打包約四分鐘，不影響前景，不連外部網路。

## 連線

程式只有兩種連線，README 的「隱私與連線」要和這裡一致，九種語言都要改：

- 自動更新，由常駐程式做（見「自動更新」）：每天向 GitHub 檢查一次，使用者在一般頁按按鈕時也會；`autoUpdate` 是 `off` 時不自己連線。
- 抓網站的圖示，由設定視窗做（見 `docs/settings-spec.md` 的「加入網站面板」）：用「加入網站…」加入網站而沒有選圖示時，向那個網站要一次 `/favicon.ico`。網站轉址時會跟到它指的位置，最多 3 次，可能是別的主機。只在加入時抓，之後不更新。
- 兩者都用 `crates/update/src/web.rs` 的 `WinHttp`：不帶 cookie，不自動轉址，每一次轉到哪裡都由呼叫的人檢查。
- 不收集也不上傳任何資料。診斷資訊只放到剪貼簿；一般頁的 `回報問題`、`更新內容` 與 `手動下載` 只是用預設的瀏覽器打開 GitHub 的頁面，不附任何內容。
- 群組、設定與圖示只存在使用者資料夾。

## 大小與資源

README 的「大小與資源」由 `scripts/measure.ps1` 量。它只讀已經安裝在 `%USERPROFILE%\.taskbarpop\app`、正在執行的常駐程式：不啟動也不結束任何程式，不開視窗，不改任何檔案。常駐程式沒有在執行或不只一份時不量，結束代碼不是 0。

- 常駐記憶體：私人工作集，也就是工作管理員「記憶體」欄的數字，在量完 CPU 之後讀；另外列出工作集與私人位元組。
- 閒置時的 CPU：預設 60 秒（`-Seconds`）內處理器時間增加多少，換算成一個核心的百分比。這段時間可以照常用電腦，但是不能點群組，也不能開設定視窗。
- 安裝檔大小：`-Installer` 指定的檔案；沒有指定時在 `artifacts` 裡找和已安裝的版本相同的 `TaskbarPop-Setup-<版本>.exe`，有好幾個時用最新的，找不到時結束代碼是 1。
- 安裝後大小：`app` 資料夾裡所有檔案的總和，包含解除安裝程式。
- 大小以 1 MB = 1,048,576 位元組計，取一位小數。另外列出量的是哪一版、已經執行幾小時、處理器、記憶體，以及 Windows 的版本與組建。
- README 寫的數字要和它的輸出相同，並註明版本、硬體與 Windows 的版本；九種語言都要改，小數點照各語言的寫法。

## 程式圖示

檔案是 `crates/app/TaskbarPop.ico`，由 `scripts/make-icon.ps1` 產生，執行檔、設定視窗與右下角圖示共用。以 32×32 的座標為準，其他尺寸等比例：

- 底板：從 (1,1) 到 (31,31)，圓角 7，顏色 `#0F6CBD`；外圍 1 格透明。
- 白色橫線：從 (9,22) 到 (23,25)，圓角 1.5。
- 三個白點：半徑 2.75，圓心 (7.5,15)、(16,9.5)、(24.5,15)。點和點、點和橫線之間都看得到底色。
- 尺寸 16、20、24、32、40、48、64、256，每個尺寸各自畫，不是縮小。24 以下為了清楚，可以對齊像素：位置最多移 0.5 像素，半徑最多差 0.25 像素。

## 右下角圖示

- 只有常駐程式在執行時才有。常駐程式建立一個看不見的一般視窗接收圖示的訊息（純訊息視窗收不到 `TaskbarCreated`），用 `Shell_NotifyIcon` 放圖示，版本 4，用視窗加編號辨識，不用 GUID。
- 圖示取自執行檔，大小用主螢幕縮放下的小圖示大小（`SM_CXSMICON`）。提示文字 `TaskbarPop`。
- 什麼時候放：`--background` 啟動時，準備工作排進閒置之後就放；由 `--group` 啟動時等 3 秒再放，不能拖慢第一次展開。3 秒從程式啟動算起，實測展開動畫約 1.0 到 1.15 秒後才開始，這樣動畫開始後至少 1.5 秒內不會放圖示。
- 只有 `TASKBARPOP_HOME` 是預設位置時才放，判斷方式和開始功能表相同；環境變數 `TASKBARPOP_TRAY=1` 時任何位置都放，給檢查腳本用。
- `Shell_NotifyIcon` 可能要等檔案總管，所以在背景執行緒依序呼叫，不能卡住展開動畫。
- 放失敗時每 2 秒再試，最多試 30 次，成功就停，不顯示訊息。收到 `TaskbarCreated`（檔案總管重新啟動，或主螢幕縮放改變）時，先移除再重新放，重新取對應大小的圖示，試的次數重新算。
- 圖示送來 `NIN_SELECT`（0x400）或 `NIN_KEYSELECT`（0x401）：打開設定視窗，已經開著就帶到最前面。`WM_CONTEXTMENU`（0x7B）：打開選單。其他的不處理。
- 選單是 Windows 原生的，字型與外觀由 Windows 決定，和展開時的右鍵選單相同，主題與語言照設定，每次打開都重讀；兩個項目 `設定…`、`結束`，沒有勾選欄的空位。出現在滑鼠旁邊，不超出螢幕；用鍵盤打開時在圖示旁邊。按 Esc 或點別處會收起，所以打開前要先讓隱藏視窗成為前景視窗。用鍵盤關閉時把焦點還給通知區。
- `結束`：不再詢問。先移除圖示，請設定視窗存好並關閉（和 `--exit` 相同的要求），再結束自己；設定視窗沒開或沒有回應都照樣結束。按下之後不再打開設定視窗，也不再放圖示。
- 收到 `--exit`、或因為訊息視窗開著而直接結束時，也要先移除圖示。移除最多等 1 秒。
- `scripts/verify-settings.ps1` 用 `Shell_NotifyIconGetRect` 查圖示在不在；程式結束而沒有移除圖示時它仍然查得到，所以也能檢查殘留。點選與右鍵用 `PostMessage` 送給自己的隱藏視窗，不去點使用者的工作列。
