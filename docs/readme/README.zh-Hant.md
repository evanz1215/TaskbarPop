# TaskbarPop

[English](../../README.md) · **繁體中文** · [简体中文](README.zh-Hans.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md)

把工作列上的 App 收成幾個群組。點一下群組圖示，裡面的 App 會從圖示上方彈出來，排成一道弧。

<img src="../images/demo.gif" width="720" alt="工作列上的三個群組依序展開">

- **工作列更清爽**：一個圖示最多收 12 個 App、檔案、資料夾或網站。
- **很快就能設定好**：第一次打開時會找出電腦上常見的 App，並建議群組。
- **回到開著的視窗**：開著的 App 下面有小點，點了就回到它的視窗。
- **外觀自己選**：三種風格、三種動畫手感，還有淺色與深色主題。
- **9 種語言**：預設跟著 Windows 的顯示語言，也可以自己選。

<img src="../images/styles.png" width="732" alt="三種風格：圓形底、扇形底板、只有圖示">

*由左到右：圓形底、扇形底板、只有圖示。*

## 安裝

需要 64 位元的 Windows 11 或 Windows 10（22H2），工作列放在螢幕底部。不需要系統管理員，也不用另外安裝 .NET。TaskbarPop 使用 .NET 10，微軟的支援清單沒有列出 Windows 10 家用版與專業版 22H2。

1. 從[最新版本](../../../../releases/latest)下載 `TaskbarPop-Setup-x.y.z.exe` 並執行。
2. 安裝檔沒有數位簽章，Windows 可能會跳出「Windows 已保護您的電腦」。確定檔案來源可信的話，按「其他資訊」，再按「仍要執行」。
3. 最後一頁有兩個選項：「建立桌面捷徑」和「啟動 TaskbarPop」。不想要的就取消勾選。

第一次打開 TaskbarPop 時會出現三個步驟：

1. **選擇要放進群組的 App**：勾選的類別會變成群組，之後都可以改。
2. **把群組放到工作列**：每個群組按一次「放到工作列」，Windows 有跳出確認的話按「是」。
3. **開機時自動啟動**：打開後，開機後第一次點群組就很快。

後面兩步可以略過，之後在設定視窗裡都能做。

TaskbarPop 會在背景執行，工作列右下角會多一個藍底、三個白點的圖示。Windows 可能把它收在「^」裡，想一直看到的話，把它拖到外面。

## 更新

TaskbarPop 每天會連到 GitHub 檢查一次有沒有新版。有新版就自動下載，等你 5 分鐘沒用電腦，也沒有開著全螢幕程式時安裝。群組、設定與工作列上的釘選都不變。使用計量付費的網路時，不會自己檢查和下載。

- **關掉自動更新**：打開設定視窗，到「一般」關閉「自動更新」。之後 TaskbarPop 不會自己連線。
- **馬上更新**：在同一頁按「檢查更新」，再按「立即更新」。關掉自動更新時也可以用。
- **自己下載來更新**：從[最新版本](../../../../releases/latest)下載安裝檔並執行。1.0.0 不會自動更新，要這樣更新一次。更新到一半停電時，也可以這樣修好。

## 把群組放到工作列

從開始功能表打開 TaskbarPop，選一個群組，勾選「顯示在工作列」，Windows 有跳出確認的話按「是」。每個群組要各做一次。

- **沒有跳出確認**：Windows 10 本來就不會問。在 Windows 11 上，請確定 Windows 的通知已開啟。之前按過「否」的話，可能要重新開機後才會再問。
- **從工作列拿掉群組**：在它的圖示上按右鍵，選「從工作列取消釘選」。在 Windows 10 也可以直接在設定裡取消勾選。Windows 11 不讓程式取消釘選，所以取消勾選沒有作用。
- **開始功能表的捷徑**：釘選的群組也會出現在開始功能表的 `TaskbarPop` 資料夾。Windows 需要這些捷徑，請不要刪掉。
- **沒有看到「顯示在工作列」**：這個版本的 Windows 不支援。請打開 `%USERPROFILE%\.taskbarpop\shortcuts`，在群組的捷徑上按 Shift + 右鍵，選「釘選到工作列」。

## 使用

