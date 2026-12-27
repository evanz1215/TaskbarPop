namespace TaskbarPop.Settings;

/// <summary>拖曳排序時的位置計算；每一列的高度都相同。</summary>
internal static class RowDrag
{
    /// <summary>滑鼠最靠近哪兩列之間：0 是第一列上方，count 是最後一列下方。</summary>
    public static int GapAt(double y, double rowHeight, int count) => Math.Clamp((int)Math.Round(y / rowHeight), 0, count);

    /// <summary>把第 from 列放到那個空隙後，它會是第幾列。</summary>
    public static int Target(int from, int gap) => gap > from ? gap - 1 : gap;
}
