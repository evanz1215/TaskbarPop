using System.Reflection;
using System.Text;
using System.Text.RegularExpressions;
using TaskbarPop.Core;

namespace TaskbarPop.Tests;

/// <summary>每種語言代入參數後的句子，要照 docs/i18n-spec.md 的用語表與各語言的寫法。JSON 檔本身由 LocaleFileTests 檢查。</summary>
public class TextsTests
{
    private const BindingFlags Declared = BindingFlags.Public | BindingFlags.Instance | BindingFlags.DeclaredOnly;

    private static readonly Texts En = Languages.TextsFor(LanguageChoice.En);

    private static IEnumerable<MethodInfo> Members => typeof(Texts).GetMethods(Declared);

    private static string NameOf(MethodInfo member) => member.IsSpecialName ? member.Name["get_".Length..] : member.Name;

    /// <summary>每個參數都不同，才看得出放錯位置或沒有用到。</summary>
    private static object[] ArgumentsFor(MethodInfo member) =>
        [.. member.GetParameters().Select((p, i) => p.ParameterType == typeof(int) ? (object)(701 + i) : $"<{p.Name}>")];

    [Fact]
    public void Every_language_has_all_texts_and_uses_every_argument()
    {
        foreach (var (choice, texts) in Languages.All)
        {
            foreach (var member in Members)
            {
                var arguments = ArgumentsFor(member);
                var text = (string)member.Invoke(texts, arguments)!;

                Assert.False(string.IsNullOrWhiteSpace(text), $"{choice} 的 {NameOf(member)} 是空的");
                foreach (var argument in arguments)
                    Assert.True(text.Contains($"{argument}"), $"{choice} 的 {NameOf(member)} 沒有用到 {argument}");
            }
        }
    }

    [Fact]
    public void English_uses_the_singular_for_one_app()
    {
        Assert.Equal("1 app", En.AppCount(1));
        Assert.Equal("2 apps", En.AppCount(2));
        Assert.Equal("A group can have up to 12 apps. 1 app wasn’t added.", En.NotAllAdded(12, 1));
        Assert.Equal("A group can have up to 12 apps. 2 apps weren’t added.", En.NotAllAdded(12, 2));
    }

    [Fact]
    public void Languages_are_listed_by_their_own_names() =>
        Assert.Equal(
            [
                (LanguageChoice.ZhHant, "繁體中文"), (LanguageChoice.En, "English"), (LanguageChoice.ZhHans, "简体中文"),
                (LanguageChoice.Ja, "日本語"), (LanguageChoice.Ko, "한국어"), (LanguageChoice.Es, "Español"),
                (LanguageChoice.PtBr, "Português (Brasil)"), (LanguageChoice.Fr, "Français"), (LanguageChoice.De, "Deutsch"),
            ],
            Languages.All.Select(l => (l.Choice, l.Texts.OwnName)));

    [Fact]
    public void Settings_titles_are_different_and_can_be_file_names()
    {
        var titles = Languages.All.Select(l => l.Texts.SettingsTitle).ToList();

        Assert.Equal(9, titles.Distinct(StringComparer.OrdinalIgnoreCase).Count());
        Assert.Equal(titles, titles.Select(GroupFileNames.Sanitize));
    }

    /* ---------- 新的 7 種語言 ---------- */

