using TaskbarPop.Shell;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

/// <summary>資料夾都是暫存的，不會呼叫檔案總管的元件，也不會動到真的工作列。</summary>
public sealed class Windows10PinTests : IDisposable
{
    private readonly TempFolder _temp = new();

    public void Dispose() => _temp.Dispose();

    [Theory]
    [InlineData("10.0.19045", true)]
    [InlineData("10.0.22000", false)]
    [InlineData("10.0.26300", false)]
    public void Only_windows_10_needs_it(string version, bool needed) =>
        Assert.Equal(needed, Windows10Pin.IsNeededOn(Version.Parse(version)));

    [Fact]
    public void State_follows_the_folder_of_pinned_shortcuts() => Sta.Run(() =>
    {
        var folder = _temp.File("pinned");
        var pin = new Windows10Pin(null, folder);
        Assert.Equal(PinState.NotPinned, pin.PinStateAsync("dev").Result);

        Directory.CreateDirectory(folder);
        // 檔案總管可能換掉檔名，所以看內容。
        ShortcutWriter.Write(Path.Combine(folder, "別的名稱.lnk"), "dev", @"D:\x\TaskbarPop.exe", "");
        Assert.Equal(PinState.Pinned, pin.PinStateAsync("dev").Result);
        Assert.Equal(PinState.NotPinned, pin.PinStateAsync("chat").Result);
    });

    [Fact]
    public void Nothing_is_changed_when_it_is_already_so_or_there_is_no_shortcut() => Sta.Run(() =>
    {
        var folder = _temp.File("pinned");
        Directory.CreateDirectory(folder);
        ShortcutWriter.Write(Path.Combine(folder, "開發.lnk"), "dev", @"D:\x\TaskbarPop.exe", "");
        var pin = new Windows10Pin(_temp.File("start"), folder);

        pin.UseAppId(ShortcutWriter.AppUserModelIdFor("dev"));
        Assert.True(pin.RequestAsync().Result);
        pin.UseAppId(ShortcutWriter.AppUserModelIdFor("chat"));
        Assert.False(pin.RequestAsync().Result);
        Assert.True(pin.UnpinAsync(ShortcutWriter.AppUserModelIdFor("chat")).Result);
        Assert.Equal(["開發.lnk"], Directory.GetFiles(folder).Select(Path.GetFileName));
    });
}
