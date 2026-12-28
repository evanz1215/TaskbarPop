#Requires -Version 7.3

<#
.SYNOPSIS
用測試版與本機伺服器檢查自動更新：真的從 9.0.0 更新到 9.0.1，以及取消、檔案被改過、裝不了、斷電、舊檔案被占用與解除安裝。程式都在看不見的桌面執行，不會出現視窗，也不搶焦點，執行時可以照常用電腦。只連 127.0.0.1，不碰真的設定、開始功能表與正在執行的 TaskbarPop；「已安裝的應用程式」裡會暫時多一個 TaskbarPop (Test)。目前的網路設成計量付費時，自動更新的檢查會失敗。
.PARAMETER OldSource
1.3.0 原始碼的資料夾。指定時多檢查從 1.3.0 更新到這一版。
.PARAMETER Packages
放測試版安裝檔的資料夾。裡面還沒有就打包一份並留著，下次指定同一個資料夾就不用再打包，但是改了程式之後要換一個。不填就用暫存的，用完刪掉。
#>
param([string]$Packages, [string]$OldSource)

$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.IO.Pipes;
using System.Net;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using System.Threading;

/// <summary>在看不見的桌面執行的程序；它再啟動的程序也在那裡。</summary>
public sealed class HiddenProcess {
    const string DesktopName = "TaskbarPop-verify-update";
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Startup { public int Size; public string Reserved, Desktop, Title; public int X, Y, Width, Height, Columns, Rows, Fill, Flags; public short Show, Size2; public IntPtr Data, Input, Output, Error; }
    [StructLayout(LayoutKind.Sequential)] struct Info { public IntPtr Process, Thread; public int ProcessId, ThreadId; }
    delegate bool WindowFound(IntPtr window, IntPtr data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateDesktopW(string name, IntPtr device, IntPtr mode, int flags, uint access, IntPtr security);
    [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr desktop, WindowFound found, IntPtr data);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CreateProcessW(string app, StringBuilder command, IntPtr process, IntPtr thread, bool inherit, int flags, IntPtr environment, string folder, ref Startup startup, out Info info);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr handle, uint ms);
    [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr handle, out int code);
    static readonly IntPtr Desktop = CreateDesktopW(DesktopName, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero);

    IntPtr handle;
    public int Id;

    public static HiddenProcess Start(string command, string folder) {
        // 沒有這個桌面時不能啟動，否則會開在使用者的桌面。
        if (Desktop == IntPtr.Zero) throw new InvalidOperationException("Could not create the hidden desktop.");
        var startup = new Startup { Size = Marshal.SizeOf<Startup>(), Desktop = DesktopName };
        Info info;
        if (!CreateProcessW(null, new StringBuilder(command), IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, folder, ref startup, out info)) throw new Win32Exception();
        return new HiddenProcess { handle = info.Process, Id = info.ProcessId };
    }
    public bool Exited(uint ms) { return WaitForSingleObject(handle, ms) == 0; }
    public int Code { get { int code; GetExitCodeProcess(handle, out code); return code; } }

    /// <summary>哪些程序有看得到的視窗。</summary>
    public static int[] WithWindows(bool onHiddenDesktop) {
        var found = new List<int>();
        EnumDesktopWindows(onHiddenDesktop ? Desktop : IntPtr.Zero, (window, _) => {
            int process;
            if (IsWindowVisible(window)) { GetWindowThreadProcessId(window, out process); found.Add(process); }
            return true;
        }, IntPtr.Zero);
        return found.ToArray();
    }
}

/// <summary>和設定視窗一樣，把要求送給背景程式。</summary>
public static class UpdateRequest {
    public static bool Send(string home, string text) {
        // 名稱的算法和 InstanceNames 相同。
        var hash = 14695981039346656037;
        foreach (var c in home.ToUpperInvariant()) hash = unchecked((hash ^ c) * 1099511628211);
        var name = $"TaskbarPop-{WindowsIdentity.GetCurrent().User.Value}-{hash:x16}";
        // 執行檔第一次在新的位置執行時，防毒軟體可能要先掃描半分鐘。
        for (var tries = 0; tries < 150; tries++) {
            using var pipe = new NamedPipeClientStream(".", name, PipeDirection.Out, PipeOptions.CurrentUserOnly);
            try { pipe.Connect(500); pipe.Write(Encoding.UTF8.GetBytes(text)); return true; }
            catch (Exception ex) when (ex is TimeoutException or IOException) { Thread.Sleep(100); }
        }
        return false;
    }
}

