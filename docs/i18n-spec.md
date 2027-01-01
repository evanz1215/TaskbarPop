# 多國語言規格

## 做法

所有給人看的文字放在 JSON 檔，每種語言一個，建置時包進執行檔；`Texts` 的每個方法對應一句，畫面與其他程式只用 `Texts`。少翻一句或參數寫錯由測試擋下。設定存在 settings.json 的 language，預設跟隨系統。換語言時已打開的設定視窗馬上更新；背景程式在每次要顯示文字前重讀設定，所以不用重新啟動。

目前的語言是整個程式共用的（`Texts::current`），第一次用到時才決定。設定視窗由 `look_settings.rs` 監看，語言變動時的順序固定：先換目前的語言，再重畫畫面、重新產生 groups.json 的錯誤，最後更新捷徑。測試預設固定繁體中文，換語言只影響那個測試自己的執行緒。

有 9 種語言：繁體中文、英文、簡體中文、日文、韓文、西班牙文、巴西葡萄牙文、法文、德文。每一句以 JSON 檔為準，照「用語表」與「各語言的寫法」翻譯，這份文件不另外抄一份。

回退：舊版會忽略不認得的 language，存檔時也會保留。退回舊版只會多一個其他語言名稱的設定捷徑，刪掉即可。

## 規格

1. 設定值：settings.json 的 `language` 是 `system`、`zh-Hant`、`en`、`zh-Hans`、`ja`、`ko`、`es`、`pt-BR`、`fr` 或 `de`，大小寫要相同。沒有這個欄位、不認得的值都當成 `system`；存檔只改這個欄位，其他內容不動，和 theme 相同。執行中暫時讀不到 settings.json 時，維持目前的語言。
2. 跟隨系統：看 Windows 的顯示語言。Windows 改顯示語言要登出再登入才生效，所以不用在執行中監看。
   - 中文：文字是繁體（Hant）或地區是 TW、HK、MO 用繁體中文；文字是簡體（Hans）或地區是 CN、SG 用簡體中文；其他一律用簡體中文，例如只有 `zh` 或 zh-MY。文字與地區衝突時以文字為準，例如 zh-Hant-CN 用繁體、zh-Hans-HK 用簡體。
   - ja、ko、es、pt、fr、de 不分地區用各自的那一份；其他用英文。
3. 一般頁第一列新增「語言（Language）」，右邊是下拉選單，依序是：跟隨系統、繁體中文、English、简体中文、日本語、한국어、Español、Português (Brasil)、Français、Deutsch。選了就存，設定視窗的所有頁面、視窗標題、正在顯示的 groups.json 錯誤、下方提示的按鈕馬上換成新的語言，選取的群組、頁面、焦點與還沒存的改動都不變。已經顯示的提示句子不用換。沒存成時回到原本的選項並提示「沒有存下來」。在別處改了 settings.json 也會跟著更新。
4. 加入 App 的面板開著時點不到一般頁；從檔案改語言時，面板裡的文字也要更新，已勾選的 App 保留。
5. 背景程式：下一次打開的右鍵選單、右下角選單、訊息都用新的語言，不用重新啟動。換語言後 groups.json 的錯誤要用新語言，但同一份錯誤仍然只跳一次。
6. 捷徑檔名跟著語言，是該語言的設定視窗標題，例如 `TaskbarPop 設定.lnk`、`TaskbarPop Settings.lnk`。9 種語言的標題都不能相同，而且要能當檔名；日文用「TaskbarPop の設定」，才不會和繁體中文一樣。
   - 時機：安裝時；設定視窗打開時檢查一次；視窗開著時，不論從哪裡換語言。其他時候不改，等下次打開設定或安裝。安裝時一律重寫，目標才會更新成目前的執行檔。設定視窗打開時，只有找到其他語言名稱的設定捷徑才改名；使用者自己刪掉的不重新產生。
   - 只有目標是 TaskbarPop.exe 而且參數是 `--settings` 的捷徑才算設定捷徑，才可以覆寫或移除。群組捷徑（`--group`）與使用者自己的檔案都不覆寫、不刪除；空群組或 groups.json 有錯時留著的群組捷徑也一樣。
   - 先寫好新的，再移除其他語言名稱的設定捷徑。新名稱被別的檔案占用或寫不進去時，舊的設定捷徑留著，語言照樣換，提示「捷徑沒有更新：原因」。只有視窗打開時的那次檢查失敗，寫進 error.log、不提示。安裝時失敗：其他工作照常做完，顯示同一句訊息，結束碼 0，安裝腳本才會繼續啟動背景程式。
   - 新名稱被還有 App 的群組占用時，先重建群組捷徑把名稱讓出來。
   - 所有語言的設定捷徑名稱都由同一份語言清單產生：都保留給設定捷徑，群組捷徑不能新用；都會清理。舊版已經用了「TaskbarPop Settings」的群組，下次重建時改用加上 id 的檔名；重建和換語言一起發生時，群組捷徑先處理。
