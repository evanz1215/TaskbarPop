using System.Globalization;

namespace TaskbarPop.Core;

/// <summary>使用者選的語言；System 是照 Windows 的顯示語言。</summary>
internal enum LanguageChoice
{
    System,
    ZhHant,
    En,
    ZhHans,
    Ja,
    Ko,
    Es,
    PtBr,
    Fr,
    De,
}

/// <summary>
/// 加一種語言：多一個 Locales 的 JSON 檔、LanguageChoice 的一個值，以及這裡的 All、ValueOf 與 ForSystem 各一筆；
/// 0 也用單數的語言再加上 Load，中日韓的文字再加上 FontFor。
/// </summary>
internal static class Languages
{
    private static readonly Messages English = Load(LanguageChoice.En);

    /// <summary>可以選的語言，不含跟隨系統，照選單的順序；設定捷徑的檔名也由這份清單產生。</summary>
    public static readonly IReadOnlyList<(LanguageChoice Choice, Texts Texts)> All =
    [
        (LanguageChoice.ZhHant, new Texts(Load(LanguageChoice.ZhHant, English))),
        (LanguageChoice.En, new Texts(English)),
        (LanguageChoice.ZhHans, new Texts(Load(LanguageChoice.ZhHans, English))),
        (LanguageChoice.Ja, new Texts(Load(LanguageChoice.Ja, English))),
        (LanguageChoice.Ko, new Texts(Load(LanguageChoice.Ko, English))),
        (LanguageChoice.Es, new Texts(Load(LanguageChoice.Es, English))),
        (LanguageChoice.PtBr, new Texts(Load(LanguageChoice.PtBr, English))),
        (LanguageChoice.Fr, new Texts(Load(LanguageChoice.Fr, English))),
        (LanguageChoice.De, new Texts(Load(LanguageChoice.De, English))),
    ];

    private static Messages Load(LanguageChoice choice, Messages? fallback = null) => new(
        () => typeof(Languages).Assembly.GetManifestResourceStream($"Locales/{ValueOf(choice)}.json")!,
        fallback, zeroIsSingular: choice == LanguageChoice.Fr);

    /// <summary>settings.json 裡的值，也是 JSON 檔的檔名。</summary>
    public static string ValueOf(LanguageChoice choice) => choice switch
    {
        LanguageChoice.ZhHant => "zh-Hant",
        LanguageChoice.En => "en",
        LanguageChoice.ZhHans => "zh-Hans",
        LanguageChoice.Ja => "ja",
        LanguageChoice.Ko => "ko",
        LanguageChoice.Es => "es",
        LanguageChoice.PtBr => "pt-BR",
        LanguageChoice.Fr => "fr",
        LanguageChoice.De => "de",
        _ => "system",
    };

    public static Texts TextsFor(LanguageChoice choice)
    {
        var language = choice == LanguageChoice.System ? ForSystem(CultureInfo.CurrentUICulture) : choice;
        return All.First(l => l.Choice == language).Texts;
    }

    /// <summary>中日韓文字要用的字型；和 Windows 的顯示語言相同或是其他語言時回 null，用原本的系統字型。</summary>
    // 不同語言的漢字寫法不同，沒有指定時 WPF 會用 Windows 語言的字型來畫。
    public static string? FontFor(Texts texts)
    {
        var language = All.First(l => l.Texts == texts).Choice;
        if (language == ForSystem(CultureInfo.CurrentUICulture))
            return null;
        return language switch
        {
            LanguageChoice.ZhHant => "Microsoft JhengHei UI",
            LanguageChoice.ZhHans => "Microsoft YaHei UI",
            LanguageChoice.Ja => "Yu Gothic UI",
            LanguageChoice.Ko => "Malgun Gothic",
            _ => null,
        };
    }

    /// <summary>中文分繁簡，其他語言不分地區；沒有的語言用英文。</summary>
    internal static LanguageChoice ForSystem(CultureInfo culture) => culture.TwoLetterISOLanguageName switch
    {
        "zh" => IsTraditional(culture) ? LanguageChoice.ZhHant : LanguageChoice.ZhHans,
        "ja" => LanguageChoice.Ja,
        "ko" => LanguageChoice.Ko,
        "es" => LanguageChoice.Es,
        "pt" => LanguageChoice.PtBr,
        "fr" => LanguageChoice.Fr,
        "de" => LanguageChoice.De,
        _ => LanguageChoice.En,
    };

    /// <summary>名稱裡有寫文字（Hant、Hans）時以文字為準，沒寫才看地區。</summary>
    private static bool IsTraditional(CultureInfo culture)
    {
        var parts = culture.Name.Split('-');
        return parts.Contains("Hant") || (!parts.Contains("Hans") && parts.Any(p => p is "TW" or "HK" or "MO"));
    }
}
