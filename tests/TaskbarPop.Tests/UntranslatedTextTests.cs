using System.Text.RegularExpressions;

namespace TaskbarPop.Tests;

/// <summary>給人看的文字只能寫在 Locales 的 JSON 檔裡。</summary>
public partial class UntranslatedTextTests
{
    // docs/i18n-spec.md 的「不翻譯」：error.log、trace.log、執行緒名稱與只有測試環境才會發生的例外。
    private static readonly (string File, string Text)[] Allowed =
    [
        ("Host/AutoStart.cs", "時不能改開機自動啟動。"),
        ("Host/AutoStart.cs", "設定了"),
        ("Host/TrayIcon.cs", "TaskbarPop 右下角圖示"),
        ("Host/Uninstaller.cs", "TaskbarPop 沒有結束，所以什麼都沒有移除。"),
        ("Settings/SettingsWindow.xaml.cs", "TaskbarPop 圖示"),
        ("Settings/SettingsWindow.xaml.cs", "結束前沒有存成："),
        ("Settings/ShortcutUpdater.cs", "TaskbarPop 捷徑"),
        ("Shell/Windows10Pin.cs", "TaskbarPop 釘選"),
        ("UI/FanWindow.cs", "展開"),
        ("UI/FanWindow.cs", "收合"),
        ("UI/FanWindow.cs", "預演"),
        ("UI/FrameTrace.cs", "開啟耗時="),
        ("UI/FrameTrace.cs", "暖機="),
        ("UI/FrameTrace.cs", "反應時間="),
        ("UI/FrameTrace.cs", "開頭最長間隔="),
        ("UI/FrameTrace.cs", "畫面數="),
        ("UI/FrameTrace.cs", "間隔中位數="),
        ("UI/FrameTrace.cs", "更新週期="),
    ];

    // 字串與字元先整段比對，裡面的 // 才不會被當成註解。
    [GeneratedRegex("""@"(?:[^"]|"")*"|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])+'|(?<comment>//[^\n]*|/\*.*?\*/|<!--.*?-->)""", RegexOptions.Singleline)]
    private static partial Regex StringOrComment();

    [GeneratedRegex(@"[\u3000-\u9FFF\uF900-\uFAFF\uFF00-\uFFEF]")]
    private static partial Regex Chinese();

    private static string WithoutComments(string source) =>
        StringOrComment().Replace(source, m => m.Groups["comment"].Success ? new string('\n', m.Value.Count(c => c == '\n')) : m.Value);

    private static IEnumerable<(string File, string Text)> Sources()
    {
        var root = Path.Combine(Repository.Root, "src", "TaskbarPop");
        return Directory.EnumerateFiles(root, "*", SearchOption.AllDirectories)
            .Select(path => (Path: path, File: Path.GetRelativePath(root, path).Replace('\\', '/')))
            .Where(f => Path.GetExtension(f.File) is ".cs" or ".xaml")
            .Where(f => f.File.Split('/')[0] is not ("bin" or "obj"))
            .Select(f => (f.File, WithoutComments(File.ReadAllText(f.Path))));
    }

    [Fact]
    public void No_source_file_contains_chinese()
    {
        var sources = Sources().ToList();
        Assert.Contains("Program.cs", sources.Select(s => s.File));
        Assert.Contains("Core/Texts.cs", sources.Select(s => s.File));
        Assert.Contains("UI/PopMenu.xaml", sources.Select(s => s.File));
        Assert.Contains("Settings/SettingsStyles.xaml", sources.Select(s => s.File));

        var found = sources.SelectMany(s => Allowed.Where(a => a.File == s.File).Aggregate(s.Text, (text, a) => text.Replace(a.Text, ""))
            .Split('\n').Select((line, i) => (Line: line, Number: i + 1))
            .Where(l => Chinese().IsMatch(l.Line))
            .Select(l => $"{s.File}:{l.Number}: {l.Line.Trim()}"));

        Assert.Empty(found);
    }

    [Fact]
    public void Everything_on_the_untranslated_list_is_still_there()
    {
        var sources = Sources().ToDictionary(s => s.File, s => s.Text);

        Assert.DoesNotContain(Allowed, a => !sources[a.File].Contains(a.Text));
    }

    [Theory]
    [InlineData("var a = 1; // 註解", "var a = 1; ")]
    [InlineData("/* 註\n解 */ x", "\n x")]
    [InlineData("<!-- 註解 --><a Text=\"文字\" />", "<a Text=\"文字\" />")]
    [InlineData("var a = \"http://文字\";", "var a = \"http://文字\";")]
    [InlineData("var a = @\"C:\\\"; // 註解", "var a = @\"C:\\\"; ")]
    [InlineData("var a = '\"'; // 註解\nvar b = \"文字\";", "var a = '\"'; \nvar b = \"文字\";")]
    public void Only_comments_are_ignored(string source, string expected) => Assert.Equal(expected, WithoutComments(source));
}
