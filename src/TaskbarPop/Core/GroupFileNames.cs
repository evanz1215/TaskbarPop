namespace TaskbarPop.Core;

internal static class GroupFileNames
{
    public static string Sanitize(string name)
    {
        var invalid = Path.GetInvalidFileNameChars();
        return string.Concat(name.Select(c => invalid.Contains(c) ? '_' : c));
    }

    /// <summary>群組 id 對應到不含副檔名的檔名；換完同名的群組都會加上 id。</summary>
    public static IReadOnlyDictionary<string, string> For(IReadOnlyList<PopGroup> groups)
    {
        var names = groups.ToDictionary(g => g.Id, g => Sanitize(g.Name));
        while (true)
        {
            var clashes = names.GroupBy(p => p.Value, StringComparer.OrdinalIgnoreCase)
                .Where(g => g.Count() > 1)
                .SelectMany(g => g)
                .ToList();
            if (clashes.Count == 0)
                return names;
            foreach (var (id, name) in clashes)
                names[id] = $"{name} ({id})";
        }
    }
}
