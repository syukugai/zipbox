# Windows 7-Zip File Manager 规格（复刻基线）

本文是 zipbox（Linux / GTK4 + Rust）的**实现依据**。所有条目均从
7-Zip 26.05 源码核对得到，不是凭印象写的功能清单。

- 基线版本：**7-Zip 26.05（2026-10-21）**
- 权威来源（`ip7z/7zip@main`，`CPP/7zip/UI/`）：

  | 文件 | 用途 |
  |---|---|
  | `FileManager/resource.rc` | 菜单栏文本、ID、`\t` 后的快捷键、加速键表 |
  | `FileManager/resource.h` | 全部菜单命令 ID |
  | `FileManager/PanelKey.cpp` | 列表内的键盘处理（唯一权威） |
  | `FileManager/Panel.cpp` | Ctrl+PgUp/PgDn、Enter/Shift+Enter、Tab |
  | `FileManager/MyLoadMenu.cpp` | 菜单动态部分（File 菜单、视图勾选、书签、时间戳） |
  | `FileManager/PanelMenu.cpp` | 右键菜单、文件命令的使能规则 |
  | `FileManager/App.cpp` | 工具栏两套按钮、布局、面板尺寸 |
  | `FileManager/PanelListNotify.cpp` | 状态栏四段内容 |
  | `GUI/ExtractDialog.rc` / `CompressDialog.rc` | 解压 / 压缩对话框字段 |
  | `FileManager/OptionsDialog.cpp` + `*Page.*` | Options 六页 |

标注约定：

- **⛔** 官方 7-Zip 命令行没有该能力，或该能力只存在于 Windows（NTFS/注册表/资源管理器）。
- **◇** Linux 上有等价物，但语义不同，需要替换实现（会写明替换方案）。
- **↔** 对应到 GTK4 的具体控件，供实现时直接照做。

---

## 1. 窗口结构

```
┌──────────────────────────────────────────────────────────────────────┐
│ 标题栏（7-Zip File Manager / 当前路径）                    _ □ ×     │
├──────────────────────────────────────────────────────────────────────┤
│ File  Edit  View  Favorites  Tools  Help          ← 菜单栏（6 项）   │
├──────────────────────────────────────────────────────────────────────┤
│ [Add][Extract][Test][Copy][Move][Delete][Info]     ← 工具栏（两套）  │
├──────────────────────────────────┬───────────────────────────────────┤
│ ┌ 路径组合框 ────────────── ▼ ┐ │ ┌ 路径组合框 ───────────── ▼ ┐   │
│ │ /home/kevin/Downloads        │ │ │ /home/kevin/works           │   │
│ └──────────────────────────────┘ │ └─────────────────────────────┘   │
│ ┌──────────────────────────────┐ │ ┌─────────────────────────────┐   │
│ │ Name      Size  Modified ... │ │ │ Name      Size  Modified ...│   │
│ │ ..                           │ │ │ ..                          │   │
│ │ file.7z   1.2 M 2026-10-21   │ │ │ crate/                      │   │
│ │ ...                          │ │ │ ...                         │   │
│ └──────────────────────────────┘ │ └─────────────────────────────┘   │
│ 3 / 20 object(s) | 1.2 M | 1.2 M | 10-21 12:00  ← 每面板状态栏(4段)  │
└──────────────────────────────────┴───────────────────────────────────┘
```

要点：

1. **每个面板各有一套路径栏和状态栏**，不是全局一条。源码里 `CPanel` 同时拥有
   `_headerComboBox` 与 `_statusBar`（`Panel.cpp:502`、`Panel.cpp:579`）。
2. 两个面板尺寸可拖动（`Paned`），默认左右各半。
3. 面板数可以是 1 或 2（F9 切换）。单面板时另一个面板隐藏，不是禁用。
4. 工具栏分**两套按钮组**，可分别开关（View ▸ Toolbars）：
   - 归档组（Archive Toolbar）：`Add` / `Extract` / `Test`
   - 标准组（Standard Toolbar）：`Copy` / `Move` / `Delete` / `Info`
   - 顺序固定：归档组在前，标准组在后（`App.cpp:186-198`、`App.cpp:265-271`）。
   - 还有「大按钮」「显示按钮文字」两个开关（默认均关闭，只有图标 + tooltip）。
5. 进度不占用主窗口：7zFM 弹出**独立进度窗口**（`ProgressDialog2`），
   带进度条、速度、剩余时间、文件列表、暂停/取消。我们的实现用独立窗口，
   主窗口底部只在任务运行时显示一条细进度条（避免和面板状态栏打架）。