    /// <summary>規格的用語表：第一欄是英文，／ 分開的每一個詞依序對應到這些成員。</summary>
    private static readonly Dictionary<string, string[]> Glossary = new()
    {
        ["TaskbarPop Settings"] = [nameof(Texts.SettingsTitle)],
        ["Language"] = [nameof(Texts.LanguageLabel)],
        ["Use system setting"] = [nameof(Texts.UseSystemSetting)],
        ["Groups／Appearance／General"] = [nameof(Texts.GroupsPage), nameof(Texts.AppearancePage), nameof(Texts.GeneralPage)],
        ["Undo／Cancel"] = [nameof(Texts.Undo), nameof(Texts.Cancel)],
        ["Settings…／Exit"] = [nameof(Texts.SettingsCommand), nameof(Texts.ExitCommand)],
        ["Circles／Arc／Icons only"] = [nameof(Texts.StyleCircle), nameof(Texts.StyleFan), nameof(Texts.StyleBare)],
        ["Smooth／Soft／Bouncy"] = [nameof(Texts.FeelSmooth), nameof(Texts.FeelSoft), nameof(Texts.FeelBouncy)],
        ["Light／Dark"] = [nameof(Texts.ThemeLight), nameof(Texts.ThemeDark)],
        ["Running"] = [nameof(Texts.Running)],
        ["Open new window"] = [nameof(Texts.OpenNewWindow)],
        ["Browsers／Chat／Work／Media／Games／Development／AI & Design"] =
        [
            nameof(Texts.BrowserGroup), nameof(Texts.ChatGroup), nameof(Texts.WorkGroup), nameof(Texts.MediaGroup),
            nameof(Texts.GamesGroup), nameof(Texts.DevelopmentGroup), nameof(Texts.AiDesignGroup),
        ],
    };

    /// <summary>用語表裡 Windows 自己的文字，以及提到它的句子。</summary>
    private static readonly (string Word, string Member)[] WindowsWords =
    [
        ("Pin to taskbar", nameof(Texts.GroupShortcutsHint)),
        ("Pin to taskbar", nameof(Texts.PinFromFolderHint)),
        ("Pin to taskbar", nameof(Texts.NotPinnedOpenFolder)),
        ("Unpin from taskbar", nameof(Texts.CannotUnpin)),
        ("Unpin from taskbar", nameof(Texts.NotUnpinned)),
        ("Yes（Windows 的確認）", nameof(Texts.NoAnswerFromWindows)),
        ("Yes（Windows 的確認）", nameof(Texts.PutOnTaskbarHint)),
        ("Yes（Windows 的確認）", nameof(Texts.NotAnsweredYet)),
    ];

    /// <summary>用語表寫這個的語言，CannotUnpin 與 NotUnpinned 只描述動作，不用引號引用選單文字。</summary>
    private const string NotQuoted = "（不引用）";

    /// <summary>任何語言的引號；’ 是撇號，不算。</summary>
    private const string AnyQuote = "[“”„«»「」『』‘\"']";

    /// <summary>引號，法文包括內側的不換行空格。</summary>
    private static (string Open, string Close) QuotesOf(LanguageChoice choice) => choice switch
    {
        LanguageChoice.ZhHant or LanguageChoice.Ja => ("「", "」"),
        LanguageChoice.Fr => ("«\u00A0", "\u00A0»"),
        LanguageChoice.De => ("„", "“"),
        _ => ("“", "”"),
    };

    /// <summary>除了繁體中文與英文；用語表只有這 7 種，句子以英文為準。</summary>
    private static IEnumerable<(LanguageChoice Choice, Texts Texts)> NewLanguages =>
        Languages.All.Where(l => l.Choice is not (LanguageChoice.ZhHant or LanguageChoice.En));

    /// <summary>每個成員的名稱與代入參數後的文字。</summary>
    private static Dictionary<string, string> AllOf(Texts texts) =>
        Members.ToDictionary(NameOf, m => (string)m.Invoke(texts, ArgumentsFor(m))!);

    /// <summary>用語表的每一列，每一欄先是語言的名稱，再來是詞。</summary>
    private static Dictionary<string, Dictionary<string, string>> ReadGlossary()
    {
        var rows = File.ReadAllText(Path.Combine(Repository.Root, "docs", "i18n-spec.md")).ReplaceLineEndings("\n")
            .Split("\n## 用語表\n")[1].Split("\n## ")[0]
            .Split('\n').Where(line => line.StartsWith('|') && !line.StartsWith("|---"))
            .Select(line => line.Trim('|').Split('|').Select(cell => cell.Trim()).ToArray())
            .ToList();
        return rows.Skip(1).ToDictionary(row => row[0], row => rows[0].Zip(row).Skip(1).ToDictionary(c => c.First, c => c.Second));
    }

