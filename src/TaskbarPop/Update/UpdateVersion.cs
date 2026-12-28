using System.Reflection;

namespace TaskbarPop.Update;

/// <summary>x.y.z 的版本號，逐段比數字。</summary>
internal static class UpdateVersion
{
    /// <summary>執行中的程式的版本，沒有 + 後面的提交編號。</summary>
    public static string Current { get; } = WithoutBuild(
        typeof(UpdateVersion).Assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>()!.InformationalVersion);

    /// <summary>兩個都是 x.y.z，而且 candidate 比較新。</summary>
    public static bool IsNewer(string? candidate, string current) =>
        Parse(candidate) is { } a && Parse(WithoutBuild(current)) is { } b && a.CompareTo(b) > 0;

    public static bool IsValid(string? version) => Parse(version) is not null;

    private static string WithoutBuild(string version) => version.Split('+')[0];

    private static (int, int, int)? Parse(string? version)
    {
        if (version?.Split('.') is not { Length: 3 } parts || !parts.All(IsNumber))
            return null;
        return (int.Parse(parts[0]), int.Parse(parts[1]), int.Parse(parts[2]));
    }

    // 版本會放進檔名與網址，同一個版本只能有一種寫法，所以不接受開頭多的 0、正負號與空白。
    private static bool IsNumber(string part) =>
        part.Length is > 0 and <= 9 && part.All(char.IsAsciiDigit) && (part.Length == 1 || part[0] != '0');
}
