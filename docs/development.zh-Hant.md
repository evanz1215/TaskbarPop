# 開發說明

[English](development.md) · **繁體中文**

需要 [Rust](https://rustup.rs)、Visual Studio 的 C++ 建置工具、Windows 11 SDK 與 64 位元的 Windows 11。程式也能在 Windows 10 22H2 執行，但是有些測試要在 Windows 11 才會通過。那裡的釘選方式不同，改了 `crates/shell/src/pin.rs` 之後要在 Windows 10 的電腦上試。

```powershell
cargo test --workspace
cargo build --release
pwsh scripts\verify.ps1
pwsh scripts\verify-settings.ps1
pwsh scripts\verify-update.ps1
pwsh scripts\pack.ps1
```

每個 PR 和每次上傳 `main`，GitHub 都會自動建置與測試（`.github/workflows/test.yml`）。GitHub 的主機是 Windows Server，所以發新版前也要在自己的電腦執行 `cargo test --workspace`。測試比對的是繁體中文，由 `.cargo/config.toml` 指定，所以 Windows 用哪一種語言都會通過。

`main` 只能透過 PR 更改，`Build and test` 通過才能合併，專案擁有者也一樣。版本標籤（`v*`）不能移動或刪除。

`pack.ps1` 把程式做成 `artifacts\TaskbarPop-Setup-<版本>.exe`，第一次要幾分鐘，不會安裝。版本號寫在 `Cargo.toml` 的 `version`，發新版前先改它。第一次執行會從 nuget.org 下載 Inno Setup，只放在 `artifacts`。TaskbarPop 與所有用到的套件的授權聲明會裝在 `app\licenses`。Visual C++ 執行元件由 `.cargo\config.toml` 編進程式，使用者不用另外安裝；沒有編進去時，`pack.ps1` 會停下來。加上 `-Test` 會做測試版，只能裝到 `TASKBARPOP_HOME` 指定的資料夾。

它也會在安裝檔旁邊產生 `TaskbarPop-update.json`。已經安裝的程式靠這份簽過名的小檔知道有新版。簽章要用 PowerShell 7 執行，也要有私鑰（見[更新用的金鑰](#更新用的金鑰)）。少了任何一樣，照樣會做出安裝檔並顯示警告，但是不要發布它，因為已經安裝的程式沒辦法更新成那一版。

GitHub 也能打包：到 Actions 頁選「Package」，按「Run workflow」（`.github/workflows/package.yml`）。那裡沒有私鑰，所以做出來的安裝檔只用來確認能不能打包。安裝檔目前沒有程式碼簽章，要怎麼取得見[程式碼簽章](code-signing.md)。

## 更新用的金鑰

已經安裝的程式只接受用私鑰簽過的更新。和私鑰成對的公鑰是 `crates/update/update-key.pub`，包在程式裡。

- 私鑰在 `%USERPROFILE%\.taskbarpop-release\update-key.pem`。它沒有密碼，拿到檔案的人就能發布更新，所以要備份在安全的地方，不要給別人，也不要放進專案。
- 這一對由 `scripts\new-update-key.ps1` 產生，這個專案已經做過了。其中一個檔案存在時，腳本就會停止。
- 不要換掉這一對。換了之後，已經安裝的程式會拒絕所有的新版，每個人都要自己下載安裝檔更新。

## 發布新版

1. 改 `Cargo.toml` 的 `version`，例如 `1.1.1`。要寫三段數字，而且比上一版大，已經安裝的程式才會當成新版。
2. 執行 `cargo test --workspace`，再執行 `verify.ps1`、`verify-settings.ps1` 與 `verify-update.ps1`（見[檢查腳本](#檢查腳本)）。
3. 提交到分支並開 PR，檢查通過後合併，再切換到 `main` 執行 `git pull`。要在打包之前做，因為程式會記下自己是用哪一筆提交做的。
4. 執行 `pwsh scripts\pack.ps1`，確定也產生了 `artifacts\TaskbarPop-update.json`，再把新版裝在舊版上面試用。
5. 建立發布草稿，附上這兩個檔案。它們要是同一次 `pack.ps1` 做的，標籤要是 `v` 加上版本號。需要 [GitHub CLI](https://cli.github.com)：

   ```powershell
   gh release create v1.1.1 artifacts\TaskbarPop-Setup-1.1.1.exe artifacts\TaskbarPop-update.json --target main --title "TaskbarPop 1.1.1" --generate-notes --draft
   ```

6. 在 GitHub 看過說明後發布草稿。不要勾選測試版（pre-release）：已經安裝的程式只看最新版，草稿和測試版都不算。README 的下載連結也會自動指向最新版，不用改。
7. 在裝了上一版的電腦打開一般頁，按「檢查更新」，確定找得到新版。其他電腦會在一天內找到。

## WinGet 上架檔

`pwsh scripts\winget.ps1` 在 `artifacts\winget\<版本>` 產生 WinGet 要的三個檔案，再用 `winget validate` 檢查。它讀 `artifacts\TaskbarPop-Setup-<版本>.exe`，找不到或版本不符時就停止。

- `-Version <x.y.z>` 指定版本，預設是 `Cargo.toml` 的 `version`。
- 檔案用 1.28.0 版的格式。`winget validate` 不認得這個版本時，請先更新 WinGet。
- `-Installer <檔案>` 改用別的資料夾裡的安裝檔，檔名仍然要是 `TaskbarPop-Setup-<版本>.exe`。

它不會送審。上架檔裡有安裝檔的雜湊與下載網址，所以要等那一版發布之後，用發布的那個安裝檔產生，才能送審。

## 檢查腳本

`verify.ps1` 與 `verify-settings.ps1` 都用暫存設定檔實際操作，過程中不要動滑鼠和鍵盤。電腦閒置 10 秒、前景也不是全螢幕程式時才會開始；等 5 分鐘還等不到就不執行，結束代碼是 2：

- `verify.ps1`：展開、收合、右鍵選單、開著的 App 的小點、切換到它的視窗、開新視窗（Shift、中鍵與選單）與停留提示，並量反應時間與流暢度，約需一分半鐘。和開著的 App 有關的都用腳本自己編譯的小程式檢查，不碰你的 App。
- `verify-settings.ps1`：打開設定視窗的各個入口、拖曳與鍵盤操作、淺色與深色主題的實際顏色、背景啟動、右下角的圖示與換語言，約需兩分鐘。各頁面的細節由 `cargo test` 檢查。過程中右下角會暫時多一個圖示。加上 `-Screenshots <資料夾>` 會把設定視窗的截圖存下來。加上 `-BackgroundOnly` 只檢查右下角的圖示會不會出現與消失，約十秒，不開視窗也不搶焦點，執行時可以照常用電腦。加上 `-LanguageOnly` 只檢查換語言，會開視窗也會搶焦點，所以一樣要等電腦閒置。

`verify-update.ps1` 檢查自動更新：真的把測試版從 9.0.0 更新到 9.0.1，也檢查取消、安裝檔被改過、裝不了、斷電、舊檔案被占用與解除安裝。包含打包兩個測試版約需四分鐘。它在看不見的桌面執行，只連 127.0.0.1，執行時可以照常用電腦。要用 PowerShell 7.3 以上；使用計量付費的網路時，自動更新的檢查會失敗。加上 `-Packages <資料夾>` 會把兩個測試版留在那裡，下次不用再打包；改了程式之後要換一個資料夾。

`measure.ps1` 不是檢查，而是量 README「大小與資源」要寫的數字：常駐程式的記憶體、閒置時的 CPU、安裝檔大小與安裝後大小，並列出硬體與 Windows 版本。它只讀已經安裝、正在背景執行的那一份：不啟動也不結束任何程式，不開視窗，不改任何檔案。量 CPU 的 60 秒可以照常用電腦，但是不要點群組，也不要開設定視窗。要用 PowerShell 7.3 以上。加上 `-Seconds <秒數>` 可以改量 CPU 的時間；加上 `-Installer <檔案>` 指定要量的安裝檔，不填就在 `artifacts` 找和已安裝的版本相同的安裝檔，找不到時結束代碼是 1。

規格：[程式](spec.md)、[設定視窗](settings-spec.md)、[多國語言](i18n-spec.md)。規格、程式註解與提交訊息都是繁體中文，程式裡的名稱用英文。

- 環境變數 `TASKBARPOP_HOME`：改用別的資料夾，不碰正式的設定與開始功能表，所以也不能勾選「顯示在工作列」，右下角不放圖示，也沒有更新功能。
- 環境變數 `TASKBARPOP_TRAY=1`：用別的資料夾執行時也放右下角的圖示。
- 環境變數 `TASKBARPOP_TRACE=1`：把每次動畫的畫面間隔與反應時間記到資料夾裡的 `trace.log`。
- 程式出錯時，內容會寫在資料夾裡的 `error.log`。更新沒有裝好時，安裝檔的記錄是 `updates\install.log`。
- 只有裝在 `%USERPROFILE%\.taskbarpop\app` 的那一份才會更新。從 `target` 執行時不會檢查更新，一般頁也不顯示更新的設定；但是加入網站而沒選圖示時，仍會向那個網站要圖示。`pack.ps1 -Test` 做的測試版另外會讀 `TASKBARPOP_UPDATE_` 開頭的環境變數，見 `crates/update/src` 的 `addresses.rs` 與 `conditions.rs`。

## 改翻譯與加語言

介面的文字在 `crates/core/locales`，每種語言一個 JSON 檔，寫法是 vue-i18n 的一部分：

```json
{
  "newGroup": "New group",
  "noGroups": "No groups yet. Choose “@:{'newGroup'}” on the left to start.",
  "appCount": "{count} app | {count} apps"
}
```

`{count}` 這類大括號會換成數字或名稱，`@:{'newGroup'}` 會換成另一句，` | ` 分開單數與複數。完整的規則在 `docs/i18n-spec.md`。

改翻譯：只改 JSON 檔裡冒號右邊的文字，執行 `cargo test --workspace`，漏掉的句子或寫錯的 `{count}` 都會被找出來。`docs/i18n-spec.md` 用語表裡的詞要和表一起改；測試或 `scripts/verify-settings.ps1` 寫死的句子也要一起改，測試失敗時會寫出是哪一句。JSON 檔會包進執行檔，所以改完要重做安裝檔並安裝才看得到。

加語言：

1. 複製 `en.json`，檔名改成語言代碼，例如義大利文是 `it.json`，再翻譯內容。`ownName` 是這種語言自己的名稱。`settingsTitle` 也是設定捷徑的檔名，不能和其他語言相同。
2. 在 `crates/core/src/language.rs` 登記，要加的地方寫在 `Languages` 上面的註解。
3. 在 `docs/i18n-spec.md` 的用語表加一欄，並更新文件、測試與 `scripts/verify-settings.ps1` 裡列出所有語言的地方。`cargo test --workspace` 會指出測試裡還沒改的。
4. 新增 `docs/readme/README.<代碼>.md`，並在每份 README 最上面的語言清單加上連結。

改了介面文字時，提到它的 README 也要一起改：英文是 `README.md`，其他語言在 `docs/readme`。