/// <summary>代替發布頁的伺服器，記下要了哪些檔案。</summary>
public sealed class UpdateServer {
    readonly TcpListener listener = new TcpListener(IPAddress.Loopback, 0);
    public readonly ConcurrentQueue<string> Requests = new ConcurrentQueue<string>();
    public readonly ConcurrentDictionary<string, byte[]> Files = new ConcurrentDictionary<string, byte[]>();
    /// <summary>每送 1 MB 停多久，毫秒。</summary>
    public volatile int Delay;
    public int Port { get { return ((IPEndPoint)listener.LocalEndpoint).Port; } }

    public UpdateServer() {
        listener.Start();
        Run(() => { while (true) { var client = listener.AcceptTcpClient(); Run(() => Answer(client)); } });
    }
    static void Run(Action action) {
        new Thread(() => {
            try { action(); }
            // 取消下載時對方會直接斷線。
            catch (Exception ex) when (ex is IOException or SocketException) { }
        }) { IsBackground = true }.Start();
    }
    void Answer(TcpClient client) {
        using (client)
        using (var stream = client.GetStream()) {
            var request = "";
            while (!request.EndsWith("\r\n\r\n")) {
                var next = stream.ReadByte();
                if (next < 0) return;
                request += (char)next;
            }
            var path = request.Split(' ')[1];
            Requests.Enqueue(path);
            byte[] content;
            var found = Files.TryGetValue(path, out content);
            if (!found) content = new byte[0];
            stream.Write(Encoding.ASCII.GetBytes($"HTTP/1.1 {(found ? "200 OK" : "404 Not Found")}\r\nContent-Length: {content.Length}\r\nConnection: close\r\n\r\n"));
            for (var sent = 0; sent < content.Length; sent += 1 << 20) {
                stream.Write(content, sent, Math.Min(1 << 20, content.Length - sent));
                if (Delay > 0) Thread.Sleep(Delay);
            }
        }
    }
}
'@

$root = Split-Path $PSScriptRoot
$temp = Join-Path ([IO.Path]::GetTempPath()) "taskbarpop-verify-update-$([guid]::NewGuid().ToString('N'))"
$data = Join-Path $temp 'home'
$keys = Join-Path $temp 'keys'
$app = Join-Path $data 'app'
$old = Join-Path $data 'app-old'
$updates = Join-Path $data 'updates'
$download = Join-Path $updates 'TaskbarPop-Setup-9.0.1.exe'
$errorLog = Join-Path $data 'error.log'
$registry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\TaskbarPop-Test_is1'
$Packages = if ($Packages) { $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Packages) } else { Join-Path $temp 'packages' }
$variables = 'TASKBARPOP_HOME', 'TASKBARPOP_TRAY', 'TASKBARPOP_TRACE', 'TASKBARPOP_UPDATE_URL', 'TASKBARPOP_UPDATE_WAIT', 'TASKBARPOP_UPDATE_IDLE', 'TASKBARPOP_UPDATE_FULLSCREEN'
$script:failed = 0

