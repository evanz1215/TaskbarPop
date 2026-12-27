using System.Runtime.InteropServices;

namespace TaskbarPop.Shell;

internal static class FileAssociation
{
    private const int IgnoreUnknown = 0x400; // ASSOCF_INIT_IGNOREUNKNOWN：沒有指定程式時不要改查「未知的檔案」
    private const int ProgramId = 20; // ASSOCSTR_PROGID

    /// <summary>這種副檔名有沒有指定用哪個程式開啟。</summary>
    /// <param name="extension">包含前面的點。</param>
    public static bool Exists(string extension)
    {
        var length = 0;
        // 沒有給緩衝區時，查得到會回 S_FALSE，查不到是負的錯誤碼。
        return AssocQueryString(IgnoreUnknown, ProgramId, extension, null, 0, ref length) >= 0;
    }

    [DllImport("shlwapi.dll", CharSet = CharSet.Unicode, EntryPoint = "AssocQueryStringW")]
    private static extern int AssocQueryString(int flags, int kind, string association, string? extra, nint result, ref int length);
}