6. 窗口标题：`7-Zip File Manager <路径>`；当前面板变化时刷新。

---

## 2. 菜单栏（完整树）

`&` 后的字母是助记键。`\t` 后是显示用的快捷键文本。

### 2.1 File（IDM_FILE=500，动态生成）

File 菜单**不是静态菜单**：每次下拉时由 `CPanel::CreateFileMenu()` 重新生成
（`MyLoadMenu.cpp:396-406`），因为要使能/禁用取决于当前选中项、是否在归档内、
是否只读。桌面右键菜单也走同一套代码。

| 菜单项 | ID | 快捷键 | 行为 | 使能条件 |
|---|---|---|---|---|
| Open | 540 | Enter | 普通文件：先尝试当归档打开，失败则用系统默认程序打开；目录：进入 | — |
| Open Inside | 541 | Ctrl+PgDn | 强制在 FM 内当归档打开 | 不在哈希结果视图 |
| Open Inside * | 590 | — | 无视扩展名，强制当归档打开（`*`） | 同上 |
| Open Inside # | 591 | — | 用解析器模式打开（`-t#`），用于无扩展名/错扩展名容器 | 同上 |
| Open Outside | 542 | Shift+Enter | 解到临时目录后用外部程序打开 | 同上 |
| View | 543 | F3 | 内置查看器（7zFM 有文本/十六进制/图片预览） | 同上 |
| Edit | 544 | F4 | 用编辑器打开；保存后写回归档（会问是否更新） | 同上 |
| --- | | | | |
| Rename | 545 | F2 | 改名（本地 / 归档内 `7z rn`） | 非只读；选中 1 项 |
| Copy To... | 546 | F5 | 复制到指定目录（本地用文件系统复制；归档内解压到目标） | 非只读 |
| Move To... | 547 | F6 | 移动（**Shift+F6 = 只移动，不带确认？否**：Shift 让"复制/移动同名文件"采取不同策略） | 非只读 |
| Delete | 548 | Del | 删除；**Shift+Del = 不经过回收站永久删除** | 非只读 |
| --- | | | | |
| Split file... | 549 | — | 拆分文件为`.001/.002...` | 恰好 1 个本地文件 |
| Combine files... | 550 | — | 合并拆分文件 | 恰好 1 个本地文件 |
| --- | | | | |
| Properties | 551 | Alt+Enter | 属性对话框 | — |
| Comment... | 552 | Ctrl+Z | 写归档注释 | ⛔ 见 §9 |
| CRC ▸ | 553 | — | 子菜单：CRC-32 / CRC-64 / XXH64 / MD5 / SHA-1 / SHA-256 / SHA-384 / SHA-512 / SHA3-256 / BLAKE2sp / `*`（全部一起算） | — |
| Diff | 554 | — | 用外部 diff 工具比较两个文件 | 配置了 diff 路径；2 个文件 |
| --- | | | | |
| Create Folder | 555 | F7 | 新建文件夹 | 非只读 |
| Create File | 556 | Ctrl+N | 新建空文件（`Shift+F4` 同效） | 非只读 |
| --- | | | | |
| Link... | 558 | — | 创建符号链接/硬链接 | 恰好 1 项 |
| Alternate streams | 559 | — | NTFS 备用数据流 | ⛔ 仅 Windows |
| --- | | | | |
| Exit | IDCLOSE | Alt+F4 | 退出（右键菜单中不显示） | — |

只读判定：当前文件夹或任一父文件夹的 `kpidReadOnly` 为真时，禁用
Rename / Move To / Delete / Comment / Create Folder / Create File
（`MyLoadMenu.cpp:640-655`）。哈希结果视图里另有一批禁用项。

### 2.2 Edit（IDM_EDIT=501）

| 菜单项 | ID | 快捷键 | 行为 |
|---|---|---|---|
| Select All | 600 | Shift+Num+ | 全选 |
| Deselect All | 601 | Shift+Num- | 全不选 |
| Invert Selection | 602 | Num* | 反选 |
| Select... | 603 | Num+ | 弹「Mask:」输入框，按通配符加选（`*.*`、`*.txt`） |
| Deselect... | 604 | Num- | 同上，取消选中 |
| （分组换行） | | | |
| Select by Type | 605 | Alt+Num+ | 按扩展名（类型）加选：以焦点项的扩展名为准 |
| Deselect by Type | 606 | Alt+Num- | 同上，取消选中 |

