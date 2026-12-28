using System.Runtime.InteropServices;
using System.Windows.Interop;
using TaskbarPop.Core;
using TaskbarPop.Shell;

namespace TaskbarPop.Tests;

/// <summary>視窗都沒有顯示出來，只查詢它們的屬性。</summary>
public sealed class OpenWindowsTests : IDisposable
{
    private const int ToolWindow = 0x80;
    private const int Topmost = 0x8;
    private const int AppWindow = 0x40000;
    private const int NoActivate = 0x08000000;
    private const int Minimized = 0x20000000;

    private static readonly string Notepad = Path.Combine(Environment.SystemDirectory, "notepad.exe");

    private readonly TempFolder _temp = new();

    public void Dispose() => _temp.Dispose();

    private static void Run(Action<OpenWindows> test, bool useTaskbarRules = true) => Sta.Run(() =>
    {
        using var windows = new OpenWindows(useTaskbarRules);
        test(windows);
    });

    /* ---------- 項目 ---------- */

    private static PopItem PathItem(string path) => new("項目", null, path);

    private string Shortcut(string target, string arguments)
    {
        // WScript.Shell 只能用系統字碼頁有的字，英文的 Windows 存不了中文檔名。
        var path = _temp.File("shortcut.lnk");
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell")!)!;
        var link = shell.CreateShortcut(path);
        link.TargetPath = target;
        link.Arguments = arguments;
        link.Save();
        return path;
    }

    [Fact]
    public void Executable_is_recognized_by_its_path() => Run(windows =>
        Assert.Equal(new AppIdentity(null, @"D:\P\PTTStar.exe", IsPath: true), windows.IdentityOf(PathItem("D:/P/PTTStar.exe"))));

    [Theory]
    [InlineData("", false)]
    [InlineData("a.txt", true)]
    public void Shortcut_is_recognized_by_its_target(string arguments, bool hasArguments) => Run(windows =>
    {
        var identity = windows.IdentityOf(PathItem(Shortcut(Notepad, arguments)));

        Assert.Equal(Notepad, identity.Target, ignoreCase: true);
        Assert.Equal(hasArguments, identity.HasArguments);
        Assert.True(identity.IsPath);
    });

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Shortcut_with_its_own_app_id_keeps_it(bool useTaskbarRules) => Run(windows =>
    {
        var path = _temp.File("開發.lnk");
        ShortcutWriter.Write(path, "dev", Notepad, "");

        Assert.Equal("TaskbarPop.Group.dev", windows.IdentityOf(PathItem(path)).Id);
    }, useTaskbarRules);

    [Fact]
    public void Files_folders_and_urls_have_no_identity() => Run(windows =>
    {
        File.WriteAllText(_temp.File("README.md"), "");
        Directory.CreateDirectory(_temp.File("資料夾.exe"));

        Assert.Equal(AppIdentity.None, windows.IdentityOf(PathItem(_temp.File("README.md"))));
        Assert.Equal(AppIdentity.None, windows.IdentityOf(PathItem(_temp.File("資料夾.exe"))));
        Assert.Equal(AppIdentity.None, windows.IdentityOf(PathItem("https://example.com/a.exe")));
        Assert.Equal(AppIdentity.None, windows.IdentityOf(PathItem(Shortcut(_temp.File("README.md"), ""))));
        Assert.Equal(AppIdentity.None, windows.IdentityOf(PathItem(Shortcut(_temp.Path, ""))));
    });

    [Fact]
    public void Unreadable_shortcuts_are_marked_as_not_found() => Run(windows =>
    {
        File.WriteAllText(_temp.File("壞掉.lnk"), "not a shortcut");
        var notFound = new AppIdentity(null, null, NotFound: true);

        Assert.Equal(notFound, windows.IdentityOf(PathItem(_temp.File("壞掉.lnk"))));
        Assert.Equal(notFound, windows.IdentityOf(PathItem(_temp.File("沒有.lnk"))));
    });