| 想做的事 | 做法 |
|---|---|
| 展開或收合群組 | 點它的圖示。按 Esc 或點別的地方也會收合。 |
| 開啟 App | 點它，或用左右方向鍵選擇再按 Enter。開著的 App 會回到它的視窗。 |
| 再啟動一次開著的 App | 在它上面按右鍵，選「開新視窗」；也可以按住 Shift 點它，或用滑鼠中鍵點它。 |
| 以系統管理員身分執行 App | 在它上面按右鍵，選「以系統管理員身分執行」。想每次都這樣，就選「永遠以系統管理員身分執行」，或在設定視窗按 App 旁邊的盾牌。Windows 仍然可能要你確認。只有支援的 App 才有這些選項。 |
| 切換風格 | 在展開的 App 上按右鍵，選「圓形底」、「扇形底板」或「只有圖示」。 |
| 打開設定 | 點工作列右下角的 TaskbarPop 圖示，或從開始功能表打開 TaskbarPop。 |
| 結束 | 在工作列右下角的 TaskbarPop 圖示上按右鍵，選「結束」。之後點任何群組就會再啟動。 |

App 下面的小點代表它有開著的視窗。有好幾個視窗時，會回到最近用的那個，再點一次會輪流換到其他視窗。縮到右下角、沒有視窗的 App 沒有小點，點了照常啟動。

## 設定

<img src="../images/settings.png" width="700" alt="設定視窗的「群組」頁">

改動會自動存檔，下次展開群組就生效。

- **群組**：新增、改名、刪除群組，加入、移除 App 或調整順序。檔案和捷徑可以直接拖進來。點群組或 App 的圖示，可以換成自己的圖片：PNG、JPG、BMP、ICO，或是程式與捷徑的圖示。
- **外觀**：選風格、動畫手感與主題，旁邊有預覽。
- **一般**：選語言、要不要開機時自動啟動、要不要切換到已開的視窗，以及要不要自動更新。

已經釘選的群組改名後，要取消釘選再重新釘選，工作列上的名稱才會更新。

## 直接編輯設定檔

群組也可以用文字編輯，檔案是 `%USERPROFILE%\.taskbarpop\groups.json`：

```json
{
  "groups": [
    {
      "id": "dev",
      "name": "開發",
      "items": [
        { "name": "VS Code", "appId": "Microsoft.VisualStudioCode" },
        { "name": "專案資料夾", "path": "%USERPROFILE%\\repos" },
        { "name": "GitHub", "path": "https://github.com" }
      ]
    }
  ]
}
```

- `id`：只能用小寫英文字母、數字和連字號，最多 32 個字。釘選後不要改。
- `name`：顯示的名稱，也是捷徑的檔名。
- `items`：最多 12 個，每個填 `appId` 或 `path` 其中一個。`path` 可以是程式、檔案、資料夾、捷徑或網址，反斜線要寫成 `\\`。
- `admin`：寫在 App 裡，可以省略。`true` 代表永遠以系統管理員身分執行這個 App。
- `icon`：在設定視窗換了圖示才會有，寫在群組或 App 裡，是 `%USERPROFILE%\.taskbarpop\custom-icons` 裡的檔名。刪掉這一行就會恢復原本的圖示。

查 `appId` 時，把 `code` 換成 App 名稱的一部分：

```powershell
Get-StartApps code
```

改了 App，下次展開群組就會更新。新增、刪除群組或改名後，執行這個指令更新捷徑，再把新的群組釘選到工作列：

```powershell
& "$env:USERPROFILE\.taskbarpop\app\TaskbarPop.exe" --install
```

在設定視窗改群組之前，TaskbarPop 會先把 `groups.json` 備份到 `%USERPROFILE%\.taskbarpop\backups`。改了之後，檔案裡的註解和排版不會保留。

風格、動畫手感、主題、語言、點開著的 App 時要做什麼，以及要不要自動更新，存在同一個資料夾的 `settings.json`：

| 設定 | 可以填的值 |
|---|---|
| `style` | `circle`, `fan`, `bare` |
| `feel` | `smooth`, `soft`, `bouncy` |
| `theme` | `system`, `light`, `dark` |
| `language` | `system`, `en`, `zh-Hant`, `zh-Hans`, `ja`, `ko`, `es`, `pt-BR`, `fr`, `de` |
| `whenRunning` | `switch`, `launch` |
| `autoUpdate` | `on`, `off` |

## 移除

1. 在工作列的每個群組圖示上按右鍵，選「從工作列取消釘選」。
2. 打開 Windows 的「設定」→「應用程式」→「已安裝的應用程式」（Windows 10 是「應用程式與功能」），找到 TaskbarPop，選「解除安裝」。

群組與設定會留在 `%USERPROFILE%\.taskbarpop`，之後再安裝就會接著用。不想留的話，把這個資料夾刪掉。

## 開發

建置、測試與翻譯的方法請看[開發說明](../development.zh-Hant.md)。

## 授權

TaskbarPop 採用 [MIT 授權條款](../../LICENSE)。
