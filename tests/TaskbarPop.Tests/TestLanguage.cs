using System.Globalization;
using System.Runtime.CompilerServices;
using TaskbarPop.Core;

namespace TaskbarPop.Tests;

/// <summary>
/// 測試一律用繁體中文，不看電腦的語言，也不讀使用者真的設定。
/// 要換語言的測試類別加上 [Collection(TestLanguage.Collection)]，用完 Dispose 還原。
/// </summary>
internal sealed class TestLanguage : IDisposable
{
    public const string Collection = "Language";

    private readonly CultureInfo _culture = CultureInfo.CurrentUICulture;

    /// <summary>和正式執行時一樣從 settings.json 決定，要搭配 TestHome；從還沒決定語言開始。</summary>
    public TestLanguage() => Start(Texts.ReadSettings);

    public TestLanguage(LanguageChoice choice) => Start(() => choice);

    [ModuleInitializer]
    internal static void UseChinese()
    {
        CultureInfo.DefaultThreadCurrentUICulture = CultureInfo.GetCultureInfo("zh-TW");
        Start(() => LanguageChoice.ZhHant);
    }

    public void Dispose()
    {
        CultureInfo.CurrentUICulture = _culture;
        Start(() => LanguageChoice.ZhHant);
    }

    private static void Start(Func<LanguageChoice?> readChoice)
    {
        Texts.ReadChoice = readChoice;
        Texts.Forget();
    }
}

/// <summary>語言是整個程式共用的，換語言的測試不能和任何測試同時跑。</summary>
[CollectionDefinition(TestLanguage.Collection, DisableParallelization = true)]
public sealed class LanguageCollection;
