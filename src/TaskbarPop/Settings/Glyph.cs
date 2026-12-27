using System.Windows.Automation.Peers;
using System.Windows.Controls;
using System.Windows.Media;

namespace TaskbarPop.Settings;

/// <summary>圖示字型的符號，只是裝飾，輔助工具不會讀到。</summary>
internal sealed class Glyph : TextBlock
{
    public Glyph()
    {
        FontFamily = new FontFamily("Segoe Fluent Icons, Segoe MDL2 Assets");
        FontSize = 16;
        VerticalAlignment = System.Windows.VerticalAlignment.Center;
    }

    protected override AutomationPeer? OnCreateAutomationPeer() => null;
}
