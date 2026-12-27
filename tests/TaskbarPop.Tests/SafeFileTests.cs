using System.Security;
using TaskbarPop.Core;

namespace TaskbarPop.Tests;

public class SafeFileTests
{
    private const string InUse = "檔案正在被其他程式使用，或沒有寫入權限。";

    [Theory]
    [InlineData(5, InUse)]
    [InlineData(32, InUse)]
    [InlineData(33, InUse)]
    [InlineData(1224, InUse)]
    [InlineData(39, "磁碟空間不足。")]
    [InlineData(112, "磁碟空間不足。")]
    [InlineData(3, "原本的訊息")]
    public void Common_windows_errors_are_explained_in_chinese(int code, string expected) =>
        Assert.Equal(expected, SafeFile.Reason(new IOException("原本的訊息", unchecked((int)0x80070000) | code)));

    [Fact]
    public void Missing_permission_is_explained_and_other_problems_keep_their_message()
    {
        Assert.Equal(InUse, SafeFile.Reason(new UnauthorizedAccessException("Access to the path is denied.")));
        Assert.Equal(InUse, SafeFile.Reason(new SecurityException("Requested registry access is not allowed.")));
        Assert.Equal("「x」已經有別的捷徑，沒有覆寫。", SafeFile.Reason(new IOException("「x」已經有別的捷徑，沒有覆寫。")));
        // 只看低 16 位元會把別種錯誤碼看成磁碟空間不足。
        Assert.Equal("別的", SafeFile.Reason(new IOException("別的", unchecked((int)0x80030070))));
    }

    [Fact]
    public void File_opened_by_another_program_is_reported_as_in_use()
    {
        using var temp = new TempFolder();
        var path = temp.File("a.json");
        File.WriteAllText(path, "舊的");
        using (new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.None))
        {
            Assert.Equal(InUse, SafeFile.Reason(Record.Exception(() => SafeFile.ReadOrNull(path))!));
            Assert.Equal(InUse, SafeFile.Reason(Record.Exception(() => SafeFile.Write(path, "新的"u8.ToArray()))!));
        }
        Assert.Equal("舊的", File.ReadAllText(path));
    }

    [Theory]
    [InlineData(5, 2)]
    [InlineData(32, 2)]
    [InlineData(33, 2)]
    [InlineData(1224, 2)]
    [InlineData(2, 1)]
    [InlineData(3, 1)]
    [InlineData(39, 1)]
    [InlineData(112, 1)]
    public void Only_files_in_use_are_tried_again(int code, int expectedAttempts)
    {
        var (attempts, retries) = (0, 0);

        var problem = Record.Exception(() => SafeFile.RetryWhileBusy(
            () => ++attempts < 2 ? throw new IOException("失敗", unchecked((int)0x80070000) | code) : attempts, () => retries++));

        Assert.Equal((expectedAttempts, expectedAttempts - 1), (attempts, retries));
        Assert.Equal(expectedAttempts == 1 ? "失敗" : null, problem?.Message);
    }

    [Fact]
    public void Temp_file_held_by_another_program_is_not_left_behind()
    {
        using var temp = new TempFolder();
        var path = temp.File("a.json");
        File.WriteAllText(path, "舊的");
        // 防毒軟體常會打開剛寫好的檔案；同一個執行緒每次都用同一個暫存檔名。
        var tempFile = SafeFile.TempFor(path);
        File.WriteAllText(tempFile, "");
        using var held = new HeldFile(tempFile, FileShare.None);
        var retries = 0;

        SafeFile.RetryWhileBusy(
            () =>
            {
                SafeFile.Write(path, "新的"u8.ToArray());
                return true;
            },
            () =>
            {
                retries++;
                held.Dispose();
            });

        Assert.Equal(1, retries);
        Assert.Equal("新的", File.ReadAllText(path));
        Assert.Equal([path], Directory.GetFiles(temp.Path));
    }
}