7. 群組與 App 的名稱是使用者的資料，不翻譯。建議的群組、新群組的預設名稱照當時的語言；建議群組裡的 App 用電腦上的名稱。
8. 之後加語言只要多一個 JSON 檔，並在 `language.rs` 登記；只改翻譯時只改 JSON 檔。用語表裡的詞與測試寫死的句子例外，要連這份規格與測試一起改。
9. 點群組時已經有背景程式的那條路（只送出要求就結束）不能多讀設定檔或載入文字。「沒有回應」的訊息改成逾時才取文字。
10. 字型：選的語言是繁體中文、簡體中文、日文或韓文，而且和 Windows 的顯示語言（用第 2 點判斷）不同時，設定視窗的文字依序用 Microsoft JhengHei UI、Microsoft YaHei UI、Yu Gothic UI、Malgun Gothic；其他情況用原本的系統字型。滑鼠停在開著的 App 上出現的「按住 Shift 點可開新視窗」也一樣，每次顯示前重讀語言。設定視窗的部分包括工具提示（刪除群組、拖曳調整順序、從群組移除、先加入至少一個 App）、語言下拉選單的選項、加入 App 的面板與提示列。圖示字型不變。換語言時馬上跟著換。所以在英文 Windows 選繁體中文時，字型會由系統挑的改成正黑體。Windows 自己畫的訊息視窗不處理。語言選單裡的選項也用目前介面的字型。
11. 語言那一列的標題，除了英文都附上「Language」，看不懂目前語言的人才找得到。
12. 排版：視窗最小 720×520 時，9 種語言的四個頁面、提示列與加入 App 的面板都不能切到文字，按鈕不能重疊，單字不能從中間斷開。放不下時先調版面（換行、欄寬），再考慮換成較短的說法。在繁體中文的 Windows 上，繁體中文與英文在兩種大小的畫面都不能變，所以導覽欄與左欄只能在放不下的語言加寬，寬度至少是現在的 168 與 200。例外：groups.json 有錯時，錯誤清單的捲軸在右邊的空白處，不貼到字，文字與換行不變。
13. 關於頁「上次檢查」的時間用選的語言的短日期與短時間（格式寫在 `update_look.rs`），不照 Windows 的地區設定，例如英文是 `12/27/2026 3:04 PM`。版本號與百分比的數字每種語言都相同。

## JSON 檔

寫法是 vue-i18n 訊息語法的子集，讀取程式自己寫，不加外部套件。

1. 檔案是 `crates/core/locales/<設定值>.json`，檔名用規格 1 的設定值，例如 zh-Hant.json、pt-BR.json。UTF-8、不加 BOM，內容是一層物件，值都是字串。不換行空格寫成 `\u00A0`，才看得出來；其他文字直接寫，不用跳脫。
2. key 是 `Texts` 的方法名稱改成小駝峰，例如 `settings_title` 是 `settingsTitle`；照 `texts.rs` 的順序排。
3. 語法：
   - `{name}` 代入參數，名稱和 Texts 的參數相同。
   - ` | ` 分開單數與複數，兩種寫法各自都要用到所有參數。1 用第一種，其他用第二種；法文的 0 也用第一種。中日韓只寫一種。一句有兩個數字時，由會變成 1 的那個選；上限固定是 12，直接寫複數。
   - `@:{'newGroup'}` 引用另一句，提到別的按鈕時用。
   - `{'@'}` 照樣顯示單引號裡的文字；`{ } @ $ |` 要當成一般文字時這樣寫。
   - 不支援 vue-i18n 的其他功能：巢狀 key、`{0}`、`@.lower:`、反斜線跳脫、HTML。