function Check([string]$name, [bool]$ok, [string]$detail = '') {
    if (-not $ok) { $script:failed++ }
    Write-Host ("{0} {1} {2}" -f $(if ($ok) { '[通過]' } else { '[失敗]' }), $name, $detail)
}
function Wait-Until([scriptblock]$condition, [int]$ms = 20000) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($watch.ElapsedMilliseconds -lt $ms) {
        if (& $condition) { return $true }
        Start-Sleep -Milliseconds 50
    }
    $false
}
# 只有由這個腳本啟動的，不含使用者正在用的那一份。
function Get-Mine { @(Get-Process TaskbarPop, TaskbarPopSettings -ErrorAction Ignore | Where-Object { $_.Path -like "$app\*" -or $_.Path -like "$Packages\*" }) }
function Get-SettingsWindow {
    $visible = [HiddenProcess]::WithWindows($true)
    @(Get-CimInstance Win32_Process -Filter "Name = 'TaskbarPopSettings.exe'" | Where-Object { $_.ExecutablePath -like "$app\*" -and $visible -contains $_.ProcessId } | ForEach-Object ProcessId)
}
function Start-App([string]$arguments, [string]$folder = $app) { [HiddenProcess]::Start("`"$folder\TaskbarPop.exe`" $arguments", $temp) }
function Stop-App([string]$folder = $app) {
    $exit = Start-App '--exit' $folder
    if (-not $exit.Exited(30000) -or $exit.Code -ne 0 -or -not (Wait-Until { (Get-Mine).Count -eq 0 })) { throw 'TaskbarPop 沒有結束。' }
}
# 剛啟動的那一份可能只是發現已經有一份而自己結束，所以等 3 秒再看。
function Test-Running([int]$count = 1) { Start-Sleep 3; (Get-Mine).Count -eq $count }
function Get-Hashes([string]$folder) { @(Get-ChildItem $folder -Recurse -File -Force | Sort-Object FullName | ForEach-Object { "$($_.FullName.Substring($folder.Length)) $((Get-FileHash -LiteralPath $_.FullName).Hash)" }) }
function Test-Same([string[]]$a, [string[]]$b) { $a.Count -ge 5 -and -not (Compare-Object $a $b) }
# 安裝後會多出解除安裝用的檔案，所以只看安裝檔裡有的。
function Test-Installed([string]$version) {
    (Get-Item "$app\TaskbarPop.exe").VersionInfo.ProductVersion -eq $version -and
        -not (Compare-Object (Get-Hashes "$Packages\$version\app") (Get-Hashes $app) | Where-Object SideIndicator -eq '<=')
}
function Test-NoBackup { -not (Test-Path $old) -and -not (Test-Path "$old.part") }
function Get-Updates { @(Get-ChildItem $updates -File -Force -ErrorAction Ignore | ForEach-Object Name | Sort-Object) -join ', ' }
function Get-State {
    try {
        # 不能擋住背景程式換掉這個檔案。
        $file = [IO.File]::Open("$updates\state.json", 'Open', 'Read', 'ReadWrite, Delete')
        try { [IO.StreamReader]::new($file).ReadToEnd() | ConvertFrom-Json } finally { $file.Dispose() }
    }
    catch { $null }
}
# 換過執行檔之後第一次啟動也可能很慢，見 UpdateRequest。
function Wait-State([string]$status, [int]$ms = 120000) {
    $reached = Wait-Until { (Get-State).status -ceq $status } $ms
    if (-not $reached) { Write-Host "  等不到 $status，目前是 $((Get-State).status)" }
    $reached
}
function Send-Request([string]$text) { if (-not [UpdateRequest]::Send($data, $text)) { throw "背景程式沒有收到 $text。" } }
function Wait-Setup {
    $started = Wait-Until { Get-Process 'TaskbarPop-Setup-9.0.1*' -ErrorAction Ignore } 60000
    $started -and (Wait-Until { -not (Get-Process 'TaskbarPop-Setup-9.0.1*' -ErrorAction Ignore) } 180000)
}
function Start-Setup([string]$version, [string]$log) {
    [HiddenProcess]::Start("`"$Packages\$version\TaskbarPop-Setup-$version-test.exe`" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=`"$temp\$log.log`"", $temp)
}
function Get-ExitCode([HiddenProcess]$setup) {
    if (-not $setup.Exited(180000)) { throw '安裝檔沒有結束。' }
    $setup.Code
}
function Install([string]$version, [string]$log) { Get-ExitCode (Start-Setup $version $log) }
# Wait 是背景程式多久看一次有沒有事要做。預設是電腦有人在用，而且不會自己檢查，只聽要求。
function Set-Conditions([int]$Wait = 100000, [int]$Idle = 0, [int]$FullScreen = 0) {
    $env:TASKBARPOP_UPDATE_WAIT, $env:TASKBARPOP_UPDATE_IDLE, $env:TASKBARPOP_UPDATE_FULLSCREEN = $Wait, $Idle, $FullScreen
}
# 什麼都沒檢查過的 9.0.0，沒有在執行。
function Reset-App {
    if ((Get-Mine).Count -gt 0) { Stop-App }
    Set-Conditions
    if (-not (Test-Installed '9.0.0')) {
        if ((Install '9.0.0' 'reset') -ne 0 -or -not (Test-Running)) { throw '裝不回 9.0.0。' }
        Stop-App
    }
    # 防毒軟體可能還開著剛用過的安裝檔。
    if (-not (Wait-Until { Remove-Item $updates -Recurse -Force -ErrorAction Ignore; -not (Test-Path $updates) })) { throw "刪不掉 $updates。" }
}
function Hold-File([string]$name) { [IO.File]::Open("$app\$name", 'Open', 'Read', 'Read') }
# 執行檔裡有沒有這段文字。
function Test-Text([string]$path, [string]$text) { [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($path)).Contains($text) }

