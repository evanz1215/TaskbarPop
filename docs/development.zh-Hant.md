# 開發說明

[English](development.md) · **繁體中文**

需要 [.NET 10 SDK](https://dotnet.microsoft.com/download)。

```powershell
dotnet test
dotnet build -c Release
pwsh scripts\verify.ps1
pwsh scripts\verify-settings.ps1
pwsh scripts\pack.ps1
```

`pack.ps1` 把程式連同 .NET 做成 `artifacts\TaskbarPop-Setup-<版本>.exe`，約半分鐘，不會安裝。版本號寫在 `src/TaskbarPop/TaskbarPop.csproj` 的 `Version`，發新版前先改它。第一次執行會從 nuget.org 下載 Inno Setup，只放在 `artifacts`。TaskbarPop 與 .NET 的授權聲明會裝在 `app\licenses`。加上 `-Test` 會做測試版，只能裝到 `TASKBARPOP_HOME` 指定的資料夾。

## 發布新版

1. 改 `src/TaskbarPop/TaskbarPop.csproj` 的 `Version`，例如 `1.0.1`。
2. 執行 `dotnet test -c Release`，再執行 `verify.ps1` 與 `verify-settings.ps1`（見[檢查腳本](#檢查腳本)）。
3. 提交並上傳到 `main`。要在打包之前做，因為程式會記下自己是用哪一筆提交做的。
4. 執行 `pwsh scripts\pack.ps1`，把新版裝在舊版上面試用。
5. 建立附安裝檔的發布草稿，需要 [GitHub CLI](https://cli.github.com)：

   ```powershell
   gh release create v1.0.1 artifacts\TaskbarPop-Setup-1.0.1.exe --target main --title "TaskbarPop 1.0.1" --generate-notes --draft
   ```

6. 在 GitHub 看過說明後發布草稿。README 的下載連結會自動指向最新版，不用改。

## 檢查腳本

兩支檢查腳本都用暫存設定檔實際操作，過程中不要動滑鼠和鍵盤。電腦閒置 10 秒、前景也不是全螢幕程式時才會開始；等 5 分鐘還等不到就不執行，結束代碼是 2：

- `verify.ps1`：展開、收合、右鍵選單、開著的 App 的小點、切換到它的視窗、開新視窗（Shift、中鍵與選單）與停留提示，並量反應時間與流暢度，約需一分半鐘。和開著的 App 有關的都用腳本自己編譯的小程式檢查，不碰你的 App。
- `verify-settings.ps1`：設定視窗的三個頁面、三種主題、各個入口、背景啟動、右下角的圖示與換語言，約需三分鐘。過程中右下角會暫時多一個圖示。加上 `-Screenshots <資料夾>` 會把各頁截圖存下來。加上 `-BackgroundOnly` 只檢查右下角的圖示會不會出現與消失，約十秒，不開視窗也不搶焦點，執行時可以照常用電腦。加上 `-LanguageOnly` 只檢查換語言，會開視窗也會搶焦點，所以一樣要等電腦閒置。

規格：[程式](spec.md)、[設定視窗](settings-spec.md)、[多國語言](i18n-spec.md)。規格、程式註解與提交訊息都是繁體中文，程式裡的名稱用英文。

- 環境變數 `TASKBARPOP_HOME`：改用別的資料夾，不碰正式的設定與開始功能表，所以也不能勾選「顯示在工作列」，右下角也不放圖示。
- 環境變數 `TASKBARPOP_TRAY=1`：用別的資料夾執行時也放右下角的圖示。
- 環境變數 `TASKBARPOP_TRACE=1`：把每次動畫的畫面間隔與反應時間記到資料夾裡的 `trace.log`。
- 程式出錯時，內容會寫在資料夾裡的 `error.log`。

## 改翻譯與加語言

介面的文字在 `src/TaskbarPop/Locales`，每種語言一個 JSON 檔，寫法是 vue-i18n 的一部分：

```json
{
  "newGroup": "New group",
  "noGroups": "No groups yet. Choose “@:{'newGroup'}” on the left to start.",
  "appCount": "{count} app | {count} apps"
}
```

`{count}` 這類大括號會換成數字或名稱，`@:{'newGroup'}` 會換成另一句，` | ` 分開單數與複數。完整的規則在 `docs/i18n-spec.md`。

改翻譯：只改 JSON 檔裡冒號右邊的文字，執行 `dotnet test`，漏掉的句子或寫錯的 `{count}` 都會被找出來。`docs/i18n-spec.md` 用語表裡的詞要和表一起改；測試或 `scripts/verify-settings.ps1` 寫死的句子也要一起改，測試失敗時會寫出是哪一句。JSON 檔會包進執行檔，所以改完要重做安裝檔並安裝才看得到。

加語言：

1. 複製 `en.json`，檔名改成語言代碼，例如義大利文是 `it.json`，再翻譯內容。`ownName` 是這種語言自己的名稱。`settingsTitle` 也是設定捷徑的檔名，不能和其他語言相同。
2. 在 `src/TaskbarPop/Core/Language.cs` 登記，要加的地方寫在 `Languages` 上面的註解。
3. 在 `docs/i18n-spec.md` 的用語表加一欄，並更新文件、測試與 `scripts/verify-settings.ps1` 裡列出所有語言的地方。`dotnet test` 會指出測試裡還沒改的。
4. 新增 `docs/readme/README.<代碼>.md`，並在每份 README 最上面的語言清單加上連結。

改了介面文字時，提到它的 README 也要一起改：英文是 `README.md`，其他語言在 `docs/readme`。