4. 先解析句子再代入，代入的內容不再解析：群組取名為 `{count} | @:{'ok'}` 時照樣顯示。
5. 找不到句子時用英文，英文也沒有就顯示 key。引用自己或互相引用時顯示 key。寫錯的句子照原文顯示，不能讓程式結束。這些情況測試都會先擋下。
6. 每種語言第一次用到才讀，讀一次就留著，任何執行緒都可以用；每種語言固定是同一個 `Texts`。

## 不翻譯

error.log 的內容、trace.log（檢查腳本會讀）、執行緒名稱、安裝與檢查腳本的輸出、右下角圖示的提示「TaskbarPop」。設定開機啟動時的例外（設定了 TASKBARPOP_HOME）只有測試環境才會發生，也不翻譯。
Windows 自己給的訊息（代入 {} 的部分）維持它們原本的語言。

## 用語表

這些詞不能換成別的。

整句相同、由測試比對的成員：SettingsTitle、LanguageLabel、UseSystemSetting、GroupsPage、AppearancePage、GeneralPage、AboutPage、Undo、Cancel、SettingsCommand、ExitCommand、布局與它的兩個選項、三種風格、三種手感、ThemeLight、ThemeDark、Running、OpenNewWindow、OnlyFiles、七個建議群組的名稱。Windows 的指令名稱與「是」要一字不差出現在提到它的句子裡（GroupShortcutsHint、CannotUnpin、NoAnswerFromWindows、PutOnTaskbarHint、NotAnsweredYet、PinFromFolderHint）。表中寫「不引用」的，是查到的資料對實際選單的寫法不一致，CannotUnpin 改成描述動作，不用引號引用選單文字。group、app、shortcut、taskbar、dot 依文法變化或組成複合字，由翻譯審查確認。

