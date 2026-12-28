using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;
using TaskbarPop.Core;

namespace TaskbarPop.Shell;

internal sealed record ShortcutInfo(
    string Target, string Arguments, string WorkingDirectory, string IconPath, int IconIndex, string? AppUserModelId);

/// <summary>產生與讀回群組與設定視窗的捷徑。ShellLink 是 STA 元件，請在 STA 執行緒呼叫。</summary>
internal static class ShortcutWriter
{
    public const string ExeName = "TaskbarPop.exe";
    public const string AppUserModelIdPrefix = "TaskbarPop.";
    public const string SettingsAppUserModelId = AppUserModelIdPrefix + "Settings";

    private const string SettingsArgument = "--settings";
    private const string GroupArgument = "--group ";
    // 和安裝檔放在開始功能表的那一個相同，不跟著語言。
    private const string DesktopFileName = "TaskbarPop.lnk";
    private const int RawPath = 0x4;
    private const ushort StringVariant = 31; // VT_LPWSTR

    /// <summary>每種語言的設定捷徑名稱，不含副檔名。</summary>
    private static IEnumerable<string> SettingsNames => Languages.All.Select(l => l.Texts.SettingsTitle);

    public static string AppUserModelIdFor(string groupId) => $"{AppUserModelIdPrefix}Group.{groupId}";

    /// <summary>
    /// 為每個群組產生圖示與捷徑，回傳群組 id 對應的捷徑路徑。
    /// emptyGroups 是還沒放 App 的群組：不產生捷徑，但是已經有的留著不動。
    /// removeOld 為 true 時，再移除群組已不存在或已改名的舊捷徑；設定檔有錯時要傳 false。
    /// </summary>
    public static IReadOnlyDictionary<string, string> Rebuild(
        IReadOnlyList<PopGroup> groups, IReadOnlyList<PopGroup> emptyGroups,
        string exePath, string shortcutsFolder, string iconsFolder, bool removeOld = true)
    {
        Directory.CreateDirectory(shortcutsFolder);
        var names = GroupFileNames.For(groups);
        var isKept = KeptGroups(names.Keys, emptyGroups, removeOld);
        var written = new Dictionary<string, string>();
        foreach (var group in groups)
        {
            var iconPath = Path.Combine(iconsFolder, $"{group.Id}.ico");
            if (CustomIcons.Load(group.Icon, CustomIcons.Side) is { } custom)
                GroupIcon.WriteCustom(iconPath, custom);
            else
                GroupIcon.Write(iconPath, group.Items.Take(4).Select(item => ShellIcon.Load(item, GroupIcon.SourceSize)).ToList());

            var path = AvailablePath(shortcutsFolder, names[group.Id], group.Id, isKept);
            Write(path, group.Id, exePath, iconPath);
            written[group.Id] = path;
        }

        if (removeOld)
            RemoveOld(shortcutsFolder, written, isKept);
        return written;
    }

    /// <summary>
    /// 更新開始功能表的群組捷徑，讓名稱與內容和 shortcuts 裡的相同。只處理已經在那裡的群組，以及 add 指定的群組。
    /// 沒有捷徑剩下時連資料夾一起移除。
    /// </summary>
    /// <param name="shortcuts">Rebuild 的結果。</param>
    /// <param name="removeOld">和 Rebuild 相同：設定檔有錯時要傳 false。</param>
    public static void UpdateStartMenu(
        string folder, IReadOnlyDictionary<string, string> shortcuts, IReadOnlyList<PopGroup> emptyGroups,
        string exePath, string iconsFolder, IReadOnlyCollection<string> add, bool removeOld = true)
    {
        var isKept = KeptGroups(shortcuts.Keys, emptyGroups, removeOld);
        var written = new Dictionary<string, string>();
        foreach (var id in GroupIds(folder).Union(add).Where(shortcuts.ContainsKey))
        {
            Directory.CreateDirectory(folder);
            var path = AvailablePath(folder, Path.GetFileNameWithoutExtension(shortcuts[id]), id, isKept);
            Write(path, id, exePath, Path.Combine(iconsFolder, $"{id}.ico"));
            written[id] = path;
        }
        if (removeOld)
            RemoveOld(folder, written, isKept);
        RemoveIfEmpty(folder);
    }

