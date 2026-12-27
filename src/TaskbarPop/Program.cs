using System.ComponentModel;
using System.Diagnostics;
using TaskbarPop.Core;
using TaskbarPop.Host;
using TaskbarPop.Settings;
using TaskbarPop.Update;

namespace TaskbarPop;

/// <summary>
/// 進入點。常駐程式已經在執行時，這裡只送出要求就結束，所以不能碰到 WPF 的型別，也不能讀設定或取用 Texts，否則每次點擊都要多等。
/// </summary>
internal static class Program
{
    private static readonly TimeSpan AnswerTimeout = TimeSpan.FromSeconds(10);
    private static readonly TimeSpan ExitTimeout = TimeSpan.FromSeconds(5);

    [STAThread]
    internal static int Main(string[] args)
    {
        try
        {
            var command = CommandLine.Parse(args);
            switch (command.Kind)
            {
                case CommandKind.Start:
                    return Start(AppPaths.GroupsFile, StartBackground, OpenSettings);
                case CommandKind.Group:
                    return RunOrSend(InstanceNames.ForResident(),
                        PopRequest.Open(command.GroupId!, HostNative.ProcessStartedUtc()),
                        static (pipe, request) => Resident.Run(pipe, request),
                        static () => Texts.Current.BackgroundNotResponding);
                case CommandKind.Settings:
                    return RunOrSend(InstanceNames.ForSettings(),
                        PopRequest.OpenSettings(command.GroupId),
                        static (pipe, request) => SettingsApp.Run(pipe, request),
                        static () => Texts.Current.SettingsNotResponding);
                case CommandKind.Background:
                    return StayInBackground();
                case CommandKind.Exit:
                    return ExitAll() ? 0 : 1;
                case CommandKind.Install:
                    return Installer.Run(command.OpenFolder);
                case CommandKind.AfterInstall:
                    return Installer.AfterInstall();
                case CommandKind.DesktopShortcut:
                    return Installer.AddToDesktop();
                case CommandKind.BeforeUninstall:
                    return Uninstaller.Run(ExitAll);
                default:
                    MessageDialog.Show(CommandLine.Usage);
                    return 2;
            }
        }
        catch (Exception ex)
        {
            ErrorLog.WriteAndShow(ex);
            return 1;
        }
    }

    /// <summary>還沒有 groups.json 時打開歡迎畫面，背景程式由它啟動；已經有的話，先啟動背景程式再打開設定視窗。</summary>
    /// <param name="open">參數是歡迎畫面啟動背景程式的方法；null 代表不顯示歡迎畫面。</param>
    internal static int Start(string groupsFile, Action startBackground, Func<Action?, int> open)
    {
        if (!File.Exists(groupsFile))
            return open(startBackground);
        startBackground();
        return open(null);
    }

    private static int OpenSettings(Action? startBackground) => RunOrSend(InstanceNames.ForSettings(),
        PopRequest.OpenSettings(null),
        (pipe, request) => SettingsApp.Run(pipe, request, startBackground),
        static () => Texts.Current.SettingsNotResponding);

    /// <summary>已經有一份在執行時，新的那一份會自己結束。</summary>
    private static void StartBackground()
    {
        try
        {
            using var process = Process.Start(new ProcessStartInfo(Environment.ProcessPath!) { ArgumentList = { "--background" } });
        }
        // 點群組時也會啟動它，所以設定視窗照樣可以用。
        catch (Win32Exception ex)
        {
            ErrorLog.Write(ex);
        }
    }

    /// <summary>已經有一份在執行就把要求交給它，沒有就自己成為那一份。</summary>
    /// <param name="noAnswer">等不到回應時的訊息，那時才取文字。</param>
    private static int RunOrSend(InstanceNames names, PopRequest request, Func<string, PopRequest, int> run, Func<string> noAnswer)
    {
        using var mutex = OpenMutex(names.Mutex);
        var waiting = Stopwatch.StartNew();
        // 那一份可能剛啟動還沒開始接收，也可能正好在結束，所以兩邊輪流試。
        while (waiting.Elapsed < AnswerTimeout)
        {
            if (TryOwn(mutex))
            {
                try { return RunUnlessReplacing(() => run(names.Pipe, request)); }
                finally { mutex.ReleaseMutex(); }
            }
            if (RequestPipe.Send(names.Pipe, request) is not null)
                return 0;
        }
        throw new TimeoutException(noAnswer());
    }

    private static int StayInBackground()
    {
        var names = InstanceNames.ForResident();
        using var mutex = OpenMutex(names.Mutex);
        if (!TryOwn(mutex))
            return 0;
        try { return RunUnlessReplacing(() => Resident.Run(names.Pipe, null)); }
        finally { mutex.ReleaseMutex(); }
    }

    /// <summary>安裝檔正在換檔案時直接結束，才不會占用它們；裝完會由安裝檔啟動背景程式。只送出要求的那條路不必檢查。</summary>
    private static int RunUnlessReplacing(Func<int> run) => UpdateInstaller.IsReplacingFiles() ? 0 : run();

    /// <summary>常駐程式先結束，才不會又打開設定視窗。其中一個沒有結束時，另一個照樣要結束，回傳 false。</summary>
    private static bool ExitAll()
    {
        var residentExited = Exit(InstanceNames.ForResident());
        var settingsExited = Exit(InstanceNames.ForSettings());
        return residentExited && settingsExited;
    }

    /// <summary>等到程序真的結束才回來，安裝時才能覆寫執行檔。沒有在執行時也回 true。</summary>
    private static bool Exit(InstanceNames names)
    {
        using var mutex = OpenMutex(names.Mutex);
        var waiting = Stopwatch.StartNew();
        while (waiting.Elapsed < ExitTimeout)
        {
            if (TryOwn(mutex))
            {
                mutex.ReleaseMutex();
                return true;
            }
            if (RequestPipe.Send(names.Pipe, PopRequest.Exit) is { } processId)
                return WaitForExit(processId);
        }
        return false;
    }

    private static bool WaitForExit(int processId)
    {
        try
        {
            using var process = Process.GetProcessById(processId);
            return process.WaitForExit(ExitTimeout);
        }
        // 查詢之前就已經結束了。
        catch (ArgumentException)
        {
            return true;
        }
    }

    private static Mutex OpenMutex(string name)
    {
        try
        {
            return new Mutex(false, name);
        }
        catch (UnauthorizedAccessException ex)
        {
            throw new InvalidOperationException(Texts.Current.RunningAsAdministrator, ex);
        }
    }

    private static bool TryOwn(Mutex mutex)
    {
        try { return mutex.WaitOne(0); }
        // 上一份沒有正常結束，擁有權已經轉過來了。
        catch (AbandonedMutexException) { return true; }
    }
}