| 英文 | 简体中文 | 日本語 | 한국어 | Español | Português (Brasil) | Français | Deutsch |
|---|---|---|---|---|---|---|---|
| TaskbarPop Settings | TaskbarPop 设置 | TaskbarPop の設定 | TaskbarPop 설정 | Configuración de TaskbarPop | Configurações do TaskbarPop | Paramètres de TaskbarPop | TaskbarPop-Einstellungen |
| Language | 语言（Language） | 言語（Language） | 언어(Language) | Idioma (Language) | Idioma (Language) | Langue (Language) | Sprache (Language) |
| Use system setting | 跟随系统 | システム設定を使用 | 시스템 설정 사용 | Usar la configuración del sistema | Usar a configuração do sistema | Utiliser le paramètre système | Systemeinstellung verwenden |
| group / app | 分组／应用 | グループ／アプリ | 그룹／앱 | grupo／aplicación | grupo／aplicativo | groupe／application | Gruppe／App |
| Groups／Appearance／General | 分组／外观／常规 | グループ／外観／全般 | 그룹／모양／일반 | Grupos／Apariencia／General | Grupos／Aparência／Geral | Groupes／Apparence／Général | Gruppen／Darstellung／Allgemein |
| About | 关于 | バージョン情報 | 정보 | Acerca de | Sobre | À propos | Info |
| shortcut | 快捷方式 | ショートカット | 바로 가기 | acceso directo | atalho | raccourci | Verknüpfung |
| dot（執行中的 App 下方） | 小圆点 | 点 | 점 | punto | ponto | point | Punkt |
| taskbar | 任务栏 | タスク バー | 작업 표시줄 | barra de tareas | barra de tarefas | barre des tâches | Taskleiste |
| Pin to taskbar | 固定到任务栏 | タスク バーにピン留めする | 작업 표시줄에 고정 | Anclar a la barra de tareas | Fixar na barra de tarefas | Épingler à la barre des tâches | An Taskleiste anheften |
| Unpin from taskbar | 从任务栏取消固定 | タスク バーからピン留めを外す | （不引用） | Desanclar de la barra de tareas | Desafixar da barra de tarefas | （不引用） | Von Taskleiste lösen |
| Yes（Windows 的確認） | 是 | はい | 예 | Sí | Sim | Oui | Ja |
| Undo／Cancel | 撤销／取消 | 元に戻す／キャンセル | 실행 취소／취소 | Deshacer／Cancelar | Desfazer／Cancelar | Annuler／Annuler | Rückgängig／Abbrechen |
| Settings…／Exit | 设置…／退出 | 設定…／終了 | 설정…／종료 | Configuración…／Salir | Configurações…／Sair | Paramètres…／Quitter | Einstellungen…／Beenden |
| Layout／Arc／Grid | 布局／弧形／网格 | 配置／弧状／グリッド | 배치／부채꼴／격자 | Disposición／Arco／Cuadrícula | Disposição／Arco／Grade | Disposition／Arc／Grille | Anordnung／Bogen／Raster |
| Circles／Shared plate／Icons only | 圆形／共用底板／仅图标 | 円形／共有の背景／アイコンのみ | 원형／공유 배경／아이콘만 | Círculos／Fondo compartido／Solo iconos | Círculos／Fundo compartilhado／Só ícones | Cercles／Fond partagé／Icônes seules | Kreise／Gemeinsamer Hintergrund／Nur Symbole |
| Smooth／Soft／Bouncy | 顺滑／微弹／弹跳 | なめらか／ソフト／バウンド | 매끄러움／살짝 튕김／통통 튕김 | Fluida／Suave／Elástica | Fluida／Suave／Elástica | Fluide／Douce／Élastique | Fließend／Sanft／Federnd |
| Light／Dark | 浅色／深色 | ライト／ダーク | 밝게／어둡게 | Claro／Oscuro | Claro／Escuro | Clair／Sombre | Hell／Dunkel |
| Running | 正在运行 | 実行中 | 실행 중 | En ejecución | Em execução | En cours d’exécution | Wird ausgeführt |
| Open new window | 打开新窗口 | 新しいウィンドウを開く | 새 창 열기 | Abrir ventana nueva | Abrir nova janela | Ouvrir une nouvelle fenêtre | Neues Fenster öffnen |
| Only files, shortcuts, and folders | 只能放文件、快捷方式或文件夹 | ファイル、ショートカット、フォルダーのみ | 파일, 바로 가기, 폴더만 가능 | Solo archivos, accesos directos y carpetas | Somente arquivos, atalhos e pastas | Fichiers, raccourcis et dossiers uniquement | Nur Dateien, Verknüpfungen und Ordner |
| Run as administrator | 以管理员身份运行 | 管理者として実行 | 관리자 권한으로 실행 | Ejecutar como administrador | Executar como administrador | Exécuter en tant qu’administrateur | Als Administrator ausführen |
| Browsers／Chat／Work／Media／Games／Development／AI & Design | 浏览器／聊天／工作／影音／游戏／开发／AI 与设计 | ブラウザー／チャット／仕事／メディア／ゲーム／開発／AI とデザイン | 브라우저／채팅／업무／미디어／게임／개발／AI 및 디자인 | Navegadores／Chat／Trabajo／Multimedia／Juegos／Desarrollo／IA y diseño | Navegadores／Chat／Trabalho／Multimídia／Jogos／Desenvolvimento／IA e design | Navigateurs／Messagerie／Travail／Multimédia／Jeux／Développement／IA et design | Browser／Chat／Arbeit／Medien／Spiele／Entwicklung／KI & Design |

## 各語言的寫法

