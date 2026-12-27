using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace TaskbarPop.Host;

/// <summary>載入 WPF 之前就要用到的 Windows 函式。</summary>
internal static class HostNative
{
    public static DateTime ProcessStartedUtc()
    {
        const nint currentProcess = -1;
        if (!GetProcessTimes(currentProcess, out var created, out _, out _, out _))
            throw new Win32Exception();
        return DateTime.FromFileTimeUtc(created);
    }

    public static int ServerProcessId(SafePipeHandle pipe) =>
        GetNamedPipeServerProcessId(pipe, out var id) ? id : throw new Win32Exception();

    [DllImport("user32.dll")]
    public static extern bool AllowSetForegroundWindow(int processId);

    /// <summary>工作列用這個識別碼分辨按鈕，要在顯示視窗之前設定。</summary>
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    public static extern void SetCurrentProcessExplicitAppUserModelID(string appId);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "MessageBoxW")]
    public static extern int MessageBox(nint owner, string text, string caption, uint type);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetNamedPipeServerProcessId(SafePipeHandle pipe, out int processId);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetProcessTimes(nint process, out long created, out long exited, out long kernel, out long user);
}
