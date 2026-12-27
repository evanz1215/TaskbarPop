namespace TaskbarPop.Host;

internal static class MessageDialog
{
    // MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST：沒有主視窗，不這樣設會被其他視窗蓋住。
    private const uint Options = 0x30 | 0x10000 | 0x40000;

    public static void Show(string text) => HostNative.MessageBox(0, text, "TaskbarPop", Options);
}