    [Fact]
    public void Glossary_words_are_used_exactly()
    {
        var glossary = ReadGlossary();
        Assert.Equal(NewLanguages.Select(l => l.Texts.OwnName), glossary["Language"].Keys);
        var notQuoted = new List<(LanguageChoice, string)>();
        foreach (var (choice, texts) in NewLanguages)
        {
            var all = AllOf(texts);
            foreach (var (english, members) in Glossary)
            {
                Assert.Equal(english, string.Join("／", members.Select(m => AllOf(En)[m])));
                Assert.Equal(glossary[english][texts.OwnName], string.Join("／", members.Select(m => all[m])));
            }
            var (open, close) = QuotesOf(choice);
            foreach (var (english, member) in WindowsWords)
            {
                var word = glossary[english][texts.OwnName];
                if (word == NotQuoted)
                {
                    notQuoted.Add((choice, member));
                    Assert.DoesNotMatch(AnyQuote, all[member]);
                }
                else
                {
                    Assert.Contains(open + word + close, all[member]);
                }
            }
        }
        Assert.Equal(
            [
                (LanguageChoice.Ko, nameof(Texts.CannotUnpin)), (LanguageChoice.Ko, nameof(Texts.NotUnpinned)),
                (LanguageChoice.Fr, nameof(Texts.CannotUnpin)), (LanguageChoice.Fr, nameof(Texts.NotUnpinned)),
            ], notQuoted);
    }

    [Fact]
    public void Shift_key_is_named_as_on_the_local_keyboard()
    {
        foreach (var (choice, texts) in Languages.All)
        {
            var key = choice switch
            {
                LanguageChoice.Es => "Mayús",
                LanguageChoice.Fr => "Maj",
                LanguageChoice.De => "Umschalt",
                _ => "Shift",
            };
            foreach (var hint in new[]
            {
                texts.GroupShortcutsHint, texts.PinFromFolderHint, texts.SwitchToOpenWindowsHint, texts.OpenNewWindowKeys,
                texts.OpenNewWindowHint,
            })
            {
                Assert.Equal([key], Regex.Matches(hint, "Shift|Mayús|Maj|Umschalt").Select(m => m.Value));
            }
        }
    }

    [Fact]
    public void Group_id_rules_exclude_accented_letters()
    {
        foreach (var choice in new[] { LanguageChoice.Es, LanguageChoice.PtBr, LanguageChoice.Fr, LanguageChoice.De })
            Assert.Contains("(a-z)", Languages.TextsFor(choice).InvalidGroupId(1, "É"));
    }

    [Fact]
    public void Buttons_are_mentioned_by_their_own_text()
    {
        foreach (var (choice, texts) in Languages.All)
        {
            var (open, close) = QuotesOf(choice);
            Assert.Contains(open + texts.BrowseFiles + close, texts.AppNotFound);
            Assert.Contains(open + texts.AddApps + close, texts.EmptyGroupHint);
            Assert.Contains(open + texts.NewGroup + close, texts.NoGroups);
            Assert.Contains(open + texts.SettingsTitle + close, texts.NoGroupsInstalled);
            Assert.Contains(open + texts.OpenFolder + close, texts.PinFromFolderHint);
            Assert.Contains(open + texts.Next + close, texts.PinFromFolderHint);
            Assert.Contains(open + texts.Next + close, texts.PutOnTaskbarHint);
            Assert.Contains(open + texts.Next + close, texts.PutOnTaskbarDirectlyHint);
            Assert.Contains(open + texts.PutOnTaskbar + close, texts.PutOnTaskbarDirectlyHint);
            Assert.Contains(open + texts.OpenFolder + close, texts.NotPinnedOpenFolder("X"));
        }
    }