- 以英文的意思為準，繁體中文當參考；要像當地軟體的介面，不逐字翻。每種語言的 JSON 檔就是那種語言的正式文字，文件不另外抄一份。
- 引號：简体中文 “ ”、日本語 「 」、한국어 “ ”、Español “ ”、Português “ ”、Français « »（內側用不換行空格 U+00A0）、Deutsch „ “。法文的 : ; ? ! % 前面也用 U+00A0；Español 與 Deutsch 的 % 前面用一般空格，其他語言不空格。省略號一律 …。中文與日文的冒號用全形。
- 語氣：简体中文不用「您」；日本語句子用です・ます，按鈕與標題用名詞或動詞原形；한국어句子用 합니다 體；Español 用 tú 的命令式；Português 用 você 的命令式；Français 用 vous，按鈕用原形動詞；Deutsch 句子用 Sie，按鈕用原形動詞。
- 數量：西、葡、法、德的 1 用單數（aplicación、aplicativo、application、App），其他數字用複數；法文的 0 也用單數。中、日、韓不分。相關的動詞與形容詞也要一致。
- 提到別的按鈕時，要和那個按鈕的文字完全相同（例如 AppNotFound 裡的 BrowseFiles、EmptyGroupHint 裡的 AddApps、NoGroups 裡的 NewGroup、NoGroupsInstalled 裡的 SettingsTitle、ShowDotsHint 裡的 SwitchToOpenWindows）。
- 拖曳時游標旁的說明是一句短語，寫「放開會怎樣」，結尾不加句號，名稱照各語言的引號：DropIntoGroup 是「加入「{group}」」（en：Add to “{group}”），動詞和 DropToAdd 相同（zh-Hans 添加、ja 追加、ko 추가、es Agregar、pt-BR Adicionar、fr Ajouter、de hinzufügen）。放不進去時說原因：OnlyFiles、GroupIsFull、AlreadyInGroup，後兩句和群組頁共用。放在 App 圖示上是 OpenWith「用「{app}」開啟」（en：Open with “{app}”），用各語言的 Windows「開啟檔案」的說法（zh-Hans 用…打开、ja で開く、ko 앱으로 열기、es Abrir con、pt-BR Abrir com、fr Ouvrir avec、de Mit … öffnen）。拖圖示排順序時，放開會換位置是 MoveHere「移到這裡」（en：Move here），放開什麼都不改（位置沒變，或拖到整組外面）是 PutBack「放回原位」（en：Put back）；兩句都不寫名稱，因為圖示就在游標下。拖到另一個群組的工作列按鈕上是 MoveToGroup「移到「{group}」」（en：Move to “{group}”），動詞和 MoveHere 相同（zh-Hans 移到、ja 移動、ko 이동、es Mover、pt-BR Mover、fr Déplacer、de verschieben）；那一組已經有同一個時是 AlreadyInThatGroup「「{group}」裡已經有了」（en：Already in “{group}”），不用 AlreadyInGroup，因為那一句沒有說是哪一組；放滿時用 GroupIsFull。檔案太多時的 TooManyFiles 是完整的句子，接在 CannotOpen 的 {reason}，要有句號。
- groups.json、appId、path、id、UTF-8、\\u、TaskbarPop、Windows 不翻譯。Shift 鍵照當地鍵盤的寫法：Español 用 Mayús、Français 用 Maj、Deutsch 用 Umschalt，其他用 Shift。Deutsch 說明文字裡的 id 寫成 ID。
- 說明群組 id 的規則時，西、葡、法、德要寫明不含重音字母（a-z）。
- English：引號用 “ ”，省略號用 …，數量 1 用單數（`1 app`、`1 app wasn’t added`），Windows 的指令名稱用 Pin to taskbar、Unpin from taskbar。CannotOpenShortcutsFolder 裡的捷徑資料夾不加引號：Couldn’t open the shortcuts folder。
- 한국어：代入的名稱後面不直接接會隨尾音變化的助詞（을／를、이／가），先接一個固定的名詞，例如「“{group}” 그룹을」。
- 語言本身的名稱（見規格 3）在任何語言下都用自己的文字，不翻譯。