注意：`Ctrl+A / Ctrl+X / Ctrl+C / Ctrl+V` 有实现但**菜单里被注释掉了**
（`resource.rc`），它们只在键盘层工作（`PanelKey.cpp`）。7zFM 的
剪切/复制/粘贴是**归档内部**的条目移动机制，不是系统剪贴板。

### 2.3 View（IDM_VIEW=502）

| 菜单项 | ID | 快捷键 | 行为 |
|---|---|---|---|
| Large Icons | 700 | Ctrl+1 | 大图标视图 |
| Small Icons | 701 | Ctrl+2 | 小图标视图 |
| List | 702 | Ctrl+3 | 列表（单列多行） |
| Details | 703 | Ctrl+4 | 详细列表（默认，勾选） |
| --- | | | |
| Name | 710 | Ctrl+F3 | 按名称排序 |
| Type | 711 | Ctrl+F4 | 按扩展名排序（源码用 `kpidExtension`） |
| Date | 712 | Ctrl+F5 | 按修改时间排序 |
| Size | 713 | Ctrl+F6 | 按大小排序 |
| Unsorted | 730 | Ctrl+F7 | 取消排序（按读取顺序） |
| --- | | | |
| Flat View | 731 | — | 扁平视图：递归显示子目录内容（勾选状态） |
| 2 Panels | 732 | F9 | 单/双面板切换（勾选） |
| （当前日期）▸ | 760 | — | 子菜单标题运行时替换为当前日期；内容是时间戳显示精度：日 / 分 / 秒 / NTFS(100ns) / ns，外加 `UTC` 勾选项 |
| Toolbars ▸ | 733 | — | Archive Toolbar / Standard Toolbar / --- / Large Buttons / Show Buttons Text（均为勾选项） |
| Open Root Folder | 734 | `\` | 跳到文件系统根（Windows 是「计算机」；Linux → `/` 或挂载点列表） |
| Up One Level | 735 | Backspace | 上一级 |
| Folders History... | 736 | Alt+F12 | 文件夹历史列表对话框（双击跳转） |
| Refresh | 737 | Ctrl+R | 重新读取当前目录 |
| Auto Refresh | 738 | — | 自动刷新（勾选；文件系统变化时刷新） |

视图模式与排序是**每个面板独立**保存的，且按「文件夹类型 ID」记忆列宽/列序。

### 2.4 Favorites（IDM_FAVORITES=503）

菜单在运行时重建（`MyLoadMenu.cpp:508-560`）：

| 项 | 快捷键 | 行为 |
|---|---|---|
| Add folder to Favorites as ▸ | — | 子菜单：`Bookmark 0`..`Bookmark 9`，把当前路径存到该槽位 |
| --- | | |
| 槽位 0..9 的路径 | Alt+0..Alt+9 | 跳到该路径；空槽显示 `-` |
| （设置槽位） | Alt+Shift+0..Alt+Shift+9 | 保存当前路径到槽位（不经过菜单） |

槽位内容存 `%APPDATA%\7-Zip\7zFM\Favorites`（10 行文本）。我们存
`~/.config/zipbox/favorites`。路径过长时中间用 ` ... ` 截断（最长 100 字符）。

### 2.5 Tools（IDM_TOOLS=504）

| 菜单项 | ID | 行为 |
|---|---|---|
| Options... | 900 | 六页属性表，见 §6.4 |
| --- | | |
| Benchmark | 901 | 跑内置基准测试（`7z b`），显示 MIPS 与耗时；多线程版 `Benchmark2` 仅 WinCE 编译时存在 |
| --- | | |
| Delete Temporary Files... | 910 | 清理 7-Zip 临时目录（`%TEMP%\7z*`）；先让用户选临时目录 |

### 2.6 Help（IDM_HELP=505）

| 菜单项 | ID | 快捷键 | 行为 |
|---|---|---|---|
| Contents... | 960 | F1 | 打开帮助（Windows 是 .chm） |
| --- | | | |
| About 7-Zip... | 961 | — | 关于对话框（版本、版权、主页） |

---

## 3. 快捷键总表（权威：`PanelKey.cpp` + `Panel.cpp` + `resource.rc`）

列表获得焦点时（7zFM 的键盘几乎都挂在列表上）：

| 键 | 行为 |
|---|---|
| Enter | 打开焦点项（目录进入、归档进入、普通文件外部打开） |
| Shift+Enter | Open Outside（解到临时目录后外部打开） |
| Ctrl+PgDn | Open Inside（强制当归档打开） |
| Ctrl+PgUp | 上一级（归档内为退出到上层） |
| Tab | 切换面板 |
| F9 | 单/双面板切换 |
| Alt+F1 / Alt+F2 | 焦点跳到左 / 右面板的路径栏（并展开下拉） |
| F1 | 帮助 |
| Alt+F12 | 文件夹历史 |
| F2 | 重命名 |
| F3 | 查看（内置查看器） |
| F4 | 编辑（外部编辑器，保存后写回） |
| Shift+F4 | 新建文件（与 Ctrl+N 同效） |
| F5 | Copy To... |
| F6 | Move To... |
| F7 | 新建文件夹 |
| Del | 删除（进回收站） |
| Shift+Del | 永久删除（不进回收站） |
| Insert | 「替代选择模式」下切换当前项选中状态（普通模式下无作用） |
| Ctrl+Insert | 归档内复制 |
| Shift+Insert | 归档内粘贴 |
| Ctrl+A | 全选 |
| Ctrl+X / Ctrl+C / Ctrl+V | 归档内剪切/复制/粘贴 |
| Ctrl+N | 新建文件 |
| Ctrl+R | 刷新 |
| Ctrl+W | 关闭窗口 |
| Ctrl+Z | 归档注释 |
| Ctrl+1..4 | 视图模式 |
| Ctrl+F3..F6 | 排序：名称 / 扩展名 / 修改时间 / 大小 |
| Ctrl+F7 | 取消排序 |
| Num+ | 选择（掩码对话框） |
| Shift+Num+ | 全选 |
| Alt+Num+ | 按类型选择 |
| Num- | 取消选择（掩码对话框） |
| Shift+Num- | 全不选 |
| Alt+Num- | 按类型取消选择 |
| Num* | 反选 |
| Backspace | 上一级 |
| `\` | 根目录（菜单加速键，列表内未处理） |
| Alt+0..9 | 打开书签 |
| Alt+Shift+0..9 | 设置书签 |
| Alt+Up | 让另一个面板进入**当前面板所在**的目录 |
| Alt+Left / Alt+Right | 让另一个面板进入焦点项的**子目录**（源码里左右都调 `OnSetSubFolder()`，这是官方行为，照抄） |
| Shift+F10 | 右键菜单（Windows 系统行为） |
| Alt+F4 | 退出 |

`resource.rc` 的加速键表只有 `F1` 和 `Alt+F12` 两条，其余全部在代码里判断。
所以 GTK 里不能只依赖菜单加速键，需要 `EventControllerKey`（尤其
Insert/Num±/Num*/Alt+数字 这些 GTK 加速键表达不了的组合）。

---

## 4. 路径栏（地址栏）

- 控件：可编辑组合框（`ComboBoxEx`），带路径图标 + 下拉历史。
- Enter：把文本当地址打开；目录则进入，文件则尝试当归档打开。
- Esc：放弃编辑，恢复当前路径。
- 下拉：显示文件夹历史（最近使用），选中即跳转。
- 每次跳转把路径追加进历史（去重、限长）。
- 面板切换目录时路径栏文本同步刷新（`PanelFolderChange.cpp:411`）。
- Alt+F1/F2 让焦点直接落在路径栏并展开下拉。

Linux 映射：`gtk::Entry` + 右侧 `MenuButton`（`pan-down-symbolic`）弹
`Popover` 列历史；条目用 `ListBox`；Enter/Esc 行为同上。

---

## 5. 列表与排序列

### 5.1 视图模式

| 值 | 模式 | GTK 实现 |
|---|---|---|
| 0 | Large Icons | `GridView`（图标 + 名称） |
| 1 | Small Icons | `GridView`（小图标） |
| 2 | List | `ColumnView` 只显示名称列，横向多列换行 |
| 3 | Details | `ColumnView` 多列（默认） |

### 5.2 列（Details 模式）

文件系统目录默认可见列：**Name、Size、Modified、Created**
（`kpidATime`/`kpidChangeTime`/`kpidAttrib`/`kpidPackSize` 在 FS 目录默认隐藏，
`PanelItems.cpp:25-42`）。Name 默认宽 160，其余 100。

归档内目录由归档处理器提供属性，典型可见列：
Name、Size、Packed Size、Modified、Created、Accessed、Attributes、CRC、
Encrypted、Method、Block、Comment、Host OS。

列可拖动排序、可调宽、右键表头有列选择菜单（`ShowColumnsContextMenu`）。
列宽/列序/可见性按文件夹类型保存。

### 5.3 排序

- 排序键：Name（`kpidName`）、Type（`kpidExtension`）、Date（`kpidMTime`）、
  Size（`kpidSize`）、Unsorted（`kpidNoProperty`）。
- 点击列头切换升/降序；再次点击同一列反转。
- **26.00 起**：文件名比较改为「自然序」（数字段按数值比较，忽略前导零），
  且所有排序都以**文件名作为次级键**（`PanelSort.cpp:9-60`）。
- 目录始终排在文件前面（`kpidIsDir` 优先）。
- `Ctrl+F7`/Unsorted：完全按读取顺序，不做二级排序。

### 5.4 选择模型

- 普通模式：单击选中，Ctrl+单击多选，Shift+单击区间选择。
- 「替代选择模式」（Options 里可开）：Insert 切换、方向键移动、空格切换。
- 选中项高亮；替代模式下当前行用浅红底（`RGB(255,192,192)`）。
- 状态栏计数 = 「已操作项数 / 总项数」。

---

## 6. 对话框字段

### 6.1 Extract（解压）

`GUI/ExtractDialog.rc`：

| 字段 | 控件 | 说明 |
|---|---|---|
| Extract to | 可编辑组合框 + `...` | 默认 `<归档所在目录>/<归档名>/`；`*` 表示「归档名占位」，可改成别的子目录名 |
| （名称启用） | 复选框 + 文本框 | 勾选后才用文本框里的名字建子目录 |
| Path mode | 下拉 | Full pathnames / No pathnames / Absolute pathnames / Relative pathnames |
| Eliminate duplication of root folder | 复选框 | 对应 `-spe`：归档里有个与归档同名的根目录时去掉这一层 |
| Overwrite mode | 下拉 | Ask before overwrite / Overwrite without prompt / Skip existing files / Auto rename / Auto rename existing files |
| Password | 密码框 + Show Password | 加密归档用 |
| Restore file security | 复选框 | ⛔ NTFS ACL（Linux 上 7zz 已保留权限位，无需该开关） |
| 按钮 | OK / Cancel / Help | — |

### 6.2 Add to Archive（压缩）

`GUI/CompressDialog.rc`：

| 字段 | 说明 |
|---|---|
| Archive | 完整输出路径（`...` 浏览） |
| Archive format | 7z / zip / tar / wim / gz / bz2 / xz（随格式变化联动可用项） |
| Compression level | Store / Fastest / Fast / Normal / Maximum / Ultra |
| Compression method | LZMA2 / LZMA / PPMd / BZip2 / Deflate / Deflate64 / Copy（随格式变化） |
| Dictionary size | 字典（随级别给默认值，可改） |
| Word size | 字长（仅 LZMA/LZMA2/PPMd 等） |
| Solid Block size | 固实块大小（仅 7z/xz 等） |
| Number of CPU threads | 线程数，右侧灰字显示硬件线程数 |
| Memory usage for Compressing / Decompressing | 只读估算文本，随参数实时变 |
| Split to volumes, bytes | 分卷大小（`-v`），可输入 `10m` 之类 |
| Parameters | 自由开关文本（`-mx9 -mmt=8 ...`） |
| Update mode | Add and replace files / Update and add files / Freshen existing files / Synchronize files |
| Path mode | Full / Relative / No / Absolute pathnames |
| Options 组 | Create SFX archive / Compress shared files / Delete files after compression |
| Encryption 组 | 密码、重复密码、Show Password、Encryption method（AES-256）、Encrypt file names |
| Options 按钮 | 打开「压缩选项」子对话框，见下 |

**压缩选项子对话框**（`CompressOptionsDialog.rc`）：

- NTFS 组：Store symbolic links / Store hard links / Store alternate data streams / Store file security
- Time 组：Timestamp precision、Store modification time / creation time / last access time、
  Set archive time to latest file time、Do not change source files last access time

Linux 映射：符号链接/硬链接/权限位用 `-snl -snh -sno` 之外的自然行为
（7zz 默认存 symlink）；NTFS 组里只保留「Store symbolic links」「Store hard links」
有意义，其余置灰。

### 6.3 Copy To / Move To / 其它小对话框

| 对话框 | 字段 |
|---|---|
| Copy To | 目标路径组合框（历史）+ `...`；`Copy` / `Cancel` |
| Move To | 同上，标题 `Move to:` |
| Create Folder | `Folder name:` + 默认名 `New Folder` |
| Create File | `File Name:` + 默认名 `New File` |
| Select / Deselect | `Mask:` 输入框（如 `*.txt`） |
| Rename | 就地编辑（列表内） |
| Split file | 分卷大小（字节，带单位下拉 `b/k/m/g`）+ 确认「拆成 N 卷？」 |
| Combine files | `Combine to:` 输出名；只接受选中的第一卷（`.001`），校验后续卷 |
| Link | 链接类型（Symbolic / Hard）+ 目标路径 |
| Folders History | 列表（最近路径）+ 双击跳转 + 清除按钮 |
| Password | 密码框（解压时只问一次，可用同一密码批量） |
| 覆盖确认 | Yes / Yes to All / No / No to All / Auto Rename / Cancel（文件大小/时间对比） |

### 6.4 Options（Windows 六页，`OptionsDialog.cpp`）

Windows 顺序固定：**System → 7-Zip → Folders → Editor → Settings → Language**。
Linux 版在 System 之后增加 **File manager** 页（右键菜单安装/卸载），见第 2 条。

1. **System**：文件关联。列表（扩展名 + 当前关联程序）+ 两个按钮：
   为当前用户注册 / 为所有用户注册（Windows）。Linux 映射：用
   `xdg-mime` 读取/设置默认程序，按钮改为「设为默认（当前用户）」。
2. **7-Zip**（MenuPage）：资源管理器右键菜单集成。
   - Integrate 7-Zip to shell context menu（当前用户 / 所有用户）
   - Cascaded context menu（级联到 `7-Zip` 子菜单）
   - Icons in context menu / Show CRC SHA submenu 等
   - Linux 映射：**File manager** 页。按 Nautilus / Dolphin 勾选目标，显示
     「未安装 / 已为当前用户安装 / 已为所有用户安装」；按钮「为当前用户安装」
     「删除当前用户的副本」（无需 root，写入 `~/.local/share`）以及
     「为所有用户删除…」（pkexec 删除 `/usr/share` 下的系统副本，可取消）。
     安装后重启运行中的文件管理器。snap / Flatpak 沙箱内禁用并说明原因。
3. **Folders**：临时/工作目录。
   - `Specify a location for temporary archive files.`（工作目录）
   - 临时目录路径 + `...`；可留空用系统临时目录。
4. **Editor**：编辑器路径 + `...`（`*.exe` 过滤）。F4 用它打开文件。
5. **Settings**：界面与行为开关
   - Show ".."（显示上级项）
   - Show real file icons（用真实文件图标而非通用图标）
   - Show system menu（右键里附系统菜单）
   - Full row select（整行选中）
   - Show grid（网格线）
   - Single click to open an item（单击打开）
   - Alternative selection mode（替代选择模式）
   - Use large pages（26.01 起 Linux 也支持大页；默认按引擎能力）
   - Memory usage for extraction（解压内存上限，`-memuse` 相关）
6. **Language**：语言下拉（加载 `Lang/*.txt`），切换后立即重建菜单与工具栏。

### 6.5 Properties（属性）

Windows 版用系统属性页 + 7-Zip 自己的字段。我们自绘单页：

- 名称、完整路径、类型
- 大小 / 打包后大小 / 压缩比 / CRC
- 修改 / 创建 / 访问时间
- 属性（只读、隐藏、目录、加密、固实）
- 方法、块大小、主机 OS（归档内）
- 注释（只读展示，⛔ 不可写）

---

## 7. 状态栏（每面板四段）

`PanelListNotify.cpp:759` 的 `Refresh_StatusBar()`：

| 段 | 内容 |
|---|---|
| 0 | `{选中数} / {总数} object(s) selected`（字符串资源 `IDS_N_SELECTED_ITEMS`，`{0}` 被替换成 `N / M`） |
| 1 | 选中项总大小（无选中时为空） |
| 2 | 焦点项大小 |
| 3 | 焦点项修改时间 |

宽度比例默认 `220 / 320 / 420 / 剩余`（`Panel.cpp:580`）。大小用
`ConvertSizeToString`：`0` → 空，`<1K` → `N bytes`，否则 `K/M/G` 一位小数。

---

## 8. 右键菜单

### 8.1 FM 窗口内右键

与 File 菜单同源（`CPanel::OnContextMenu` → `CreateFileMenu(..., programMenu=false)`），
区别：不显示 `Exit`；`Diff`/`Benchmark2` 之类没有配置时直接不插入。
顺序：

```
Open
Open Inside
Open Inside *
Open Inside #
Open Outside
View
Edit
---
Rename
Copy To...
Move To...
Delete
---
Split file...
Combine files...
---
Properties
Comment...
CRC ▸ (CRC-32 ... BLAKE2sp, *)
Diff
---
Create Folder
Create File
---
Link...
Alternate streams
```

**在文件系统目录里**，菜单最前面还会插入 7-Zip 资源管理器右键项
（`CreateSevenZipMenu`），即：`7-Zip ▸`（级联）或散开的一组：
`Extract files...` / `Extract Here` / `Extract to "<name>\"` / `Test archive` /
`Add to archive...` / `Add to "<name>.7z"` / `Add to "<name>.zip"` /
`CRC SHA ▸`。**在归档内部**不插入这一组（只显示 FM 自己的命令）。

### 8.2 文件管理器（Nautilus/Dolphin）右键

来自同一个 shell 扩展（`Explorer/ContextMenu.cpp`）：

| 项 | 条件 | 动作 |
|---|---|---|
| Open archive | 选中的是归档 | 用 FM 打开 |
| Extract files... | 选中的是归档 | 解压对话框 |
| Extract Here | 同上 | 解压到当前目录（`-o.`） |
| Extract to "name\" | 同上 | 解压到以归档名命名的子目录 |
| Test archive | 同上 | `7z t` |
| Add to archive... | 选中任意文件/目录 | 压缩对话框 |
| Add to "name.7z" | 同上 | 快速压缩，7z 格式 |
| Add to "name.zip" | 同上 | 快速压缩，zip 格式 |
| CRC SHA ▸ | 文件（非目录） | 10 种算法 + `*` + `SHA-256 -> file.sha256` + `Checksum : Test` |
| --- | | |
| `7-Zip` 级联开关 | 设置 | 整组收进一个子菜单 |

`SHA-256 -> file.sha256` 生成 `file.sha256`（`<hash> *<文件名>` 格式，
与 `sha256sum` 兼容）。`Checksum : Test` 读取同目录下的 `.sha256` 文件校验，
没有则提示。

---

## 9. 不可实现 / 不适用（⛔）

| 功能 | 原因 | 处理 |
|---|---|---|
| Comment...（写归档注释） | 7-Zip 命令行无写注释命令 | 菜单置灰 + tooltip 说明；只读展示已有注释 |
| Alternate streams | NTFS 专属 | 菜单置灰；解压时可以忽略流 |
| Restore file security（NTFS ACL） | Windows 安全描述符 | 隐藏；Linux 权限位由 7zz 自然保留 |
| Compress shared files | Windows 文件共享语义 | 隐藏 |
| Create SFX archive | 需要 Windows 的 `.sfx` 模块；Linux 发行包不带 | 置灰；允许用户手动指定 `-sfx` 模块路径（高级参数） |
| Benchmark 2（总计模式） | 仅 `UNDER_CE` 编译 | 不实现 |
| Network / Computer 根节点 | Windows Shell 命名空间 | 用 GIO 挂载点列表替代（◇） |
| 回收站 | Windows `SHFileOperation` | 用 GIO `trash`；`Shift+Del` 直接删（◇） |
| Compress & email | Windows MAPI | 不实现 |
| 文件关联（全用户） | 需要 root/注册表 | 置灰；只做用户级 `xdg-mime`（◇） |

---

## 10. 持久化配置（注册表 → `config.toml`）

7zFM 存在注册表 `HKCU\Software\7-Zip\FM`，我们存
`~/.config/zipbox/config.toml`：

| Windows 键 | 内容 | 我们的字段 |
|---|---|---|
| `PanelPath0/1` | 两个面板的最后路径 | `panel.left/right` |
| `LastPanel` | 焦点面板 | `active` |
| `ListMode` | 每个面板的视图模式 | `view_mode` |
| `SortMode` | 排序键 + 升/降 | `sort_key`, `sort_ascending` |
| `Columns` | 每类文件夹的列宽/列序/可见列 | `columns.<type>` |
| `Toolbar` | 两套工具栏开关、大按钮、文字 | `toolbar.*` |
| `FastFolders` | 10 个书签 | `favorites` |
| `FolderHistory` | 路径历史 | `history` |
| `ArcHistory` | 归档路径历史 | `archive_history` |
| `Editor` | 编辑器路径 | `editor` |
| `WorkDir` | 临时/工作目录 | `work_dir` |
| `Lang` | 界面语言 | `language` |
| `ShowDots` / `FullRow` / `ShowGrid` / `SingleClick` / `AltSelection` / `ShowRealIcons` / `ShowSystemMenu` / `AutoRefresh` | 界面开关 | `ui.*` |
| `TimestampLevel` / `TimestampShowUTC` | 时间戳显示 | `timestamp.*` |

---

## 11. 命令行与文件关联（现有实现沿用）

`zipbox [路径]` 打开 GUI；无窗口动作：

| 参数 | 行为 |
|---|---|
| `--extract-here <归档...>` | 解压到当前目录 |
| `--extract-to-name <归档...>` | 解压到 `<归档名>/` 同名目录 |
| `--extract-dialog <归档>` | 先开解压对话框 |
| `--test <归档...>` | 测试 |
| `--crc <算法> <文件...>` | 算校验值（`CRC32/CRC64/XXH64/MD5/SHA1/SHA256/SHA384/SHA512/SHA3-256/BLAKE2sp/*`） |
| `--crc-save <算法> <文件...>` | 写 `<文件>.sha256` 等校验文件（`<哈希> *<名>` 格式） |
| `--crc-check <文件...>` | 对照旁边的校验文件验证（OK/FAILED，退出码 0/1） |
| `--add-dialog <文件...>` | 压缩对话框 |
| `--add-quick <7z\|zip> <文件...>` | 快速压缩到 `<名字>.7z/.zip` |
| `--open <归档>` | GUI 打开归档 |

`.desktop` 的 `MimeType` 覆盖：7z、zip、rar、tar、gz、bz2、xz、zst、cab、iso、wim、001。

---

## 12. Win32 → GTK4 对照

| 7zFM | GTK4 / Relm4 |
|---|---|
| 菜单栏（Win32 MENU） | `gtk::PopoverMenuBar` + `gio::Menu` 模型 |
| 菜单命令 ID + `WM_COMMAND` | `gio::SimpleAction`（`win.<name>`）+ `Msg::Command(Command)` |
| 加速键表 + `OnKeyDown` | `app.set_accels_for_action` + `EventControllerKey`（Num 键、Alt+数字） |
| 工具栏（`TOOLBARCLASSNAME`） | `gtk::Box` + `gtk::Button`（`flat`），可开关 |
| 地址栏（`ComboBoxEx`） | `gtk::Entry` + `MenuButton` + `Popover` |
| 列表（`SysListView32` / 虚拟列表） | `gtk::ColumnView` + `gio::ListStore`；图标视图用 `GridView` |
| 每面板状态栏（4 段） | 每面板一个 `gtk::Box`，4 个 `Label` + 分隔线 |
| 进度窗口 | 独立 `gtk::Window` + `ProgressBar` + 文件列表 |
| 属性页（`CPropertySheet`） | `gtk::Stack` + 左侧 `ListBox`（或 `Notebook`） |
| 托盘/单实例 | `GtkApplication`（已有单实例） |
| 注册表 | `config.toml` |

---

## 13. 验收清单（P1–P6 共用）

**结构**
- [ ] 菜单栏 6 项，条目、顺序、分隔符与 §2 一致
- [ ] 工具栏两套按钮，可分别开关；大按钮/文字开关生效
- [ ] 每面板路径栏 + 历史下拉；Enter/Esc 行为正确
- [ ] 每面板四段状态栏，数值正确
- [ ] F9 单/双面板；Tab 切换；Alt+F1/F2 聚焦路径栏

**命令**
- [ ] §2 每个菜单项都能触发对应行为（未实现的置灰，而不是静默失败）
- [ ] §3 每个快捷键都生效，且不与 GTK 内置绑定冲突
- [ ] 只读 / 归档内 / 选中数量等使能规则与源码一致

**对话框**
- [ ] Extract / Add / Compress Options / Options 六页 / Split / Combine /
      Copy To / Create Folder / Create File / Select 字段齐全
- [ ] 覆盖模式 5 种、路径模式 4 种全部生效

**一致性**
- [ ] 排序自然序 + 文件名次级键 + 目录优先
- [ ] 状态栏大小格式与 7-Zip 一致
- [ ] 书签 Alt+0..9 / Alt+Shift+0..9
