using System.Security.Principal;
using TaskbarPop.Core;

namespace TaskbarPop.Host;

/// <summary>同一個使用者、同一個資料夾只有一份常駐程式與一份設定視窗；資料夾不同就互不相干。</summary>
internal sealed record InstanceNames(string Pipe, string Mutex)
{
    private const string ResidentProgram = "TaskbarPop";

    internal const string SettingsProgram = "TaskbarPop.Settings";

    public static InstanceNames ForResident() => Current(ResidentProgram);

    public static InstanceNames ForSettings() => Current(SettingsProgram);

    private static InstanceNames Current(string program)
    {
        using var user = WindowsIdentity.GetCurrent();
        return For(user.User!.Value, AppPaths.Home, program);
    }

    internal static InstanceNames For(string userSid, string home, string program = ResidentProgram)
    {
        var folder = Path.TrimEndingDirectorySeparator(Path.GetFullPath(home)).ToUpperInvariant();
        var name = $"{program}-{userSid}-{Hash(folder):x16}";
        return new InstanceNames(name, $@"Local\{name}");
    }

    // FNV-1a：只用來區分資料夾，不必為了它在每次點擊時載入加密元件。
    private static ulong Hash(string text)
    {
        var hash = 14695981039346656037;
        foreach (var c in text)
            hash = unchecked((hash ^ c) * 1099511628211);
        return hash;
    }
}