    /// <summary>把一個群組的捷徑從開始功能表移除，別的檔案不動。</summary>
    public static void RemoveFromStartMenu(string folder, string groupId)
    {
        foreach (var (path, id) in OwnGroups(folder))
        {
            if (id == groupId)
                File.Delete(path);
        }
        RemoveIfEmpty(folder);
    }

    /// <summary>
    /// 解除安裝時用：移除所有指向 exePath 的群組與設定捷徑，沒有東西剩下時連資料夾一起移除。
    /// 目標是別的位置的 TaskbarPop.exe、或使用者自己的檔案都不動。
    /// </summary>
    /// <param name="log">其中一個刪不掉時記下原因，其他的照樣要刪。</param>
    public static void RemoveOwn(string folder, string exePath, Action<Exception> log)
    {
        if (!Directory.Exists(folder))
            return;
        foreach (var path in Directory.GetFiles(folder, "*.lnk"))
        {
            try
            {
                if ((OwnGroupId(path) is not null || IsSettings(path)) && PointsTo(path, exePath))
                    File.Delete(path);
            }
            catch (Exception ex)
            {
                log(ex);
            }
        }
        RemoveIfEmpty(folder);
    }

    /// <summary>
    /// 在桌面放一個打開 TaskbarPop 的捷徑，內容和安裝檔放在開始功能表的那一個相同。
    /// 同名的檔案指向別的程式就丟 IOException，不覆寫。
    /// </summary>
    public static void WriteDesktop(string desktop, string exePath)
    {
        Directory.CreateDirectory(desktop);
        var path = Path.Combine(desktop, DesktopFileName);
        if (File.Exists(path) && OwnArguments(path) is null)
            throw AlreadyTaken(path);
        Write(path, exePath, "", "", SettingsAppUserModelId);
    }

    /// <summary>移除 WriteDesktop 放的捷徑；指向別的位置時不動。桌面的其他檔案與桌面資料夾本身也都不動。</summary>
    public static void RemoveFromDesktop(string desktop, string exePath)
    {
        var path = Path.Combine(desktop, DesktopFileName);
        if (File.Exists(path) && OwnArguments(path) is not null && PointsTo(path, exePath))
            File.Delete(path);
    }

    private static bool PointsTo(string path, string exePath) =>
        string.Equals(Read(path).Target, exePath, StringComparison.OrdinalIgnoreCase);

    /// <summary>這個 AppUserModelID 的群組捷徑的路徑，不管檔名；沒有時是 null。</summary>
    public static string? Find(string folder, string appId) =>
        OwnGroups(folder).Where(own => AppUserModelIdFor(own.GroupId) == appId).Select(own => own.Path).FirstOrDefault();

    /// <summary>群組有沒有 TaskbarPop 產生的捷徑，不管檔名。</summary>
    public static bool Exists(string folder, string groupId) => GroupIds(folder).Contains(groupId);

    /// <summary>資料夾裡有 TaskbarPop 產生的捷徑的群組，不管檔名；資料夾不存在時是空的。</summary>
    public static IReadOnlySet<string> GroupIds(string folder) => OwnGroups(folder).Select(own => own.GroupId).ToHashSet();

    /// <summary>這些群組的捷徑不能覆寫或移除：還沒放 App 的；設定檔有錯時，還有設定檔裡找不到的。</summary>
    private static Func<string, bool> KeptGroups(IEnumerable<string> groups, IReadOnlyList<PopGroup> emptyGroups, bool removeOld)
    {
        if (!removeOld)
        {
            var known = groups.ToHashSet();
            return id => !known.Contains(id);
        }
        var empty = emptyGroups.Select(g => g.Id).ToHashSet();
        return empty.Contains;
    }

    /// <summary>
    /// 產生打開設定視窗的捷徑，檔名用目前的語言，再移除其他語言名稱的；回傳路徑。
    /// 同名的檔案不是設定捷徑就丟 IOException，原本的都留著。
    /// </summary>
    public static string WriteSettings(string shortcutsFolder, string exePath) =>
        WriteSettings(shortcutsFolder, exePath, Texts.Current.SettingsTitle);