    [Fact]
    public async Task Invalid_paths_have_no_identity_and_do_not_stop_the_others()
    {
        var withNull = PathItem("C:\\X\\a\0b.exe");
        var tooLong = PathItem($@"C:\X\{new string('a', 40000)}.lnk");
        var normal = PathItem(Notepad);

        var search = await WindowSwitcher.SearchAsync([withNull, tooLong, normal], CancellationToken.None);

        Assert.Equal(AppIdentity.None, search.Identities[withNull]);
        Assert.Equal(AppIdentity.None, search.Identities[tooLong]);
        Assert.Equal(new AppIdentity(null, Notepad, IsPath: true, CanRunAsAdmin: true), search.Identities[normal]);
    }

    // Windows 內建的捷徑：命令提示字元沒有參數，「Windows 工具」有。
    [Fact]
    public void App_id_brings_its_launch_target() => Run(windows =>
    {
        var cmd = windows.IdentityOf(new PopItem("命令提示字元", $@"{SystemFolder}\cmd.exe", null));
        Assert.Equal(Path.Combine(Environment.SystemDirectory, "cmd.exe"), cmd.Id, ignoreCase: true);
        Assert.Equal(Path.Combine(Environment.SystemDirectory, "cmd.exe"), cmd.Target, ignoreCase: true);
        Assert.False(cmd.HasArguments);
        Assert.False(cmd.IsPath);

        var tools = windows.IdentityOf(new PopItem("Windows 工具", "Microsoft.Windows.AdministrativeTools", null));
        Assert.Equal(Path.Combine(Environment.SystemDirectory, "control.exe"), tools.Target, ignoreCase: true);
        Assert.True(tools.HasArguments);
    });

    [Fact]
    public void Unknown_app_id_is_still_compared_by_id_and_marked_as_not_found() => Run(windows =>
        Assert.Equal(
            new AppIdentity("TaskbarPop.Tests.NoSuchApp", null, NotFound: true),
            windows.IdentityOf(new PopItem("舊 App", "TaskbarPop.Tests.NoSuchApp", null))));

    /* ---------- 能不能用系統管理員身分啟動：只查詢，不啟動 ---------- */

    [Theory]
    [InlineData(@"C:\X\a.exe", true)]
    [InlineData(@"C:\X\A.BAT", true)]
    [InlineData(@"C:\X\a.msc", true)]
    [InlineData(@"C:\X\a.txt", false)]
    [InlineData(@"C:\X\沒有.lnk", false)]
    [InlineData("C:\\X\\a\0b.exe", false)]
    [InlineData("https://example.com/a.exe", false)]
    public void Only_programs_can_run_as_administrator(string path, bool expected) =>
        Sta.Run(() => Assert.Equal(expected, OpenWindows.CanRunAsAdmin(PathItem(path))));

    [Fact]
    public void Folders_and_shortcuts_follow_what_they_really_are() => Sta.Run(() =>
    {
        Directory.CreateDirectory(_temp.File("資料夾.exe"));
        File.WriteAllText(_temp.File("README.md"), "");

        Assert.False(OpenWindows.CanRunAsAdmin(PathItem(_temp.File("資料夾.exe"))));
        Assert.True(OpenWindows.CanRunAsAdmin(PathItem(Shortcut(Notepad, "a.txt"))));
        Assert.False(OpenWindows.CanRunAsAdmin(PathItem(Shortcut(_temp.File("README.md"), ""))));
        Assert.False(OpenWindows.CanRunAsAdmin(PathItem(Shortcut(_temp.Path, ""))));
    });

    // 命令提示字元是一般的程式，檔案總管沒有執行檔，最後一個不存在。
    [Theory]
    [InlineData(SystemFolder + @"\cmd.exe", true)]
    [InlineData("Microsoft.Windows.Explorer", false)]
    [InlineData("TaskbarPop.Tests.NoSuchApp", false)]
    public void App_id_that_starts_a_program_can_run_as_administrator(string appId, bool expected) =>
        Sta.Run(() => Assert.Equal(expected, OpenWindows.CanRunAsAdmin(new PopItem("App", appId, null))));