if ((Test-Path $registry) -and (Test-Path (Get-ItemProperty $registry).InstallLocation)) { throw '這台電腦已經裝了測試版，請先解除安裝。' }
$previous = @{}
foreach ($name in $variables) { $previous[$name] = [Environment]::GetEnvironmentVariable($name); Set-Item "env:$name" $null }
$ping = $null
$lock = $null
$null = New-Item $data, $Packages -ItemType Directory -Force

try {
    if (-not (Test-Path "$Packages\9.0.1\TaskbarPop-update.json")) {
        Write-Host '--- 打包測試版'
        & (Join-Path $PSScriptRoot 'new-update-key.ps1') -PrivateKey "$keys\test.pem" -PublicKey "$keys\test.pub"
        if ($OldSource) {
            & (Join-Path $OldSource 'scripts\pack.ps1') -Test -Version '1.3.0' -Output "$Packages\1.3.0" -PrivateKey "$keys\test.pem" -PublicKey "$keys\test.pub" | Out-Null
        }
        foreach ($version in '9.0.0', '9.0.1') {
            & (Join-Path $PSScriptRoot 'pack.ps1') -Test -Fast -Version $version -Output "$Packages\$version" -PrivateKey "$keys\test.pem" -PublicKey "$keys\test.pub" | Out-Null
        }
        Remove-Item $keys -Recurse -Force
    }

    Write-Host '--- 測試用的環境變數'
    cargo build --quiet --locked --manifest-path (Join-Path $root 'Cargo.toml') --target-dir (Join-Path $root 'target\pack-check') -p taskbarpop-app --features official
    if ($LASTEXITCODE -ne 0) { throw '正式版建置失敗。' }
    $official = Join-Path $root 'target\pack-check\debug\TaskbarPop.exe'
    foreach ($name in $variables -like 'TASKBARPOP_UPDATE_*') {
        Check "$name 只在測試版裡" ((Test-Text "$Packages\9.0.1\app\TaskbarPop.exe" $name) -and -not (Test-Text "$official" $name))
    }
    Check '用同樣的方法，正式版裡找得到 TASKBARPOP_HOME' (Test-Text "$official" 'TASKBARPOP_HOME')

    $server = [UpdateServer]::new()
    $manifestPath = '/releases/latest/download/TaskbarPop-update.json'
    $setupPath = '/releases/download/v9.0.1/TaskbarPop-Setup-9.0.1.exe'
    $good = [IO.File]::ReadAllBytes("$Packages\9.0.1\TaskbarPop-Setup-9.0.1-test.exe")
    $changed = [byte[]]$good.Clone()
    $changed[1000000] = $changed[1000000] -bxor 1
    $server.Files[$manifestPath] = [IO.File]::ReadAllBytes("$Packages\9.0.1\TaskbarPop-update.json")
    $server.Files[$setupPath] = $good
    $env:TASKBARPOP_HOME = $data
    $env:TASKBARPOP_UPDATE_URL = "http://127.0.0.1:$($server.Port)/releases"

    Write-Host '--- 全新安裝'
    Set-Conditions
    $code = Install '9.0.0' 'fresh'
    Check '全新安裝成功，沒有 app-old' ($code -eq 0 -and (Test-NoBackup) -and (Test-Installed '9.0.0') -and (Get-Mine).Count -eq 0) "結束碼 $code"

    [IO.File]::WriteAllText("$temp\x.cmd", 'rem')
    @{ groups = @(@{ id = 'dev'; name = 'Dev'; items = @(@{ name = 'X'; path = "$temp\x.cmd" }) }) } | ConvertTo-Json -Depth 5 | Set-Content "$data\groups.json"
    [IO.File]::WriteAllText("$data\settings.json", '{ "style": "fan", "autoUpdate": "on", "note": [1, 2.0] }')
    $files = { (Get-FileHash "$data\groups.json").Hash + (Get-FileHash "$data\settings.json").Hash }
    $filesBefore = & $files
    $appBefore = Get-Hashes $app

    Write-Host '--- 不是裝好的那一份'
    Set-Conditions -Wait 1 -Idle 1000
    $null = Start-App '--background' "$Packages\9.0.0\app"
    Send-Request 'check-update'
    Send-Request 'update-now'
    Start-Sleep 5
    Check '從別的位置執行時 0 次連線' ((Get-Mine).Count -eq 1 -and $server.Requests.Count -eq 0 -and -not (Test-Path $updates)) "$($server.Requests.Count) 次"
    Stop-App "$Packages\9.0.0\app"

    Write-Host '--- 檢查、下載與取消'
    Set-Conditions
    $null = Start-App '--background'
    Send-Request 'check-update'
    Check '檢查後知道有新版，還沒下載' ((Wait-State 'available') -and (Get-State).manifest.version -eq '9.0.1' -and ($server.Requests -join ' ') -eq $manifestPath)
    $server.Delay = 300
    Send-Request 'update-now'
    $downloading = Wait-Until { $s = Get-State; $s.status -ceq 'downloading' -and $s.percent -ge 5 }
    Send-Request 'cancel-update'
    Check '下載中看得到百分比，取消後回到有新版，不留下檔案' ($downloading -and (Wait-State 'available') -and (Get-Updates) -eq 'state.json') (Get-Updates)
    $server.Delay = 0

    Write-Host '--- 安裝檔被改過'
    $server.Files[$setupPath] = $changed
    Send-Request 'update-now'
    Check '下載到被改過的安裝檔就拒絕' ((Wait-State 'downloadFailed') -and (Get-Updates) -eq 'state.json') (Get-Updates)
    $server.Files[$setupPath] = $good
    Reset-App
    Set-Conditions -Wait 1 -Idle 1000 -FullScreen 1
    $null = Start-App '--background'
    $ready = Wait-State 'ready'
    Start-Sleep 3
    Check '自動檢查並下載好了，有全螢幕程式時不安裝' ($ready -and (Get-State).status -ceq 'ready' -and (Get-FileHash $download).Hash -eq (Get-State).manifest.sha256) (Get-Updates)
    [IO.File]::WriteAllBytes($download, $changed)
    Send-Request 'update-now'
    Check '下載後才被改過，安裝前也會拒絕' ((Wait-State 'downloadFailed') -and (Get-Updates) -eq 'state.json') (Get-Updates)
    Check '拒絕後還是原本的程式在執行' ((Test-Same $appBefore (Get-Hashes $app)) -and (Test-Running))

    Write-Host '--- 裝不了：TaskbarPop.exe 一直被占用'
    Reset-App
    $null = Start-App '--background'
    Send-Request 'check-update'
    $null = Wait-State 'available'
    $lock = Hold-File 'TaskbarPop.exe'
    Send-Request 'update-now'
    $ended = Wait-Setup
    $lock.Dispose()
    Check '安裝檔結束，狀態是安裝失敗' ($ended -and (Wait-State 'installFailed') -and (Get-State).installAttempts -eq 1)
    Check '每個檔案都和更新前相同，沒有 app-old' ((Test-Same $appBefore (Get-Hashes $app)) -and (Test-NoBackup))
    Check '舊版在背景執行，設定視窗也打開了' ((Wait-Until { (Get-SettingsWindow).Count -eq 1 }) -and (Test-Running 2))

    Write-Host '--- 裝不了：一個檔案一直開著，另一個程式的工作目錄是 app'
    Reset-App
    Set-Conditions -Wait 1 -Idle 1000
    $ping = [HiddenProcess]::Start('ping -n 900 127.0.0.1', $app)
    $lock = Hold-File 'licenses\THIRD-PARTY-NOTICES.txt'
    $null = Start-App '--background'
    $ended = Wait-Setup
    $lock.Dispose()
    Stop-Process -Id $ping.Id
    $ping = $null
    Check '安裝檔結束，狀態是安裝失敗' ($ended -and (Wait-State 'installFailed'))
    Check '真的換過檔案又換回來' ((Test-Path "$updates\install.log") -and (Get-Content "$updates\install.log" -Raw).Contains('Restored TaskbarPop.exe'))
    Check '每個檔案都和更新前相同，沒有 app-old' ((Test-Same $appBefore (Get-Hashes $app)) -and (Test-NoBackup))
    Start-Sleep 3
    Check '舊版在背景執行，沒有打開設定視窗，也沒有馬上再裝一次' ((Test-Running) -and (Get-SettingsWindow).Count -eq 0 -and (Get-State).status -ceq 'installFailed' -and (Get-State).installAttempts -eq 1)

    Write-Host '--- 安裝檔正在換檔案'
    Stop-App
    $stateBefore = (Get-FileHash "$updates\state.json").Hash
    $null = New-Item $old -ItemType Directory
    $mutex = [Threading.Mutex]::new($false, 'TaskbarPop-Test-Setup')
    foreach ($arguments in '--background', '--group dev', '--settings', '') {
        $process = Start-App $arguments
        Check "這時啟動就直接結束（$(if ($arguments) { $arguments } else { '沒有參數' })）" ($process.Exited(10000) -and $process.Code -eq 0 -and (Wait-Until { (Get-Mine).Count -eq 0 } 5000))
    }
    $mutex.Dispose()
    Check '沒有改狀態' ((Get-FileHash "$updates\state.json").Hash -eq $stateBefore)
    Remove-Item $old

    Write-Host '--- 換到一半斷電'
    Copy-Item $app $old -Recurse
    Copy-Item "$Packages\9.0.1\app\licenses\THIRD-PARTY-NOTICES.txt" "$app\licenses" -Force
    Remove-Item "$app\TaskbarPopSettings.exe"
    [IO.File]::WriteAllText("$app\TaskbarPop.exe", 'broken')
    $code = Install '9.0.1' 'repair'
    Check '再執行一次安裝檔就修好' ($code -eq 0 -and (Test-NoBackup) -and (Test-Installed '9.0.1') -and (Test-Running)) "結束碼 $code"

    Write-Host '--- 換好之後 app-old 還被占用'
    Reset-App
    $null = Start-App '--background'
    Send-Request 'check-update'
    $null = Wait-State 'available'
    Stop-App
    # 和自動更新啟動安裝檔時相同的狀態；自己執行安裝檔才拿得到結束碼。
    [IO.File]::WriteAllText("$updates\state.json", [IO.File]::ReadAllText("$updates\state.json").Replace('"available"', '"installing"'))
    $installing = (Get-State).status -ceq 'installing'
    $setup = Start-Setup '9.0.1' 'held'
    if (-not (Wait-Until { Test-Path $old } 60000)) { throw '沒有出現 app-old。' }
    $lock = [IO.File]::Open("$old\TaskbarPop.exe", 'Open', 'Read', 'Read')
    $gaveUp = Wait-Until { (Get-Content "$temp\held.log" -Raw -ErrorAction Ignore) -like '*Could not remove*' } 120000
    Start-Sleep 3
    $lock.Dispose()
    $code = Get-ExitCode $setup
    Check '放開後刪掉 app-old，9.0.1 在背景執行，狀態是最新版' ($installing -and $gaveUp -and $code -eq 0 -and (Test-NoBackup) -and (Test-Installed '9.0.1') -and (Wait-State 'upToDate') -and (Test-Running)) "結束碼 $code，記錄有寫刪不掉：$gaveUp，app-old 還在：$(Test-Path $old)，執行中 $((Get-Mine).Count) 份，狀態 $((Get-State).status)"

    Write-Host '--- 自動更新'
    Reset-App
    $errorsBefore = (Get-Item $errorLog -ErrorAction Ignore).Length
    Set-Conditions -Wait 1 -Idle 1000
    $first = Start-App '--background'
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $ended = Wait-Setup
    Check '9.0.0 自動變成 9.0.1，沒有 app-old' ($ended -and (Wait-State 'upToDate') -and (Test-Installed '9.0.1') -and (Test-NoBackup)) ("{0:N0} 秒" -f $watch.Elapsed.TotalSeconds)
    Check '新版在背景執行，沒有打開設定視窗' ((Test-Running) -and (Get-Mine)[0].Id -ne $first.Id -and (Get-SettingsWindow).Count -eq 0)
    Check '群組與設定不變' ((& $files) -eq $filesBefore)
    Check '用過的安裝檔與記錄都刪掉了' (Wait-Until { (Get-Updates) -eq 'state.json' }) (Get-Updates)
    Check '沒有新的錯誤記錄' ((Get-Item $errorLog -ErrorAction Ignore).Length -eq $errorsBefore)

    Write-Host '--- 設定視窗開著時按立即更新'
    Reset-App
    $null = Start-App '--background'
    $null = Start-App '--settings'
    $opened = Wait-Until { (Get-SettingsWindow).Count -eq 1 }
    $firstSettings = Get-SettingsWindow
    Send-Request 'check-update'
    $null = Wait-State 'available'
    Send-Request 'update-now'
    $ended = Wait-Setup
    Check '更新成 9.0.1' ($opened -and $ended -and (Wait-State 'upToDate') -and (Test-Installed '9.0.1') -and (Test-NoBackup))
    $reopened = Wait-Until { (Get-SettingsWindow).Count -eq 1 }
    Check '新版在背景執行，設定視窗再打開一次' ($reopened -and (Get-SettingsWindow)[0] -ne $firstSettings[0] -and (Test-Running 2))
    Check '群組與設定不變' ((& $files) -eq $filesBefore)
    $visible = [HiddenProcess]::WithWindows($false)
    Check '使用者的桌面沒有這些視窗' ($visible.Count -gt 0 -and -not (Get-Mine | Where-Object { $visible -contains $_.Id }))

    if (Test-Path "$Packages\1.3.0") {
        Write-Host '--- 從 1.3.0 更新'
        if ((Get-Mine).Count -gt 0) { Stop-App }
        Remove-Item $updates -Recurse -Force
        Set-Conditions
        if ((Install '1.3.0' 'previous') -ne 0) { throw '裝不了 1.3.0。' }
        $isPrevious = (Get-Item "$app\TaskbarPop.dll").VersionInfo.ProductVersion.StartsWith('1.3.0')
        Stop-App
        $previousApp = Get-Hashes $app
        foreach ($locked in $true, $false) {
            if (Test-Path $updates) { Remove-Item $updates -Recurse -Force }
            $null = Start-App '--background'
            Send-Request 'check-update'
            $found = Wait-State 'available'
            if ($locked) { $lock = Hold-File 'TaskbarPop.exe' }
            Send-Request 'update-now'
            $ended = Wait-Setup
            if ($locked) {
                $lock.Dispose()
                Check '裝不了時 1.3.0 的每個檔案都還原' ($isPrevious -and $found -and $ended -and (Wait-State 'installFailed') -and (Test-Same $previousApp (Get-Hashes $app)) -and (Test-NoBackup))
                Check '1.3.0 在背景執行' (Wait-Until { @(Get-Mine | Where-Object Name -eq 'TaskbarPop').Count -ge 1 })
                Start-Sleep 3
                Stop-App
            }
        }
        Check '1.3.0 自己更新成 9.0.1' ($found -and $ended -and (Wait-State 'upToDate') -and (Test-Installed '9.0.1') -and (Test-NoBackup))
        # 按「立即更新」的人正在看設定視窗，所以更新好會再打開。
        $names = @(if (Wait-Until { (Get-SettingsWindow).Count -eq 1 }) { Get-Mine | ForEach-Object Name | Sort-Object }) -join ', '
        Check '更新後在背景執行，設定視窗也打開了' ($names -eq 'TaskbarPop, TaskbarPopSettings') $names
        $left = @(Get-ChildItem $app -Recurse -File | Where-Object Name -NotLike 'unins*').Count
        Check '.NET 的舊檔案都刪掉了' ($left -eq (Get-ChildItem "$Packages\9.0.1\app" -Recurse -File).Count -and @(Get-ChildItem $app -Recurse -Directory).Count -eq 1) "剩 $left 個檔案"
        Check '群組與設定不變' ((& $files) -eq $filesBefore)
    }

    Write-Host '--- 解除安裝'
    foreach ($name in 'TaskbarPop-Setup-9.0.0.exe', 'TaskbarPop-Setup-9.0.1.exe.part', 'install.log', 'note.txt') { [IO.File]::WriteAllText("$updates\$name", 'x') }
    $null = New-Item $old, "$old.part" -ItemType Directory
    $null = [HiddenProcess]::Start("`"$app\unins000.exe`" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART", $temp)
    $gone = Wait-Until { -not (Test-Path $registry) -and -not (Test-Path "$app\TaskbarPop.exe") -and (Test-NoBackup) } 120000
    Check '更新留下的檔案都清掉了，使用者放的檔案、群組與設定還在' ($gone -and (Get-Updates) -eq 'note.txt' -and (& $files) -eq $filesBefore) (Get-Updates)

    $errors = @(Get-Content $errorLog -ErrorAction Ignore | Where-Object { $_ -match '^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d ' })
    Check '錯誤記錄只有兩次被改過的安裝檔' ($errors.Count -eq 2 -and $errors[0].Contains('The installer does not match the manifest.') -and $errors[1].Contains('The downloaded installer does not match the manifest.')) "$($errors.Count) 筆"
    $errors | ForEach-Object { Write-Host "  $_" }
}
finally {
    ${lock}?.Dispose()
    if ($ping) { Stop-Process -Id $ping.Id -ErrorAction Ignore }
    # 裝到一半時不能去關程式或解除安裝。
    $null = Wait-Until { -not (Get-Process 'TaskbarPop-Setup-9.0.1*' -ErrorAction Ignore) } 60000
    Get-Mine | Stop-Process -Force
    if (Test-Path $keys) { Remove-Item $keys -Recurse -Force }
    if ((Test-Path "$app\unins000.exe") -and (Test-Path $registry)) {
        $null = [HiddenProcess]::Start("`"$app\unins000.exe`" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART", $temp)
        $null = Wait-Until { -not (Test-Path $registry) } 120000
    }
    foreach ($name in $variables) { Set-Item "env:$name" $previous[$name] }
    # 解除安裝檔最後還要刪掉自己。
    Start-Sleep 2
    if ($script:failed -eq 0 -and $gone) { Remove-Item $temp -Recurse -Force -ErrorAction Ignore }
    else { Write-Host "記錄留在 $temp" }
}
Write-Host "失敗 $($script:failed) 項"
exit $(if ($script:failed) { 1 } else { 0 })