    [Fact]
    public void Quotes_and_ellipses_follow_the_language()
    {
        var english = AllOf(En);
        var glossary = ReadGlossary();
        var problems = new List<string>();
        foreach (var (choice, texts) in NewLanguages)
        {
            var (open, close) = QuotesOf(choice);
            foreach (var (name, text) in AllOf(texts))
            {
                // 英文引用 Windows 指令、這種語言不引用的句子，引號數量是 0。
                var quotes = WindowsWords.Any(w => w.Member == name && glossary[w.Word][texts.OwnName] == NotQuoted)
                    ? 0
                    : english[name].Count(c => c == '“');
                // 成對的拿掉之後不能剩下任何引號。
                var quoted = Regex.Matches(text, $"{open}([^“”„«»「」]+){close}");
                var rest = quoted.Aggregate(text, (left, m) => left.Replace(m.Value, ""));
                if (Regex.IsMatch(rest, AnyQuote) || quoted.Count != quotes)
                    problems.Add($"{choice} {name} 的引號：{text}");
                // 英文有引號的參數，每種語言也要有。
                foreach (Match argument in Regex.Matches(english[name], "“(<[a-zA-Z]+>)”"))
                {
                    if (!text.Contains(open + argument.Groups[1].Value + close))
                        problems.Add($"{choice} {name} 的 {argument.Groups[1].Value} 沒有引號：{text}");
                }
                if (text.Contains("..") || text.Count(c => c == '…') != english[name].Count(c => c == '…'))
                    problems.Add($"{choice} {name} 的省略號：{text}");
            }
        }
        Assert.Empty(problems);
    }

    [Fact]
    public void French_punctuation_has_no_break_spaces()
    {
        var texts = AllOf(Languages.TextsFor(LanguageChoice.Fr));

        Assert.DoesNotContain(texts.Values, t => Regex.IsMatch(t, "(?<!\u00A0)[:;?!%»]|«(?!\u00A0)"));
        Assert.Equal("Impossible d’ouvrir «\u00A0<name>\u00A0»\u00A0: <reason>", texts[nameof(Texts.CannotOpen)]);
    }

    [Fact]
    public void Chinese_and_japanese_colons_are_full_width()
    {
        foreach (var (choice, texts) in NewLanguages)
        {
            var wrong = choice is LanguageChoice.ZhHans or LanguageChoice.Ja ? ':' : '：';
            Assert.DoesNotContain(AllOf(texts).Values, t => t.Contains(wrong));
        }
        Assert.DoesNotContain(AllOf(Languages.TextsFor(LanguageChoice.ZhHans)).Values, t => t.Contains('您'));
    }

    /// <summary>不在這個字碼頁裡的字。</summary>
    private static string NotIn(int codePage, IEnumerable<char> characters)
    {
        Encoding.RegisterProvider(CodePagesEncodingProvider.Instance);
        var encoding = Encoding.GetEncoding(codePage, new EncoderReplacementFallback(""), DecoderFallback.ExceptionFallback);
        return string.Concat(characters.Distinct().Where(c => encoding.GetByteCount([c]) == 0));
    }

    private static bool IsHan(char c) => c is >= '\u3400' and <= '\u9FFF' or >= '\uF900' and <= '\uFAFF';

    [Fact]
    public void Every_language_uses_its_own_characters()
    {
        const int Gb2312 = 20936;
        const int ShiftJis = 932;
        // 確認字碼頁分得出來：繁體字不在 GB2312，簡體字不在 Shift_JIS。
        Assert.Equal("設組", NotIn(Gb2312, "設组組设"));
        Assert.Equal("组设", NotIn(ShiftJis, "設组組设"));
        string CharactersOf(LanguageChoice choice) => string.Concat(AllOf(Languages.TextsFor(choice)).Values);

        Assert.Equal("", NotIn(Gb2312, CharactersOf(LanguageChoice.ZhHans).Where(IsHan)));
        Assert.DoesNotMatch(@"[\u3040-\u30FF]", CharactersOf(LanguageChoice.ZhHans));
        Assert.Equal("", NotIn(ShiftJis, CharactersOf(LanguageChoice.Ja)));
        Assert.DoesNotContain(CharactersOf(LanguageChoice.Ko), IsHan);
        foreach (var choice in new[] { LanguageChoice.Es, LanguageChoice.PtBr, LanguageChoice.Fr, LanguageChoice.De })
            Assert.DoesNotMatch(@"[\u1100-\u11FF\u2E80-\uD7FF\uF900-\uFAFF\uFF00-\uFFEF]", CharactersOf(choice));
    }

