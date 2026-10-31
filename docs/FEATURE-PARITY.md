# 7zipShell 与 Windows 版 7-Zip File Manager 的功能 / UI 对照

对照基线：**Windows 7-Zip 26.05（2026-10-21）** —— 官方变更日志与 File Manager
帮助文档（菜单项、Options 对话框）逐条核对。压缩引擎统一走官方 7-Zip 命令行，
所以纯压缩/解压行为可与 Windows 版完全一致；差异集中在 GUI 层与引擎版本。

## 图例 / Legend

| 符号 | 含义 |
|------|------|
| ✅ | 已实现，行为与 Windows 版一致 |
| ◐ | 已实现但有差异（见备注） |
| ❌ | 未实现（在 [路线图](#路线图) 中排期） |
| ⛔ | 无法实现：官方 7-Zip 命令行未提供该能力 |

---

## 0. 引擎版本（已对齐）

| | Windows 7-Zip | 7zipShell |
|---|---|---|
| 版本 | **26.05**（2026-10-21） | **26.05**（`.deb` / AppImage 内置官方 `7zz`，路径 `/usr/lib/7zipshell/7zz`） |

打包版自带 26.x 引擎，优先于 `$PATH` 里的任何旧版（源码构建时仍用系统 7-Zip，
即 Ubuntu 的 23.01）。因此下表中的能力**在打包版里都已可用**；只有直接用
系统旧引擎跑源码构建时才会缺：

| 新增能力 | 引入版本 | 影响 |
|---|---|---|
| 哈希：SHA-512 / SHA-384 / SHA3-256 / MD5 | 24.09 | CRC SHA 菜单缺项（本项目已按引擎版本自动放开） |
| 哈希：XXH64 | 24.01 | 同上 |
| 格式：ZSTD 解压（`.zst`，以及 zip/squashfs/rpm 里的 zstd） | 24.01 | 无法解压新格式 |
| 默认字典加大（mx5=32MB、mx7=128MB、mx9=256MB） | 24.09 | 压缩率略低于新版 |
| `-myv={MMNN}` 解码兼容版本、`-myfa/-myfd` 过滤器开关 | 24.05 | 无法控制兼容性 |
| `-spo[d|c|r]` 输出目录生成规则 | 26.01 | 解压目标目录命名规则不可控 |
| `-smemx` RAR 大字典内存上限 | 24.03 | 大字典 RAR 无保护 |
| RISCV / ARM64 自动过滤器 | 23.00+ | 压缩率 |
| >64 线程、bzip2 提速 15-40%、Linux 大页 | 25.00 / 26.01 | 性能 |
| **安全修复**（XZ 堆溢出 RCE、NTFS/UDF/WIM/SquashFS/UEFI 越界读、符号链接安全、MotW 保留等） | 24.01–26.05 | **解压恶意档案有风险** |

> 引擎探测顺序：`$SEVENZIP_GUI_BINARY` → `Options > Engine` 里配置的路径 →
> 内置 `7zz` → `$PATH` → `/usr/lib/7zip/7z`。CRC SHA 菜单按引擎版本自动放开
> 算法：26.x 上显示 CRC32 / CRC64 / SHA-1 / SHA-256 / BLAKE2sp / XXH64 /
> SHA-384 / SHA-512 / SHA3-256 / MD5 共 10 项（与 Windows 26.x 一致）。

---

## 1. File 菜单

| 官方菜单项 | 快捷键 | 7zipShell | 备注 |
|---|---|:---:|---|
| System（系统 shell 命令子菜单） | — | ◐ | 对应我们集成到 Nautilus / Dolphin 的右键菜单 |
| Open | Enter | ✅ | |
| Open Inside | Ctrl+PgDn | ✅ | |
| Open Inside *（只打开顶层归档容器） | — | ❌ | |
| Open Inside #（Parser 模式，列出文件内部的归档） | — | ❌ | CLI 有 `-t#` |
| Open Outside | Shift+Enter | ✅ | 在新窗口打开；`Up One Level`（Backspace）才是退出/上级 |
| View | F3 | ✅ | 文本 / 十六进制 |
| Edit | F4 | ◐ | 调用系统编辑器，未做"编辑后写回压缩包" |
| Rename | F2 | ✅ | 压缩包内同样可用（`7z rn`） |
| Copy To... | F5 | ✅ | |
| Move To... | F6 | ✅ | |
| Delete | Delete | ✅ | 压缩包内同样可用（`7z d`） |
| Split file... | — | ✅ | `.001 .002 …` |
| Combine files... | — | ✅ | |
| Properties | Alt+Enter | ✅ | |
| Comment | Ctrl+Z | ⛔ | CLI 23.01/26.05 均无 `c` 命令 / `-z` 开关 |
| Calculate checksum | — | ✅ | 含压缩包内文件 |
| Diff | — | ✅ | Options > Editor 里配置外部比较工具 |
| Create Folder | F7 | ✅ | |
| Create File | Shift+F4 | ✅ | 本地与压缩包内均可 |
| Link...（创建符号链接/硬链接） | — | ✅ | 含目录硬链接的 EPERM 报错 |
| Alternate Streams | — | ⛔ | NTFS 专有，Linux 无对应 |
| Exit | Alt+F4 / Ctrl+Q | ✅ |

> 另外 Windows 7-Zip 的 **Add to archive / Extract / Test** 不在 File 菜单里，
> 而在工具栏与右键菜单；我们同时放进了 File 菜单（更易发现）。

## 2. Edit 菜单

| 官方菜单项 | 快捷键 | 7zipShell | 备注 |
|---|---|:---:|---|
| Select All | Shift+Num+ | ◐ | 我们是 Ctrl+A |
| Deselect All | Shift+Num- | ◐ | 我们是 Ctrl+D |
| Invert Selection | Num* | ◐ | 我们是 Ctrl+I |
| Select... | Num+ | ✅ | |
| Deselect... | Num- | ✅ | |
| Select by Type | Alt+Num+ | ✅ | 也支持 `Alt++` |
| Deselect by Type | Alt+Num- | ✅ | 也支持 `Alt+-` |
| Insert（切换当前项选择） | Insert | ✅ | 选中后自动移到下一行 |

## 3. View 菜单

| 官方菜单项 | 快捷键 | 7zipShell | 备注 |
|---|---|:---:|---|
| Large Icons / Small Icons / List / Details | Ctrl+1…4 | ✅ | 图标/列表模式只显示文件名，详情在工具提示里（与 Windows 一致） |
| Sort by Name / Type / Date / Size | Ctrl+F3…F6 | ✅ | 表头点击同样可用 |
| Unsorted | Ctrl+F7 | ✅ | 关闭排序，恢复原始顺序 |
| Flat View（平铺显示所有文件） | — | ✅ | 压缩包内与本地目录都支持，名称显示为完整路径 |
| 2 Panels | F9 | ✅ | |
| Toolbars（工具栏开关子菜单） | — | ❌ | |
| Open Root Folder | \ | ◐ | 我们是根按钮 / 根目录项 |
| Up One Level | Backspace | ✅ | |
| Folders History... | Alt+F12 | ✅ | 双击列表项跳转 |
| Refresh | Ctrl+R | ✅ | |
| Auto Refresh | — | ✅ | `QFileSystemWatcher` + 防抖，保留选中项 |
| Favorites 菜单（Add folder to Favorites） | — | ✅ | 添加 / 打开 / 移除 |
| 文件夹书签 | Alt+0…9 | ✅ | `Alt+0..9` 打开、`Shift+Alt+0..9` 设置，与 Windows 一致 |

## 4. Tools / Help

| 官方菜单项 | 快捷键 | 7zipShell | 备注 |
|---|---|:---:|---|
| Options... | — | ◐ | 我们 3 页，官方 6 页 |
| Benchmark | — | ✅ | `7z b`，可调线程/字典 |
| Contents... | F1 | ❌ | |
| About 7-Zip... | — | ✅ | |

## 5. Options 对话框

| 官方页 | 内容 | 7zipShell |
|---|---|---|
| System | 文件关联管理（当前用户 / 所有用户，逐扩展名 4 态） | ❌（Linux 用 .desktop / mime） |
| 7-Zip | 集成到右键菜单、级联菜单、菜单图标、消除根目录重复、可选右键项列表 | ◐（安装脚本 + `.deb` 全局菜单） |
| Folders | 工作目录（系统临时 / 当前 / 指定） | ✅ | 映射到 `-w`；"仅移动磁盘"为 Windows 概念 |
| Editor | 查看器 / 编辑器 / Diff 程序路径 | ◐ | 编辑器（F4）与 Diff 程序可配；查看器为内置 |
| Settings | 显示 `..` 项、真实文件图标、整行选择、网格线、单击打开、隐藏文件、交替行色 | ✅ | 替代选择模式 / 系统菜单 / 大页为 Windows 概念 |
| Language | 语言 + 已翻译行数 | ✅（English / 简体中文，即时切换） |

## 6. 压缩对话框（Add to Archive）

| 官方选项 | 7zipShell | 备注 |
|---|:---:|---|
| Archive 名称 / 浏览 | ✅ | |
| Format（7z/zip/tar/wim/gzip/bzip2/xz） | ✅ | |
| Compression level（Store…Ultra） | ✅ | 0/1/3/5/7/9 |
| Compression method（LZMA2/LZMA/PPMd/BZip2/Deflate/Deflate64/Copy） | ✅ | 按格式过滤 |
| Dictionary size | ✅ | 仅对支持的方法生效 |
| Word size（PPMd） | ✅ | 内联 `-mm=PPMd:mem=…:o=…` |
| Number of threads | ✅ | |
| Solid block size | ✅ | `-ms=on/off`（无自定义块大小） |
| Block size（BCJ2） | ❌ | |
| **Memory usage limit**（`-mmemuse`） | ✅ | |
| Update mode（4 种） | ✅ | `a` / `u` / freshen / sync |
| Delete files after compression（`-sdel`） | ✅ | |
| **Path mode**（Full / Relative / No path / Absolute） | ✅ | 绝对路径用 `-spf`；"无路径"由 GUI 平铺后添加 |
| **Options 按钮**（22.00+）：元数据选择、NTFS 选项（符号链接/硬链接/备用流/文件安全）、"不改变源文件最后访问时间" | ❌ | |
| Encryption（密码 / 加密文件名） | ✅ | AES-256 |
| Split to volumes（`-v`） | ✅ | |
| Exclude files（`-xr!`） | ✅ | |
| **Parameters 自由输入框**（任意开关） | ✅ | 按原样传给引擎 |

## 7. 解压对话框（Extract）

| 官方选项 | 7zipShell | 备注 |
|---|:---:|---|
| Extract to（支持 `*` 被归档名替换） | ✅ | GUI 侧替换为归档名 |
| **Eliminate duplication of root folder**（`-spe`） | ✅ | |
| **Path mode**（含 Absolute pathnames） | ❌ | |
| Overwrite mode（4 种） | ✅ | `-aoa/s/t/u` |
| Restore file security（WIM） | ⛔ | Windows ACL |
| Delete archive after extraction | ❌ | |
| Include mask / 密码 | ✅ | |

## 8. 右键菜单 / 系统集成

| 官方（Explorer 右键） | 7zipShell | 备注 |
|---|:---:|---|
| Open archive / Extract here / Extract to <dir> | ✅ | |
| Test | ✅ | |
| CRC SHA（CRC32 / CRC64 / SHA-1 / SHA-256 / SHA-384 / SHA-512 / SHA3-256 / MD5 / XXH64 / BLAKE2sp） | ✅ | 10 项齐全（内置 26.x 引擎），压缩包内文件也可计算 |
| CRC SHA → `file.sha256` 生成与校验 | ✅ | `-thash`，生成结果与 `sha256sum` 一致 |
| Compress to <name>.7z / .zip（无对话框） | ✅ | |
| Compress and email | ⛔ | 无邮件客户端集成 |
| 级联菜单 / 菜单图标开关 | ◐ | Nautilus 子菜单、Dolphin service menu |
| 文件关联管理 | ◐ | `.desktop` / mime |

## 9. UI 细节差异

| 项目 | Windows 7-Zip | 7zipShell |
|---|---|---|
| 菜单图标 | **无图标**（经典菜单） | 部分带图标（文件操作类），更接近 Linux 习惯 |
| 工具栏 | 可开关/自定义 | 固定，不可自定义 |
| 图标风格 | 自带图标集 | 自绘 SVG（与操作语义一一对应） |
| 文件列表图标 | 可显示真实文件图标 | 通用文件/文件夹图标 |
| 列 | Name / Size / Packed / Type / Modified / Attributes / CRC / Encrypted / Method / Block | Name / Size / Packed / Type / Modified / Attributes / CRC（无 Encrypted、Method、Block 列） |
| 排序 | 26.00 起以文件名作次级排序键 | 仅单键排序 |
| 状态栏 | 选中数/大小、当前路径 | 同 |
| 拖放（拖入=添加/移动，拖出=解压） | ✅（4.23 起） | ✅ 本地=真实文件 URL；压缩包内=先解压到临时目录再拖出；拖入压缩包=添加条目 |
| 拖放的复制/移动语义 | ✅ | ✅ 同一文件系统=移动，跨设备=复制；Ctrl 强制复制、Shift 强制移动 |
| 右键拖放（弹出菜单） | ✅ | ✅ | 复制到此处 / 移动到此处 / 链接到此处 / 取消 |
| 新窗口（Open Outside / File > New） | ✅ | ❌ 单窗口 |
| 双面板切换 | Tab | ✅ Tab（表格内）/ F9（开关第二面板） |
| 根目录项（Computer / Documents / Network / `\\.`） | ✅ | ◐ 挂载点下拉框 |
| 深色模式 | —（Windows 版没有） | ✅ | 跟随系统 / 浅色 / 深色（Linux 特有增强） |

## 10. 快捷键差异

| 键 | Windows 7-Zip | 7zipShell |
|---|---|---|
| Enter | Open | 打开内部（进文件夹/压缩包） |
| Shift+Enter | Open Outside（新窗口） | — |
| Ctrl+PgDn / Ctrl+PgUp | Open Inside / 上级 | 打开内部 / 打开外部 |
| Delete | 删除 | ✅ 同 |
| F8 | — | 删除（额外） |
| Ctrl+O / Ctrl+W | — | 打开/关闭压缩包 |
| Ctrl+A / Ctrl+D / Ctrl+I | — | 全选/取消/反选（Windows 用 Num 键） |
| Num+ / Num- / Num* | 选择/取消/全选 | 选择/取消（反选在 Ctrl+I） |
| Shift+F4 | Create File | — |
| Alt+F12 | Folders History | — |
| Ctrl+F3…F7 | 排序 | — |
| Ctrl+1…4 | 视图模式 | — |
| Ctrl+C | 复制文件名 | ✅ |
| Insert | 切换选择 | — |
| Alt+F1 / Alt+F2 | 编辑左/右面板地址 | — |
| Alt+↑ | 在另一面板打开同一文件夹 | — |
| Alt+← / Alt+→ | 在另一面板打开当前文件夹 | — |

---

## 无法实现的功能 ⛔

| 功能 | 原因 |
|---|---|
| 压缩包注释（Comment，Ctrl+Z） | 官方 7-Zip 命令行没有 `c` 命令，也没有 `-z` 开关（23.01 与 26.05 均如此）。需直接读写归档头，超出"调用官方 CLI"的范围。 |
| Alternate Streams（NTFS 备用数据流） | NTFS 专有，Linux 无对应概念 |
| Restore file security（WIM 的 Windows ACL） | Windows 安全描述符 |
| Compress and email | 依赖 MAPI / 邮件客户端 |
| RAR 写入 / 编辑 | RAR 格式闭源，7-Zip 本身只读 |

## 路线图

按价值排序：

1. ~~**引擎升级到 7-Zip 26.x `7zz`**~~ —— ✅ 已完成：`.deb` / AppImage 内置官方 `7zz` 26.05
2. ~~**拖放**~~ —— ✅ 已完成：拖出（本地/压缩包）、拖入（复制/移动/加进压缩包），含目标文件夹行识别
   剩余：右键拖放菜单
3. ~~**压缩包内复制/移动条目**、Create File、Link...~~ —— ✅ 已完成
4. ~~**Flat View**、Folders History（Alt+F12）、Favorites、文件夹书签~~ —— ✅ 已完成
5. ~~压缩对话框：Path mode、Memory usage limit、Parameters 字段~~ —— ✅ 已完成
   （剩 Options 按钮的元数据 / NTFS 选项）
6. ~~解压对话框：Eliminate duplication of root folder、`*` 归档名替换~~ —— ✅ 已完成
7. ~~视图模式（大/小图标、列表、详情 `Ctrl+1..4`）、Auto Refresh~~ —— ✅ 已完成
8. ~~CRC SHA → `file.sha256` 生成与校验~~ —— ✅ 已完成
9. ~~Options 对话框补齐（Editor 页）~~ —— ✅ 已完成（剩 Folders / Settings 页）
10. ~~Linux 自解压 `.run` 包、深色模式~~ —— ✅ 已完成

---

## 已验证

以下流程已在 Xvfb 下用自动化 UI 脚本实测通过：

- 进入压缩包子目录 → 新建文件夹 → 重命名 → 删除 → 退出压缩包
- 向压缩包子目录添加文件（`docs/extra.txt`）
- 分割文件（59 个分卷）→ 合并 → MD5 与原文件一致
- 压缩包内文件的 CRC32 / SHA-256 计算，结果与 `sha256sum` 一致
- 四种更新模式（`a` / `u` / freshen / sync）与 `-sdel`
- PPMd + 字长、Deflate 无字典参数、LZMA2 字典参数的命令行构造
- 图标与操作一一对应（工具栏 12 项 + 导航栏 6 项，统一尺寸）
- 拖放：本地文件拖到文件夹行被移动进去；压缩包内条目拖出走临时目录、拖回写入压缩包
- 压缩包内复制/移动（`sub/old.txt` 复制成功、移动后原条目被删除）
- 新建文件（本地 + 压缩包内）、符号链接与硬链接（inode 一致）、目录硬链接报 EPERM
- Flat View（`sub/inner.txt`、`sub/old.txt` 平铺显示）、文件夹历史、收藏夹、书签 `Alt+1` 跳转
- `-mmemuse`、`-spf`、`-spe`、自由 Parameters 确实改变结果（有单测覆盖）
- 四种视图模式（`Ctrl+1..4`）切换正常，选中项与当前行会保留
- Tab 切换面板、Insert 选择、Select by Type（txt 两个文件被同时选中）、`Ctrl+F6` 按大小排序
- Flat View 对符号链接循环安全：`a/back -> ..` 不被跟随，内存稳定（修复前 `QDirIterator` 无限递归导致进程被杀）
- Flat View 在 137 万文件的家目录上：扫描在工作线程执行（UI 不卡）、内存稳定、CPU 短暂占用后回落
- 全部 ctest 通过（`SltParser` / `ArchiveJob` / `FileSplitter`）
