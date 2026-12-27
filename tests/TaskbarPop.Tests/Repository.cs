namespace TaskbarPop.Tests;

internal static class Repository
{
    /// <summary>原始碼的最上層資料夾，要看原始檔的測試用。</summary>
    public static string Root { get; } = Find();

    private static string Find()
    {
        for (var folder = new DirectoryInfo(AppContext.BaseDirectory); folder is not null; folder = folder.Parent)
        {
            if (File.Exists(Path.Combine(folder.FullName, "TaskbarPop.slnx")))
                return folder.FullName;
        }
        throw new DirectoryNotFoundException("找不到 TaskbarPop.slnx");
    }
}
