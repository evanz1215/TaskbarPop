; TaskbarPop 的安裝檔，由 pack.ps1 編譯。
; 定義 Test 時是測試版：和正式版的解除安裝登錄分開，不碰開始功能表，只裝到 TASKBARPOP_HOME。

#ifdef Test
  #define AppId "TaskbarPop-Test"
  #define Home "{%TASKBARPOP_HOME}"
#else
  #define AppId "TaskbarPop"
  #define Home "{%USERPROFILE}\.taskbarpop"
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
MinVersion=10.0.22000
; 由下面的 StopApp 請程式結束，它會先存好設定。
CloseApplications=no
WizardStyle=modern dynamic
SetupIconFile=..\src\TaskbarPop\TaskbarPop.ico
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
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

#ifndef Test
[Icons]
; 打開的是設定視窗，識別碼要和它相同（ShortcutWriter.SettingsAppUserModelId），工作列才會當成同一個。
Name: "{autoprograms}\TaskbarPop"; Filename: "{app}\TaskbarPop.exe"; AppUserModelID: "TaskbarPop.Settings"
#endif

[Run]
Filename: "{app}\TaskbarPop.exe"; Parameters: "--after-install"
; 已經在使用的人，更新後要和之前一樣在背景執行；第一次安裝由最下面那一項打開。
Filename: "{app}\TaskbarPop.exe"; Parameters: "--background"; Flags: nowait; Check: HasGroups
; 最後一頁的選項。兩項只會出現一項：第一次問的時候勾選；問過就不勾，使用者刪掉的桌面捷徑才不會又出現。
Filename: "{app}\TaskbarPop.exe"; Parameters: "--desktop-shortcut"; Description: "{cm:CreateDesktopIcon}"; Flags: postinstall skipifsilent; Check: not WasDesktopOffered
Filename: "{app}\TaskbarPop.exe"; Parameters: "--desktop-shortcut"; Description: "{cm:CreateDesktopIcon}"; Flags: postinstall skipifsilent unchecked; Check: WasDesktopOffered
Filename: "{app}\TaskbarPop.exe"; Description: "{cm:LaunchProgram,TaskbarPop}"; Flags: postinstall nowait skipifsilent

[Code]
const
  ExitChecks = 250; { 每次 0.1 秒。--exit 最久約 20 秒才會放棄 }
  DesktopOffered = 'DesktopShortcutOffered';

var
  DesktopOfferedBefore: Boolean;

function SetEnvironmentVariable(Name, Value: String): Boolean;
  external 'SetEnvironmentVariableW@kernel32.dll stdcall';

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

{ 裝壞而打不開時，.NET 會跳出訊息視窗擋住安裝；設了這個環境變數就直接結束 }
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

{ 請裝好的那一份程式結束，等到真的結束才回來。回 False 代表它還在執行，這時不能動任何檔案 }
function StopApp(const StillRunning: String): Boolean;
var
  Exe: String;
  I: Integer;
begin
  Exe := ExpandConstant('{app}\TaskbarPop.exe');
  Result := True;
  while FileExists(Exe) do
  begin
    RunApp('--exit', ewNoWait);
    for I := 1 to ExitChecks do
    begin
      if not IsRunning(Exe) then
      begin
        Log('TaskbarPop is not running.');
        Exit;
      end;
      Sleep(100);
    end;
    Log('TaskbarPop is still running.');
    if SuppressibleMsgBox(StillRunning, mbError, MB_OKCANCEL, IDCANCEL) <> IDOK then
    begin
      Result := False;
      Exit;
    end;
  end;
end;

function HasGroups: Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\..\groups.json'));
end;

function InitializeSetup: Boolean;
begin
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
begin
  StillRunning := FmtMessage(SetupMessage(msgSetupAppRunningError), ['TaskbarPop']);
  if StopApp(StillRunning) then
    Result := ''
  else
    Result := StillRunning;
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
end;