    // 設定是一般的商店 App；GitHub 的主機沒有把它列在 App 清單裡時也一樣是 false。
    [Fact]
    public void Store_apps_cannot_run_as_administrator() => Sta.Run(() => Assert.False(OpenWindows.CanRunAsAdmin(
        new PopItem("設定", "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", null))));

    // 包成商店 App 的桌面程式沒有啟動目標，只能靠它的種類判斷。GitHub 的主機沒有這個版本的記事本。
    [Fact]
    [Trait("Needs", "Windows 11")]
    public void Desktop_programs_packaged_as_store_apps_can_run_as_administrator() => Sta.Run(() => Assert.True(
        OpenWindows.CanRunAsAdmin(new PopItem("記事本", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", null))));

    [Theory]
    [InlineData("https://example.com")]
    [InlineData("https://example.com/a.exe")]
    public void Shortcuts_to_web_pages_cannot_run_as_administrator(string url) => Sta.Run(() =>
    {
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell")!)!;
        var link = shell.CreateShortcut(_temp.File("web.lnk"));
        link.TargetPath = url;
        link.Save();

        Assert.False(OpenWindows.CanRunAsAdmin(PathItem(_temp.File("web.lnk"))));
    });

    /* ---------- 識別碼裡的已知資料夾 ---------- */

    private const string SystemFolder = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}";
    private const string ProgramFilesFolder = "{6D809377-6AF0-444B-8957-A3773F02200E}";

    [Fact]
    public void Known_folder_in_an_id_becomes_its_real_path()
    {
        var programFiles = Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);

        Assert.Equal(Path.Combine(Environment.SystemDirectory, "cmd.exe"), OpenWindows.WithRealPath($@"{SystemFolder}\cmd.exe"), ignoreCase: true);
        Assert.Equal($@"{programFiles}\dotnet\dotnet.exe", OpenWindows.WithRealPath($@"{ProgramFilesFolder}\dotnet\dotnet.exe"), ignoreCase: true);
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("Chrome")]
    [InlineData(@"C:\X\LineLauncher.exe")]
    [InlineData(@"{00000000-1111-2222-3333-444444444444}\a.exe")]
    [InlineData(@"{not-a-guid}\a.exe")]
    [InlineData(SystemFolder)]
    [InlineData(SystemFolder + ".App")]
    public void Other_ids_are_kept(string? id) => Assert.Equal(id, OpenWindows.WithRealPath(id));

    // 視窗的執行檔是測試程式，所以只可能是靠識別碼對到的。
    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Window_id_with_a_known_folder_matches_the_real_path(bool useTaskbarRules) => Run(windows =>
    {
        using var window = Hidden();
        SetAppId(window.Handle, $@"{SystemFolder}\notepad.exe");
        var open = windows.Describe(window.Handle);

        Assert.True(WindowMatch.Belongs(open, windows.IdentityOf(PathItem(Notepad))));
        Assert.True(WindowMatch.Belongs(open, windows.IdentityOf(PathItem(Shortcut(Notepad, "")))));
        Assert.True(WindowMatch.Belongs(open, windows.IdentityOf(new PopItem("記事本", $@"{SystemFolder}\notepad.exe", null))));
        Assert.False(WindowMatch.Belongs(open, windows.IdentityOf(PathItem(Path.Combine(Environment.SystemDirectory, "cmd.exe")))));
    }, useTaskbarRules);

    /* ---------- 視窗 ---------- */

    private static HwndSource Hidden(int extendedStyle = 0, int style = 0, nint owner = 0) =>
        new(new HwndSourceParameters("", 100, 100) { WindowStyle = style, ExtendedWindowStyle = extendedStyle, ParentWindow = owner });

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void Window_id_set_by_the_app_is_read(bool useTaskbarRules) => Run(windows =>
    {
        using var window = Hidden();
        SetAppId(window.Handle, "TaskbarPop.Tests.Window");

        Assert.Equal(
            new OpenWindow(window.Handle, "TaskbarPop.Tests.Window", Environment.ProcessPath),
            windows.Describe(window.Handle));
    }, useTaskbarRules);

    [Fact]
    public void Window_without_an_id_gets_one_only_from_the_taskbar_rules()
    {
        Run(windows =>
        {
            using var window = Hidden();
            Assert.EndsWith(Path.GetFileName(Environment.ProcessPath!), windows.Describe(window.Handle).Id, StringComparison.OrdinalIgnoreCase);
        });
        Run(windows =>
        {
            using var window = Hidden();
            Assert.Equal(new OpenWindow(window.Handle, null, Environment.ProcessPath), windows.Describe(window.Handle));
        }, useTaskbarRules: false);
    }

    [Fact]
    public void Topmost_and_minimized_windows_are_marked() => Run(windows =>
    {
        using var topmost = Hidden(extendedStyle: Topmost);
        using var minimized = Hidden(style: Minimized);

        Assert.Equal((true, false), (windows.Describe(topmost.Handle).IsTopmost, windows.Describe(topmost.Handle).IsMinimized));
        Assert.Equal((false, true), (windows.Describe(minimized.Handle).IsTopmost, windows.Describe(minimized.Handle).IsMinimized));
    });

    [Fact]
    public void Traits_come_from_the_window_and_hidden_windows_are_not_listed() => Run(windows =>
    {
        using var plain = Hidden();
        using var tool = Hidden(extendedStyle: ToolWindow);
        using var inactive = Hidden(extendedStyle: NoActivate);
        using var forced = Hidden(extendedStyle: AppWindow);
        using var owned = Hidden(style: unchecked((int)0x80000000), owner: plain.Handle);

        Assert.Equal(new WindowTraits(), windows.TraitsOf(plain.Handle));
        Assert.Equal(new WindowTraits { IsTool = true }, windows.TraitsOf(tool.Handle));
        Assert.Equal(new WindowTraits { IsNoActivate = true }, windows.TraitsOf(inactive.Handle));
        Assert.Equal(new WindowTraits { IsForced = true }, windows.TraitsOf(forced.Handle));
        Assert.Equal(new WindowTraits { HasOwner = true }, windows.TraitsOf(owned.Handle));
        Assert.DoesNotContain(windows.List(), window => window.Handle == plain.Handle || window.Handle == forced.Handle);
    });

    private static void SetAppId(nint window, string id)
    {
        var storeId = typeof(IPropertyStore).GUID;
        SHGetPropertyStoreForWindow(window, ref storeId, out var store);
        var key = new PropertyKey { FormatId = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), PropertyId = 5 };
        var value = new PropVariant { Type = 31, Pointer = Marshal.StringToCoTaskMemUni(id) };
        try
        {
            store.SetValue(ref key, ref value);
        }
        finally
        {
            Marshal.FreeCoTaskMem(value.Pointer);
            Marshal.ReleaseComObject(store);
        }
    }

    [StructLayout(LayoutKind.Sequential, Pack = 4)]
    private struct PropertyKey
    {
        public Guid FormatId;
        public uint PropertyId;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct PropVariant
    {
        public ushort Type;
        public ushort Reserved1;
        public ushort Reserved2;
        public ushort Reserved3;
        public nint Pointer;
        public nint Extra;
    }

    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IPropertyStore
    {
        void GetCount();
        void GetAt();
        void GetValue();
        void SetValue(ref PropertyKey key, ref PropVariant value);
    }

    [DllImport("shell32.dll", PreserveSig = false)]
    private static extern void SHGetPropertyStoreForWindow(nint window, ref Guid interfaceId, out IPropertyStore store);
}