    /// <summary>
    /// 設定捷徑的檔名不是目前的語言時改名，回傳有沒有改。沒有找到其他語言名稱的就什麼都不做：使用者可能自己刪掉了。
    /// 群組占用新名稱時要先呼叫 Rebuild 把名稱讓出來。例外和 WriteSettings 相同。
    /// </summary>
    public static bool RenameSettings(string shortcutsFolder, string exePath)
    {
        var name = Texts.Current.SettingsTitle;
        if (OtherSettings(shortcutsFolder, name).Count == 0)
            return false;
        WriteSettings(shortcutsFolder, exePath, name);
        return true;
    }

    private static string WriteSettings(string folder, string exePath, string name)
    {
        Directory.CreateDirectory(folder);
        var path = Path.Combine(folder, name + ".lnk");
        if (File.Exists(path) && !IsSettings(path))
            throw AlreadyTaken(path);
        Write(path, exePath, SettingsArgument, "", SettingsAppUserModelId);
        // 新的寫好才移除，失敗時至少還有一個可以用。
        OtherSettings(folder, name).ForEach(File.Delete);
        return path;
    }

    /// <summary>檔名是其他語言的設定捷徑。</summary>
    private static List<string> OtherSettings(string folder, string name) =>
        [.. SettingsNames.Where(other => other != name).Select(other => Path.Combine(folder, other + ".lnk")).Where(IsSettings)];

    public static void Write(string path, string groupId, string exePath, string iconPath) =>
        Write(path, exePath, GroupArgument + groupId, iconPath, AppUserModelIdFor(groupId));

    /// <param name="iconPath">空字串代表用執行檔的圖示。</param>
    private static void Write(string path, string exePath, string arguments, string iconPath, string appUserModelId)
    {
        var link = (IShellLink)new ShellLink();
        try
        {
            link.SetPath(exePath);
            link.SetArguments(arguments);
            link.SetWorkingDirectory(Path.GetDirectoryName(exePath)!);
            link.SetIconLocation(iconPath, 0);

            var store = (IPropertyStore)link;
            var key = AppUserModelIdKey;
            var value = new PropVariant { Type = StringVariant, Pointer = Marshal.StringToCoTaskMemUni(appUserModelId) };
            try
            {
                store.SetValue(ref key, ref value);
                store.Commit();
            }
            finally
            {
                PropVariantClear(ref value);
            }
            ((IPersistFile)link).Save(path, true);
        }
        finally
        {
            Marshal.FinalReleaseComObject(link);
        }
    }

    public static ShortcutInfo Read(string path)
    {
        var link = (IShellLink)new ShellLink();
        try
        {
            ((IPersistFile)link).Load(path, 0);
            var target = new StringBuilder(1024);
            link.GetPath(target, target.Capacity, 0, RawPath);
            var arguments = new StringBuilder(1024);
            link.GetArguments(arguments, arguments.Capacity);
            var folder = new StringBuilder(1024);
            link.GetWorkingDirectory(folder, folder.Capacity);
            var icon = new StringBuilder(1024);
            link.GetIconLocation(icon, icon.Capacity, out var iconIndex);

            var key = AppUserModelIdKey;
            ((IPropertyStore)link).GetValue(ref key, out var value);
            try
            {
                var appId = value.Type == StringVariant ? Marshal.PtrToStringUni(value.Pointer) : null;
                return new ShortcutInfo(target.ToString(), arguments.ToString(), folder.ToString(), icon.ToString(), iconIndex, appId);
            }
            finally
            {
                PropVariantClear(ref value);
            }
        }
        finally
        {
            Marshal.FinalReleaseComObject(link);
        }
    }