    [Fact]
    public void Only_the_listed_texts_are_the_same_as_in_english()
    {
        // 這些在那種語言裡本來就這樣寫，不是漏翻。
        var expected = new Dictionary<LanguageChoice, string[]>
        {
            [LanguageChoice.ZhHans] = [nameof(Texts.CountOfMax)],
            [LanguageChoice.Ja] = [nameof(Texts.Ok), nameof(Texts.CountOfMax)],
            [LanguageChoice.Ko] = [nameof(Texts.CountOfMax)],
            [LanguageChoice.Es] = [nameof(Texts.GeneralPage), nameof(Texts.CountOfMax), nameof(Texts.ChatGroup)],
            [LanguageChoice.PtBr] =
                [nameof(Texts.Ok), nameof(Texts.CountOfMax), nameof(Texts.UnnamedApp), nameof(Texts.ChatGroup)],
            [LanguageChoice.Fr] =
            [
                nameof(Texts.Pages), nameof(Texts.Ok), nameof(Texts.CountOfMax), nameof(Texts.Style), nameof(Texts.StyleFan),
                nameof(Texts.Feel), nameof(Texts.VersionLabel),
            ],
            [LanguageChoice.De] =
            [
                nameof(Texts.Ok), nameof(Texts.GroupName), nameof(Texts.CountOfMax), nameof(Texts.Feel), nameof(Texts.ChatGroup),
                nameof(Texts.VersionLabel),
            ],
        };
        var english = AllOf(En);

        foreach (var (choice, texts) in NewLanguages)
        {
            var same = AllOf(texts).Where(t => t.Value == english[t.Key]).Select(t => t.Key);
            Assert.Equal(expected[choice].Order(StringComparer.Ordinal), same.Order(StringComparer.Ordinal));
        }
    }

    [Fact]
    public void Counts_use_the_singular_and_plural_of_each_language()
    {
        static string[] Counts(LanguageChoice choice)
        {
            var t = Languages.TextsFor(choice);
            return
            [
                t.AppCount(1), t.AppCount(2), t.NotAllAdded(12, 1), t.NotAllAdded(12, 2), t.RoomForMore(1), t.RoomForMore(2),
                t.AddCount(1), t.AddCount(2),
            ];
        }

        Assert.Equal(
            [
                "1 aplicación", "2 aplicaciones",
                "Un grupo puede tener hasta 12 aplicaciones. No se agregó 1 aplicación.",
                "Un grupo puede tener hasta 12 aplicaciones. No se agregaron 2 aplicaciones.",
                "Puedes agregar 1 más", "Puedes agregar 2 más", "Agregar 1", "Agregar 2",
            ], Counts(LanguageChoice.Es));
        Assert.Equal(
            [
                "1 aplicativo", "2 aplicativos",
                "Um grupo pode ter até 12 aplicativos. 1 aplicativo não foi adicionado.",
                "Um grupo pode ter até 12 aplicativos. 2 aplicativos não foram adicionados.",
                "Espaço para mais 1", "Espaço para mais 2", "Adicionar 1", "Adicionar 2",
            ], Counts(LanguageChoice.PtBr));
        Assert.Equal(
            [
                "1 application", "2 applications",
                "Un groupe peut contenir jusqu’à 12 applications. 1 application n’a pas été ajoutée.",
                "Un groupe peut contenir jusqu’à 12 applications. 2 applications n’ont pas été ajoutées.",
                "Encore 1 application possible", "Encore 2 applications possibles", "Ajouter 1", "Ajouter 2",
            ], Counts(LanguageChoice.Fr));
        Assert.Equal(
            [
                "1 App", "2 Apps",
                "Eine Gruppe kann bis zu 12 Apps enthalten. 1 App wurde nicht hinzugefügt.",
                "Eine Gruppe kann bis zu 12 Apps enthalten. 2 Apps wurden nicht hinzugefügt.",
                "Noch 1 App möglich", "Noch 2 Apps möglich", "1 hinzufügen", "2 hinzufügen",
            ], Counts(LanguageChoice.De));
        // 法文的 0 也是單數，其他三種是複數。
        Assert.Equal(
            ["0 aplicaciones", "0 aplicativos", "0 application", "0 Apps"],
            new[] { LanguageChoice.Es, LanguageChoice.PtBr, LanguageChoice.Fr, LanguageChoice.De }.Select(c => Languages.TextsFor(c).AppCount(0)));
    }
}
