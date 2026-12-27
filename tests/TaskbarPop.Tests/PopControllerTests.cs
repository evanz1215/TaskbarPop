using TaskbarPop.Core;
using TaskbarPop.UI;

namespace TaskbarPop.Tests;

// 會改 TASKBARPOP_HOME，不能和其他用到它的測試同時跑。
[Collection(AppPaths.HomeVariable)]
public class PopControllerTests
{
    [Fact]
    public void Choosing_a_style_keeps_the_feel_and_unknown_settings() => Sta.Run(() =>
    {
        using var temp = new TempFolder();
        var before = Environment.GetEnvironmentVariable(AppPaths.HomeVariable);
        try
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, temp.Path);
            File.WriteAllText(temp.File("settings.json"), """{ "feel": "bouncy", "style": "circle", "note": { "字": [1, 2.0] } }""");
            var messages = new List<string>();

            new PopController(messages.Add).SaveStyle(PopStyle.Fan);

            Assert.Empty(messages);
            Assert.Equal("""{ "feel": "bouncy", "style": "fan", "note": { "字": [1, 2.0] } }""" + "\n", File.ReadAllText(temp.File("settings.json")));
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppPaths.HomeVariable, before);
        }
    });
}