    // 同名的檔案若是使用者自己放的，或屬於還沒放 App 的群組，就不能蓋掉；設定捷徑的名稱不管哪種語言也都要讓出來。改用加上 id 的檔名。
    private static string AvailablePath(string folder, string name, string groupId, Func<string, bool> isKept)
    {
        foreach (var candidate in new[] { name, $"{name} ({groupId})" })
        {
            if (SettingsNames.Contains(candidate, StringComparer.OrdinalIgnoreCase))
                continue;
            var path = Path.Combine(folder, candidate + ".lnk");
            if (!File.Exists(path) || (OwnGroupId(path) is { } owner && !isKept(owner)))
                return path;
        }
        throw AlreadyTaken(Path.Combine(folder, name + ".lnk"));
    }

    private static IOException AlreadyTaken(string path) => new(Texts.Current.ShortcutNameTaken(path));

    private static List<(string Path, string GroupId)> OwnGroups(string folder)
    {
        var own = new List<(string, string)>();
        if (!Directory.Exists(folder))
            return own;
        foreach (var path in Directory.GetFiles(folder, "*.lnk"))
        {
            if (OwnGroupId(path) is { } id)
                own.Add((path, id));
        }
        return own;
    }

    /// <summary>移除群組已不存在或已改名的舊捷徑。</summary>
    private static void RemoveOld(string folder, Dictionary<string, string> written, Func<string, bool> isKept)
    {
        foreach (var (path, id) in OwnGroups(folder))
        {
            if (!isKept(id) && !string.Equals(written.GetValueOrDefault(id), path, StringComparison.OrdinalIgnoreCase))
                File.Delete(path);
        }
    }

    private static void RemoveIfEmpty(string folder)
    {
        if (!Directory.Exists(folder) || Directory.EnumerateFileSystemEntries(folder).Any())
            return;
        try
        {
            Directory.Delete(folder);
        }
        // 可能正被檔案總管開著。留下空資料夾沒有影響，下次更新時再刪。
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
        }
    }

    /// <summary>是 TaskbarPop 產生的群組捷徑時回群組 id，否則回 null。</summary>
    private static string? OwnGroupId(string path) =>
        OwnArguments(path) is { } arguments && arguments.StartsWith(GroupArgument, StringComparison.Ordinal)
            ? arguments[GroupArgument.Length..].Trim()
            : null;

    /// <summary>是 TaskbarPop 產生的設定捷徑。群組捷徑與使用者自己的檔案都不算，不能覆寫或移除。</summary>
    private static bool IsSettings(string path) => File.Exists(path) && OwnArguments(path)?.Trim() == SettingsArgument;

    /// <summary>捷徑指向 TaskbarPop.exe 時回它的參數，否則回 null。</summary>
    private static string? OwnArguments(string path)
    {
        ShortcutInfo info;
        try
        {
            info = Read(path);
        }
        // 讀不懂的檔案一律當成別人的，保留不動。
        catch (Exception)
        {
            return null;
        }
        return string.Equals(Path.GetFileName(info.Target), ExeName, StringComparison.OrdinalIgnoreCase) ? info.Arguments : null;
    }

    private static PropertyKey AppUserModelIdKey => new()
    {
        FormatId = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"),
        PropertyId = 5,
    };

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

    [ComImport, Guid("00021401-0000-0000-C000-000000000046")]
    private class ShellLink;

    [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellLink
    {
        void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder file, int capacity, nint findData, int flags);
        void GetIDList(out nint idList);
        void SetIDList(nint idList);
        void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder text, int capacity);
        void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string text);
        void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder folder, int capacity);
        void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string folder);
        void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder arguments, int capacity);
        void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string arguments);
        void GetHotkey(out short hotkey);
        void SetHotkey(short hotkey);
        void GetShowCmd(out int command);
        void SetShowCmd(int command);
        void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path, int capacity, out int index);
        void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string path, int index);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string path, int reserved);
        void Resolve(nint window, int flags);
        void SetPath([MarshalAs(UnmanagedType.LPWStr)] string file);
    }

    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IPropertyStore
    {
        void GetCount(out uint count);
        void GetAt(uint index, out PropertyKey key);
        void GetValue(ref PropertyKey key, out PropVariant value);
        void SetValue(ref PropertyKey key, ref PropVariant value);
        void Commit();
    }

    [DllImport("ole32.dll")]
    private static extern int PropVariantClear(ref PropVariant value);
}
