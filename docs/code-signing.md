# 程式碼簽章

**現況：尚未簽章。** 安裝檔與裡面的執行檔都沒有程式碼簽章，所以第一次執行時 Windows 可能顯示「Windows 已保護您的電腦」。目前也還沒有向任何單位申請。

`TaskbarPop-update.json` 裡的簽章是另一回事：它只讓已經安裝的程式確認更新是我們發布的，Windows 不看它。見[更新用的金鑰](development.zh-Hant.md#更新用的金鑰)。

## 從原始碼打包

- **在自己的電腦**：執行 `pwsh scripts\pack.ps1`，會做出 `artifacts\TaskbarPop-Setup-<版本>.exe`。沒有更新用的私鑰也做得出來，只是會顯示警告，而且不會有 `TaskbarPop-update.json`。
- **在 GitHub**：到 Actions 頁選「Package」，按「Run workflow」。做好的安裝檔在那次執行頁面最下面的 `TaskbarPop-unsigned-installer`，保留 14 天。

「Package」（`.github/workflows/package.yml`）只能手動執行，權限只有讀取程式碼。它不使用任何私鑰，不簽章，也不發布。做出來的安裝檔只用來確認能從原始碼自動建置，不要拿去發布：它沒有 `TaskbarPop-update.json`，已經安裝的程式沒辦法更新成那一份。

## SignPath Foundation

[SignPath Foundation](https://signpath.org) 免費替開放原始碼專案簽章。下面的條件整理自它的[條款](https://signpath.org/terms)（2026-12-30 查詢），申請前要再看一次原文。

憑證是發給 SignPath Foundation 的，所以簽章之後，Windows 顯示的發行者會是「SignPath Foundation」，不是 TaskbarPop。要不要核准由他們決定，符合條件也不保證會通過。

| 條件 | TaskbarPop 的情況 |
|---|---|
| 使用 OSI 核可的開放原始碼授權，不含專屬的元件 | 專案是 MIT；用到的套件與授權列在安裝後的 `app\licenses` |
| 持續維護，而且已經用要簽章的形式發布過 | 已經有發行版，形式同樣是安裝檔 |
| 下載頁說明程式的功能 | README 有寫 |
| 能從原始碼以可驗證的方式自動建置 | 有「Package」workflow，還沒有接上 SignPath |
| 所有成員在 SignPath 與 GitHub 都使用多因素驗證 | 要由你確認 |
| 指定作者、審查者與核准者；每次發行都要人工核准簽章 | 還沒有指定 |
| 首頁與下載頁有「Code signing policy」，寫明簽章由誰提供、成員的角色與隱私權政策 | 還沒有；隱私的部分可以連到 README 的「Privacy and connections」 |
| 提供解除安裝，更改系統設定前先告知 | 安裝檔附解除安裝；核對條款時要再確認一次 |
| 要簽的執行檔都有相同的產品名稱與版本 | 申請前要核對兩個執行檔與安裝檔 |
| 專案有可查證的名聲 | 由 SignPath Foundation 判斷 |

## 要由你做的步驟

這些都要用你的帳號或由你決定，腳本與 workflow 不會代做：

1. 確認 GitHub 帳號開了多因素驗證。
2. 決定能不能接受發行者顯示成「SignPath Foundation」。
3. 合併之後，在 GitHub 手動執行一次「Package」，確認做得出安裝檔。
4. 讀過條款，再到 [signpath.org](https://signpath.org) 的「Apply」送出申請。
5. 核准之後，在 SignPath 開啟多因素驗證、指定核准者，再把簽章接到 workflow，並在 README 與發行頁加上「Code signing policy」。

核准之前，README、發行頁與程式裡都不要寫簽章由 SignPath 提供。

## 接上簽章時要注意

- 先簽 `TaskbarPop.exe` 與 `TaskbarPopSettings.exe`，再做安裝檔，最後簽安裝檔。`pack.ps1` 現在是一次做完，到時候要拆開。
- 簽章會改變安裝檔的內容。`TaskbarPop-update.json` 要在簽章之後才用 `scripts\sign-update.ps1` 產生，WinGet 的上架檔（`scripts\winget.ps1`）也是，否則雜湊不會相同。
- 更新用的私鑰只留在自己的電腦，不要放到 GitHub 或 SignPath。
