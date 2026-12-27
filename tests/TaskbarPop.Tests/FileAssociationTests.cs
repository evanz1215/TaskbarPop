using TaskbarPop.Shell;

namespace TaskbarPop.Tests;

public class FileAssociationTests
{
    [Fact]
    public void Knows_whether_a_file_type_has_a_program()
    {
        Assert.True(FileAssociation.Exists(".txt"));
        Assert.False(FileAssociation.Exists(".taskbarpop-沒有這種檔案"));
    }
}
