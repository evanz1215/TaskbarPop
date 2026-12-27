# TaskbarPop

[English](../../README.md) · [繁體中文](README.zh-Hant.md) · **简体中文** · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Português (Brasil)](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md)

把任务栏上的应用收进几个分组。点一下分组图标，里面的应用就会从图标上方弹出，排成一道弧。

<img src="../images/demo.gif" width="720" alt="任务栏上的三个分组依次展开">

- **任务栏更清爽**：一个图标最多可收纳 12 个应用、文件、文件夹或网站。
- **很快就能设置好**：首次打开时会找出电脑上的常见应用，并建议分组。
- **回到已打开的窗口**：已经打开的应用下方有小圆点，点击就会回到它的窗口。
- **外观自己选**：三种样式、三种动画效果，还有浅色和深色主题。
- **9 种语言**：默认跟随 Windows 的显示语言，也可以自己选择。

<img src="../images/styles.png" width="732" alt="三种样式：圆形、扇形、仅图标">

*从左到右：圆形、扇形、仅图标。*

## 安装

需要 64 位 Windows 11，任务栏位于屏幕底部。不需要管理员权限，也不用另外安装 .NET。

1. 从[最新版本](../../../../releases/latest)下载 `TaskbarPop-Setup-x.y.z.exe` 并运行。
2. 安装程序没有数字签名，Windows 可能会显示“Windows 已保护你的电脑”。如果确定文件来源可信，请点击“更多信息”，再点击“仍要运行”。
3. 最后一页有两个选项：“创建桌面快捷方式”和“运行 TaskbarPop”。不需要的可以取消勾选。

首次打开 TaskbarPop 时会出现三个步骤：

1. **选择要放进分组的应用**：勾选的类别会变成分组，以后都可以修改。
2. **把分组放到任务栏**：为每个分组点击一次“放到任务栏”，Windows 询问时选择“是”。
3. **开机时自动启动**：打开后，开机后第一次点击分组就会很快。

后两步可以跳过，以后在设置窗口里都能完成。

TaskbarPop 会在后台运行，任务栏右下角会多出一个蓝底、三个白点的图标。Windows 可能会把它收进“^”里，想一直看到的话，把它拖到外面。

**更新**：运行新版安装程序即可。分组、设置和任务栏上的固定图标都不会变。

## 把分组放到任务栏

从“开始”菜单打开 TaskbarPop，选择一个分组，勾选“在任务栏上显示”，Windows 询问时选择“是”。每个分组都要做一次。

- **Windows 没有询问**：请确认 Windows 的通知已打开。如果之前选过“否”，可能要重启电脑后才会再次询问。
- **从任务栏移除分组**：右键点击它的图标，选择“从任务栏取消固定”。Windows 不允许程序取消固定，所以在设置里取消勾选不起作用。
- **“开始”菜单里的快捷方式**：已固定的分组也会出现在“开始”菜单的 `TaskbarPop` 文件夹里。Windows 需要这些快捷方式，请不要删除。
- **没有看到“在任务栏上显示”**：这个版本的 Windows 不支持。请打开 `%USERPROFILE%\.taskbarpop\shortcuts`，按住 Shift 键并右键点击分组的快捷方式，选择“固定到任务栏”。

## 使用

| 想做的事 | 做法 |
|---|---|
| 展开或收起分组 | 点击它的图标。按 Esc 或点击其他地方也会收起。 |
| 打开应用 | 点击它，或用左右方向键选择后按 Enter。已经打开的应用会回到它的窗口。 |
| 再次启动已打开的应用 | 按住 Shift 键并点击它。 |
| 切换样式 | 右键点击展开的应用，选择“圆形”“扇形”或“仅图标”。 |
| 打开设置 | 点击任务栏右下角的 TaskbarPop 图标，或从“开始”菜单打开 TaskbarPop。 |
| 退出 | 右键点击任务栏右下角的 TaskbarPop 图标，选择“退出”。之后点击任意分组就会重新启动。 |

应用下方的小圆点表示它有打开的窗口。有多个窗口时，会回到最近用过的那个，再次点击会依次切换到其他窗口。只在任务栏右下角有图标、没有窗口的应用没有小圆点，点击后照常启动。

## 设置

<img src="../images/settings.png" width="700" alt="设置窗口的“分组”页">

更改会自动保存，下次展开分组时生效。

- **分组**：新建、重命名和删除分组，添加、移除应用或调整顺序。也可以直接把文件和快捷方式拖进来。
- **外观**：选择样式、动画效果和主题，旁边有预览。
- **常规**：选择语言、是否开机时自动启动，以及是否切换到已打开的窗口。

已固定的分组重命名后，需要取消固定再重新固定，任务栏上的名称才会更新。

## 直接编辑设置文件

分组也可以用文本编辑，文件是 `%USERPROFILE%\.taskbarpop\groups.json`：

```json
{
  "groups": [
    {
      "id": "dev",
      "name": "开发",
      "items": [
        { "name": "VS Code", "appId": "Microsoft.VisualStudioCode" },
        { "name": "项目文件夹", "path": "%USERPROFILE%\\repos" },
        { "name": "GitHub", "path": "https://github.com" }
      ]
    }
  ]
}
```

- `id`：只能使用小写字母、数字和连字符，最多 32 个字符。固定后不要更改。
- `name`：显示的名称，也是快捷方式的文件名。
- `items`：最多 12 个，每个填写 `appId` 或 `path` 其中之一。`path` 可以是程序、文件、文件夹、快捷方式或网址，反斜杠要写成 `\\`。

查找 `appId` 时，把 `code` 换成应用名称的一部分：

```powershell
Get-StartApps code
```

更改应用后，下次展开分组就会更新。新建、删除或重命名分组后，运行以下命令更新快捷方式，再把新的分组固定到任务栏：

```powershell
& "$env:USERPROFILE\.taskbarpop\app\TaskbarPop.exe" --install
```

在设置窗口更改分组之前，TaskbarPop 会先把 `groups.json` 备份到 `%USERPROFILE%\.taskbarpop\backups`。更改后，文件里的注释和排版不会保留。

样式、动画效果、主题、语言，以及点击已打开的应用时要做什么，保存在同一文件夹的 `settings.json` 里：

| 设置 | 可用的值 |
|---|---|
| `style` | `circle`, `fan`, `bare` |
| `feel` | `smooth`, `soft`, `bouncy` |
| `theme` | `system`, `light`, `dark` |
| `language` | `system`, `en`, `zh-Hant`, `zh-Hans`, `ja`, `ko`, `es`, `pt-BR`, `fr`, `de` |
| `whenRunning` | `switch`, `launch` |

## 卸载

1. 右键点击任务栏上的每个分组图标，选择“从任务栏取消固定”。
2. 打开 Windows 的“设置”→“应用”→“安装的应用”，找到 TaskbarPop，选择“卸载”。

分组和设置会保留在 `%USERPROFILE%\.taskbarpop`，以后重新安装时可以继续使用。不需要的话，请删除这个文件夹。

## 开发

构建、测试和翻译的方法请看[开发说明（英文）](../development.md)。

## 许可证

TaskbarPop 采用 [MIT 许可证](../../LICENSE)。
