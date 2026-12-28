; TaskbarPop 的安裝檔，由 pack.ps1 編譯。
; 定義 Test 時是測試版：和正式版的解除安裝登錄分開，不碰開始功能表，只裝到 TASKBARPOP_HOME。

#ifdef Test
  #define AppId "TaskbarPop-Test"
  #define Home "{%TASKBARPOP_HOME}"
  #define SetupMutex "TaskbarPop-Test-Setup"
#else
  #define AppId "TaskbarPop"
  #define Home "{%USERPROFILE}\.taskbarpop"
  #define SetupMutex "TaskbarPop-Setup"
#endif

[Setup]
AppId={#AppId}
AppName=TaskbarPop
AppVersion={#AppVersion}
AppVerName=TaskbarPop {#AppVersion}
AppPublisher=TaskbarPop
#ifdef Test
; 只改「已安裝的應用程式」裡的名稱，才分得出是測試版；安裝畫面與記錄和正式版相同。
UninstallDisplayName=TaskbarPop (Test) {#AppVersion}
#endif
VersionInfoVersion={#AppVersion}
DefaultDirName={#Home}\app
; 捷徑與開機自動啟動都指向這個位置，所以固定裝在這裡，不問也不記上次的。
UsePreviousAppDir=no
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
; Windows 10 22H2。
MinVersion=10.0.19045
; 由下面的 StopApp 請程式結束，它會先存好設定。
CloseApplications=no
; 程式看到它而且有 app-old，就知道正在換檔案，不會啟動。名稱要和 update_files.rs 的 SETUP_MUTEX 相同。
SetupMutex={#SetupMutex}
WizardStyle=modern dynamic
SetupIconFile=..\crates\app\TaskbarPop.ico
UninstallDisplayIcon={app}\TaskbarPop.exe
Compression=lzma2/max
SolidCompression=yes
; 不先問語言，每次都看現在 Windows 的語言，也不記上次的。
ShowLanguageDialog=no
UsePreviousLanguage=no

[Languages]
; 依 Windows 的語言自動選，都不符合時用第一個。繁體要在簡體前面，香港與澳門才會用繁體。
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zhHant"; MessagesFile: "compiler:Languages\ChineseTraditional.isl"
Name: "zhHans"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "ptBR"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Files]
; ignoreversion：同版本重裝時也要換掉壞掉的檔案。
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs; AfterInstall: NoteInstalled

#ifndef Test
[Icons]
; 打開的是設定視窗，識別碼要和它相同（shortcuts.rs 的 settings_app_id），工作列才會當成同一個。
Name: "{autoprograms}\TaskbarPop"; Filename: "{app}\TaskbarPop.exe"; AppUserModelID: "TaskbarPop.Settings"
#endif

[Run]
; 這裡比 ssPostInstall 早執行，所以由第一項的 BeforeInstall 記下檔案都換好了。
Filename: "{app}\TaskbarPop.exe"; Parameters: "--after-install"; BeforeInstall: FinishReplacing
; 已經在使用的人，更新後要和之前一樣在背景執行；第一次安裝由最下面那一項打開。
Filename: "{app}\TaskbarPop.exe"; Parameters: "--background"; Flags: nowait; Check: HasGroups
; 最後一頁的選項。兩項只會出現一項：第一次問的時候勾選；問過就不勾，使用者刪掉的桌面捷徑才不會又出現。
Filename: "{app}\TaskbarPop.exe"; Parameters: "--desktop-shortcut"; Description: "{cm:CreateDesktopIcon}"; Flags: postinstall skipifsilent; Check: not WasDesktopOffered
Filename: "{app}\TaskbarPop.exe"; Parameters: "--desktop-shortcut"; Description: "{cm:CreateDesktopIcon}"; Flags: postinstall skipifsilent unchecked; Check: WasDesktopOffered
Filename: "{app}\TaskbarPop.exe"; Description: "{cm:LaunchProgram,TaskbarPop}"; Flags: postinstall nowait skipifsilent

[Code]
const
  ExitChecks = 250; { 每次 0.1 秒。--exit 最久約 20 秒才會放棄 }
  RetryLimit = 10000; { 毫秒。防毒軟體常會暫時開著剛寫好的檔案 }
  LastRetryLimit = 60000; { 安裝檔結束前刪 app-old 用的。安裝畫面已經關了，等久一點也不會看到沒有回應的視窗 }
  DesktopOffered = 'DesktopShortcutOffered';
  COPY_FILE_NO_BUFFERING = $1000;

var
  DesktopOfferedBefore: Boolean;
  Installed: TStringList; { 這一次放進 app 的檔案，完整路徑 }
  Replacing: Boolean; { 開始換檔案了，還沒有全部換好 }
  OldAppLeft: Boolean; { 檔案都換好了，但是 app-old 還刪不掉 }

function SetEnvironmentVariable(Name, Value: String): Boolean;
  external 'SetEnvironmentVariableW@kernel32.dll stdcall';
function CopyFileEx(ExistingFile, NewFile: String; Progress, Data, Cancel: NativeUInt; Flags: DWORD): BOOL;
  external 'CopyFileExW@kernel32.dll stdcall';
function GetTickCount64: Int64;
  external 'GetTickCount64@kernel32.dll stdcall';

function AppDir: String;
begin
  Result := ExpandConstant('{app}');
end;

{ 換檔案之前留的一份舊程式。它存在，就代表上一次安裝沒有完成 }
function OldApp: String;
begin
  Result := ExtractFileDir(AppDir) + '\app-old';
end;

{ 還沒複製完，或正在刪除的 app-old }
function PartialOldApp: String;
begin
  Result := OldApp + '.part';
end;

{ 執行中的執行檔不能寫入。不管是誰啟動的、用哪個資料夾，都看得出來 }
function IsRunning(const Exe: String): Boolean;
var
  Stream: TFileStream;
begin
  try
    Stream := TFileStream.Create(Exe, fmOpenReadWrite or fmShareDenyNone);
    Stream.Free;
    Result := False;
  except
    Result := True;
  end;
end;

{ 1.3.0 以前的版本裝壞而打不開時，.NET 會跳出訊息視窗擋住安裝；設了這個環境變數就直接結束 }
procedure RunApp(const Command: String; Wait: TExecWait);
var
  Code: Integer;
begin
  SetEnvironmentVariable('DOTNET_DISABLE_GUI_ERRORS', '1');
  if not Exec(ExpandConstant('{app}\TaskbarPop.exe'), Command, '', SW_HIDE, Wait, Code) then
    Log(Command + ' did not start: ' + SysErrorMessage(Code))
  else if Wait = ewWaitUntilTerminated then
    Log(Command + ' returned ' + IntToStr(Code));
  SetEnvironmentVariable('DOTNET_DISABLE_GUI_ERRORS', '');
end;

{ 背景程式和設定視窗是兩個執行檔，1.3.0 以前只有第一個 }
function IsAppRunning: Boolean;
begin
  Result := IsRunning(AppDir + '\TaskbarPop.exe')
    or (FileExists(AppDir + '\TaskbarPopSettings.exe') and IsRunning(AppDir + '\TaskbarPopSettings.exe'));
end;

{ 請裝好的那一份程式結束，等到真的結束才回來。等不到時回 False }
function AskToExit: Boolean;
var
  I: Integer;
begin
  Result := True;
  RunApp('--exit', ewNoWait);
  for I := 1 to ExitChecks do
  begin
    if not IsAppRunning then
    begin
      Log('TaskbarPop is not running.');
      Exit;
    end;
    Sleep(100);
  end;
  Log('TaskbarPop is still running.');
  Result := False;
end;

{ 等不到程式結束就問使用者要不要再試。回 False 代表它還在執行，這時不能動任何檔案 }
function StopApp(const StillRunning: String): Boolean;
begin
  Result := True;
  while Result and FileExists(AppDir + '\TaskbarPop.exe') do
  begin
    if AskToExit then
      Exit;
    Result := SuppressibleMsgBox(StillRunning, mbError, MB_OKCANCEL, IDCANCEL) = IDOK;
  end;
end;

function HasGroups: Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\..\groups.json'));
end;

{ 已經有一份在執行時，新的那一份會自己結束 }
procedure StartInBackground;
begin
  if HasGroups and FileExists(AppDir + '\TaskbarPop.exe') then
    RunApp('--background', ewNoWait);
end;

{ 列出 Root 裡的檔案與資料夾，都是相對路徑，外層的資料夾在前面。有資料夾讀不到時回 False，不能當成是空的 }
function ListTree(const Root, Folder: String; Files, Folders: TStringList): Boolean;
var
  Item: TFindRec;
begin
  Result := FindFirst(Root + '\' + Folder + '*', Item);
  if not Result then
  begin
    Log('Could not list ' + Root + '\' + Folder);
    Exit;
  end;
  try
    repeat
      if (Item.Attributes and FILE_ATTRIBUTE_DIRECTORY) = 0 then
        Files.Add(Folder + Item.Name)
      else if (Item.Name <> '.') and (Item.Name <> '..') then
      begin
        Folders.Add(Folder + Item.Name);
        if not ListTree(Root, Folder + Item.Name + '\', Files, Folders) then
          Result := False;
      end;
    until not FindNext(Item);
  finally
    FindClose(Item);
  end;
end;

{ 直接寫到磁碟，不留在記憶體裡：接著就斷電時，檔案才會是完整的 }
function CopyToDisk(const Source, Dest: String): Boolean;
begin
  Result := CopyFileEx(Source, Dest, 0, 0, 0, COPY_FILE_NO_BUFFERING);
  if not Result then
    Log('Could not copy ' + Source + ' to ' + Dest + ': ' + SysErrorMessage(DLLGetLastError));
end;

{ 先改名再刪除，刪到一半停下時才不會留下不完整的 app-old }
function RemoveOldApp(Limit: Integer): Boolean;
var
  Started: Int64;
begin
  Started := GetTickCount64;
  repeat
    DelTree(PartialOldApp, True, True, True);
    Result := RenameFile(OldApp, PartialOldApp);
    if not Result then
      Sleep(200);
  until Result or (GetTickCount64 - Started > Limit);
  if not Result then
    Log('Could not remove ' + OldApp)
  else if not DelTree(PartialOldApp, True, True, True) then
    Log('Could not delete everything in ' + PartialOldApp);
end;

function CopyApp: Boolean;
var
  Files, Folders: TStringList;
  Started: Int64;
  I: Integer;
begin
  Files := TStringList.Create;
  Folders := TStringList.Create;
  try
    DelTree(PartialOldApp, True, True, True);
    { 刪不乾淨時不能用，裡面的舊檔案會被當成這一版的 }
    Result := not DirExists(PartialOldApp) and CreateDir(PartialOldApp) and ListTree(AppDir, '', Files, Folders);
    for I := 0 to Folders.Count - 1 do
      Result := Result and CreateDir(PartialOldApp + '\' + Folders[I]);
    for I := 0 to Files.Count - 1 do
      Result := Result and CopyToDisk(AppDir + '\' + Files[I], PartialOldApp + '\' + Files[I]);
  finally
    Folders.Free;
    Files.Free;
  end;
  Started := GetTickCount64;
  while Result and not RenameFile(PartialOldApp, OldApp) do
  begin
    Sleep(200);
    Result := GetTickCount64 - Started <= RetryLimit;
  end;
  if Result then
    Log('Backed up to ' + OldApp)
  else
  begin
    Log('Could not back up to ' + OldApp);
    DelTree(PartialOldApp, True, True, True);
  end;
end;

function IsSame(const A, B: String): Boolean;
begin
  try
    Result := FileExists(A) and FileExists(B) and (GetSHA256OfFile(A) = GetSHA256OfFile(B));
  except
    Log(GetExceptionMessage);
    Result := False;
  end;
end;

{ 內容相同的檔案不碰，所以被占用而沒有換掉的不影響還原。回 True 代表 app 的每個檔案都和 app-old 相同 }
function RestoreFiles: Boolean;
var
  Files, Folders, OldFiles, OldFolders: TStringList;
  I: Integer;
begin
  Files := TStringList.Create;
  Folders := TStringList.Create;
  OldFiles := TStringList.Create;
  OldFolders := TStringList.Create;
  try
    ForceDirectories(AppDir);
    { 要先確定 app-old 都讀得到，否則沒讀到的會被當成多出來的而刪掉 }
    Result := ListTree(OldApp, '', OldFiles, OldFolders) and ListTree(AppDir, '', Files, Folders);
    if not Result then
      Exit;
    for I := 0 to OldFolders.Count - 1 do
      ForceDirectories(AppDir + '\' + OldFolders[I]);
    for I := 0 to OldFiles.Count - 1 do
      if not IsSame(OldApp + '\' + OldFiles[I], AppDir + '\' + OldFiles[I]) then
      begin
        if CopyToDisk(OldApp + '\' + OldFiles[I], AppDir + '\' + OldFiles[I])
          and IsSame(OldApp + '\' + OldFiles[I], AppDir + '\' + OldFiles[I]) then
          Log('Restored ' + OldFiles[I])
        else
          Result := False;
      end;
    for I := 0 to Files.Count - 1 do
      if OldFiles.IndexOf(Files[I]) < 0 then
      begin
        if DeleteFile(AppDir + '\' + Files[I]) then
          Log('Deleted ' + Files[I])
        else
        begin
          Log('Could not delete ' + Files[I]);
          Result := False;
        end;
      end;
    { 裡面的資料夾要先刪 }
    for I := Folders.Count - 1 downto 0 do
      if OldFolders.IndexOf(Folders[I]) < 0 then
        RemoveDir(AppDir + '\' + Folders[I]);
  finally
    OldFolders.Free;
    OldFiles.Free;
    Folders.Free;
    Files.Free;
  end;
end;

{ 沒有裝完時，把 app 換回 app-old 的內容。換不回去時留著 app-old，再執行一次安裝檔就會修好 }
procedure RestoreOldApp;
var
  Started: Int64;
  Restored: Boolean;
begin
  Log('The installation did not finish. Restoring the previous version.');
  if FileExists(AppDir + '\TaskbarPop.exe') and IsAppRunning then
    AskToExit;
  Restored := RestoreFiles;
  { 第一輪要比對全部的檔案，會花好幾秒，所以比完才開始算 }
  Started := GetTickCount64;
  while not Restored and (GetTickCount64 - Started <= RetryLimit) do
  begin
    Sleep(500);
    Restored := RestoreFiles;
  end;
  if not Restored then
    Log('Could not restore the previous version. It is still in ' + OldApp)
  else if RemoveOldApp(LastRetryLimit) then
  begin
    Log('Restored the previous version.');
    StartInBackground;
  end;
end;

procedure NoteInstalled;
begin
  Installed.Add(ExpandConstant(CurrentFileName));
end;

{ 刪掉上一版才有的檔案，例如 1.3.0 的 .NET。刪不掉的不影響使用，下次安裝時會再刪 }
procedure RemoveLeftovers;
var
  Files, Folders: TStringList;
  I: Integer;
begin
  Files := TStringList.Create;
  Folders := TStringList.Create;
  try
    ListTree(AppDir, '', Files, Folders);
    for I := 0 to Files.Count - 1 do
      { unins000 是解除安裝用的 }
      if (Pos('unins', Lowercase(Files[I])) <> 1) and (Installed.IndexOf(AppDir + '\' + Files[I]) < 0) then
      begin
        if DeleteFile(AppDir + '\' + Files[I]) then
          Log('Removed ' + Files[I])
        else
          Log('Could not remove ' + Files[I]);
      end;
    { 還有檔案的資料夾刪不掉，所以不用檢查。裡面的資料夾要先刪 }
    for I := Folders.Count - 1 downto 0 do
      RemoveDir(AppDir + '\' + Folders[I]);
  finally
    Folders.Free;
    Files.Free;
  end;
end;

{ 新的檔案都換好了，執行任何東西之前 }
procedure FinishReplacing;
begin
  Replacing := False;
  RemoveLeftovers;
  OldAppLeft := DirExists(OldApp) and not RemoveOldApp(RetryLimit);
end;

function InitializeSetup: Boolean;
begin
  Installed := TStringList.Create;
  Log('Language: ' + ActiveLanguage);
  Result := True;
#ifdef Test
  if GetEnv('TASKBARPOP_HOME') = '' then
  begin
    Log('The test build needs TASKBARPOP_HOME.');
    Result := False;
  end;
#endif
end;

{ 要在這裡先讀：最後一頁出現之前，RegisterPreviousData 就已經寫入這一次的了 }
procedure InitializeWizard;
begin
  DesktopOfferedBefore := GetPreviousData(DesktopOffered, '') = '1';
end;

function WasDesktopOffered: Boolean;
begin
  Result := DesktopOfferedBefore;
end;

{ 每次安裝都會重寫整筆登錄，所以之前記的也要再寫一次。安靜安裝沒有最後一頁，不算問過 }
procedure RegisterPreviousData(PreviousDataKey: Integer);
begin
  if DesktopOfferedBefore or not WizardSilent then
    SetPreviousData(PreviousDataKey, DesktopOffered, '1');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  StillRunning: String;
  BackedUp: Boolean;
begin
  Result := '';
  BackedUp := False;
  { 上一次沒有裝完時 app 裡可能新舊混在一起，之前留的那一份才是完整的 }
  if DirExists(OldApp) then
    Log('The previous installation did not finish. Keeping ' + OldApp)
  else if DirExists(AppDir) then
  begin
    BackedUp := CopyApp;
    if not BackedUp then
    begin
      Result := SetupMessage(msgErrorCopying) + #13#10 + OldApp;
      Exit;
    end;
  end;
  StillRunning := FmtMessage(SetupMessage(msgSetupAppRunningError), ['TaskbarPop']);
  if StopApp(StillRunning) then
  begin
    Replacing := DirExists(OldApp);
    Exit;
  end;
  Result := StillRunning;
  { 還沒有動任何檔案。占用執行檔的可能是別的程式，TaskbarPop 自己已經結束了 }
  if BackedUp and RemoveOldApp(RetryLimit) then
    StartInBackground;
end;

{ 不管有沒有裝完，安裝檔結束前都會呼叫 }
procedure DeinitializeSetup;
begin
  if Replacing then
    RestoreOldApp
  { app-old 還在時，[Run] 啟動的那一份以為正在換檔案，已經自己結束了 }
  else if OldAppLeft and RemoveOldApp(LastRetryLimit) then
    StartInBackground;
end;

#ifdef Test
{ --before-uninstall 會照 TASKBARPOP_HOME 清理，沒有設定時清的是真的桌面與開始功能表。
  所以它不是安裝時的那一個就不解除安裝，也不執行 TaskbarPop.exe }
function InitializeUninstall: Boolean;
var
  Home, App: String;
begin
  Home := GetEnv('TASKBARPOP_HOME');
  App := ExpandFileName(ExpandConstant('{app}'));
  { 只有空白時，TaskbarPop.exe 也當成沒有設定 }
  Result := (Trim(Home) <> '') and PathSame(App, AddBackslash(ExpandFileName(Home)) + 'app');
  if not Result then
    Log('The test build needs TASKBARPOP_HOME to be the parent folder of ' + App + ', but it is "' + Home + '".');
end;
#endif

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  { 使用者確認之後、刪除任何東西之前 }
  if CurUninstallStep = usAppMutexCheck then
  begin
    if not StopApp(FmtMessage(SetupMessage(msgUninstallAppRunningError), ['TaskbarPop'])) then
      Abort;
  end;
  { 執行檔還在的時候，請它清掉自己產生的捷徑、圖示與開機自動啟動。清不掉也要能解除安裝，
    原因寫在 error.log；程式打不開時不會有 error.log，只能看解除安裝的記錄 }
  if CurUninstallStep = usUninstall then
    RunApp('--before-uninstall', ewWaitUntilTerminated);
  { 不能寫在 [UninstallDelete]：安裝到一半失敗時 Inno 也會照它清理，會先刪掉還原要用的 app-old }
  if CurUninstallStep = usPostUninstall then
  begin
    DelTree(OldApp, True, True, True);
    DelTree(PartialOldApp, True, True, True);
  end;
end;
