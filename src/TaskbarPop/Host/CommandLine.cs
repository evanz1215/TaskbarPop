using TaskbarPop.Core;

namespace TaskbarPop.Host;

/// <summary>Start 是沒有參數。AfterInstall、DesktopShortcut 與 BeforeUninstall 只給安裝檔用，所以不列在用法裡。</summary>
internal enum CommandKind { Start, Install, Group, Settings, Background, Exit, AfterInstall, DesktopShortcut, BeforeUninstall, Unknown }

internal sealed record CommandLine(CommandKind Kind, string? GroupId = null, bool OpenFolder = true)
{
    public static string Usage => $"""
        {Texts.Current.UnknownCommand}
        TaskbarPop.exe --install [--no-open]
        TaskbarPop.exe --group <{Texts.Current.GroupIdPlaceholder}>
        TaskbarPop.exe --settings [{Texts.Current.GroupIdPlaceholder}]
        TaskbarPop.exe --background
        TaskbarPop.exe --exit
        """;

    public static CommandLine Parse(string[] args) => args switch
    {
        [] => new(CommandKind.Start),
        ["--install"] => new(CommandKind.Install),
        ["--no-open"] or ["--install", "--no-open"] or ["--no-open", "--install"] => new(CommandKind.Install, OpenFolder: false),
        ["--group", { Length: > 0 } id] => new(CommandKind.Group, id),
        ["--settings"] => new(CommandKind.Settings),
        ["--settings", { Length: > 0 } id] => new(CommandKind.Settings, id),
        ["--background"] => new(CommandKind.Background),
        ["--exit"] => new(CommandKind.Exit),
        ["--after-install"] => new(CommandKind.AfterInstall),
        ["--desktop-shortcut"] => new(CommandKind.DesktopShortcut),
        ["--before-uninstall"] => new(CommandKind.BeforeUninstall),
        _ => new(CommandKind.Unknown),
    };
}
