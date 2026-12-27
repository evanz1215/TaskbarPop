using TaskbarPop.Core;

namespace TaskbarPop.Tests;

/// <summary>
/// 測試期間把使用者資料夾換成暫存的，error.log 才不會寫進真的那一份。
/// 用到的測試類別要加上 [Collection(AppPaths.HomeVariable)]，才不會和其他改這個變數的測試同時跑。
/// </summary>
internal sealed class TestHome : IDisposable
{
    private readonly string? _before = Environment.GetEnvironmentVariable(AppPaths.HomeVariable);

    public TestHome(TempFolder folder) => Environment.SetEnvironmentVariable(AppPaths.HomeVariable, folder.Path);

    public static string ErrorLog => File.Exists(AppPaths.ErrorLogFile) ? File.ReadAllText(AppPaths.ErrorLogFile) : "";

    public void Dispose() => Environment.SetEnvironmentVariable(AppPaths.HomeVariable, _before);
}
