namespace TaskbarPop.UI;

/// <summary>定期查詢滑鼠鍵，找出「新按下」的那一次；建立時已經按著的不算。</summary>
internal sealed class PressWatch
{
    private static readonly int[] Buttons = [0x01, 0x02, 0x04];

    private readonly Func<int, short> _read;
    private readonly bool[] _down = new bool[Buttons.Length];

    public PressWatch(Func<int, short> read)
    {
        _read = read;
        Poll();
    }

    public bool Poll()
    {
        var pressed = false;
        for (var i = 0; i < Buttons.Length; i++)
        {
            var state = _read(Buttons[i]);
            var down = (state & 0x8000) != 0;
            // 最低位元代表上次查詢之後按過，兩次查詢之間就放開的點擊要靠它。
            pressed |= (state & 1) != 0 || (down && !_down[i]);
            _down[i] = down;
        }
        return pressed;
    }
}
