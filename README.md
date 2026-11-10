# zipbox

7-Zip File Manager 的 Linux 复刻版 —— 用 Qt Widgets (C++) 编写，压缩引擎调用官方
7-Zip 命令行（`7zz` / `7z`），界面与交互对齐 Windows 版 7-Zip File Manager。

A Linux clone of the 7-Zip File Manager, built with Qt Widgets (C++). The
compression engine is the official 7-Zip command line tool.

## 功能 / Features

- **文件管理器**：双栏面板（F9 切换）、驱动器/挂载点下拉框、地址栏、列排序、多选、
  目录导航（Back / Up / Home / Root / Refresh）
- **压缩包浏览**：直接进入压缩包内部浏览目录树（7z / zip / tar / rar / iso / cab / wim…），
  从任意分卷（`.001` / `.partN.rar`）打开；Backspace / Ctrl+PgUp 退出压缩包
- **压缩**：7z / zip / tar / wim / gzip / bzip2 / xz，压缩等级、压缩算法（LZMA2 /
  LZMA / PPMd / BZip2 / Deflate / Deflate64 / Copy）、字典大小、PPMd 字长、线程数、
  固实压缩、分卷、四种更新模式、排除掩码、压缩后删除源文件、AES-256 加密、
  加密文件名
- **解压**：目标目录、四种覆盖模式（覆盖 / 跳过 / 自动重命名解压文件 / 自动重命名
  已存在文件）、还原路径、包含掩码、密码
- **压缩包编辑**：删除条目（Del / F8）、重命名（F2，改目录名带动子项）、新建文件夹
  （F7）、向压缩包子目录添加文件；支持 7z / zip / tar / wim
- **分割 / 合并**（Split File… / Combine Files…）：任意文件按大小切成
  `.001 .002 …`，可逆合并，缺卷检测
- **测试压缩包**、**基准测试**（`7z b`）
- **自带 7-Zip 26.x 引擎**：`.deb` / AppImage 内置官方 `7zz`（`/usr/lib/zipbox/7zz`），
  优先于系统里任何旧版 7-Zip，直接获得最新格式、哈希算法与安全修复
- **右键菜单（支持多选）**：对齐 Windows 版 7-Zip 的右键操作 —— 打开 / 查看 / 编辑、
  提取...、解压到当前文件夹、解压到“<文件夹>”、解压到对方面板、测试压缩包、
  添加到压缩包...、添加到“<名称>.7z”、复制 / 移动 / 删除 / 重命名、新建文件夹、
  属性、CRC SHA（CRC32 / CRC64 / SHA-1 / SHA-256 / BLAKE2sp，引擎 ≥ 24.09 时另有
  SHA-384 / SHA-512）、复制路径；多选时可批量压缩、逐个解压、
  批量测试（自动排队执行）
- **拖放**：从面板拖出文件（压缩包内条目自动解压到临时目录）、拖入文件夹复制/移动
  （Ctrl 强制复制、Shift 强制移动）、拖进压缩包即添加条目
- **查看器（F3）**：文本 / 十六进制，支持查看压缩包内文件（`7z e -so` 流式读取）
- **属性（Alt+Enter）**、重命名（F2）、删除（F8 / Del）、新建文件夹（F7）、移动（F6）
- **选择操作**：全选 / 取消全选 / 反选 / 按掩码选择（Num+ / Num-）
- **文件管理器右键集成**：在 Nautilus（GNOME 文件）和 Dolphin（KDE）中选中文件/文件夹
  后可直接“解压到当前文件夹 / 解压到... / 测试压缩包 / 添加到压缩包... / 压缩到当前文件夹
  / CRC 校验值”，操作在 zipbox 的对话框中执行，不打开主窗口
- **主题**：跟随系统 / 浅色 / 深色
- **自解压包**（`.run`）：`文件 > 创建自解压包...`，用 `/bin/sh` + `tar` 自解压，目标机无需安装 7-Zip
- **双语**：默认英文，可切换简体中文（`View > Language`，**即时生效**，无需重启）

## 快捷键 / Shortcuts

| 键 | 功能 | 键 | 功能 |
|---|---|---|---|
| F2 | 重命名 | Ctrl+O | 打开压缩包 |
| F3 | 查看 | Ctrl+W | 关闭压缩包 |
| F4 | 编辑（调用系统编辑器） | Ctrl+A | 全选 |
| F5 | 提取 / 复制 | Ctrl+D | 取消全选 |
| F6 | 移动 | Ctrl+I | 反选 |
| F7 | 新建文件夹 | Ctrl+R | 刷新 |
| F8 / Del | 删除 | Ctrl+T | 测试压缩包 |
| F9 | 双面板切换 | Alt+F5 | 添加到压缩包 |
| Alt+Enter | 属性 | Ctrl+PgDn / Enter | 打开内部（进入压缩包） |
| Backspace | 上级目录 / 退出压缩包 | Ctrl+PgUp | 打开外部（退出压缩包） |
| Num+ / Num- | 按掩码选择 / 取消 | Ctrl+Q | 退出 |

## 依赖 / Requirements

- Qt 6.5+（Widgets、Concurrent、LinguistTools）
- CMake ≥ 3.22、Ninja 或 Make、GCC 13+ / Clang 16+
- 7-Zip 命令行（Ubuntu：`sudo apt install 7zip`，提供 `/usr/bin/7zz`）。
  源码构建时用系统里的 7-Zip；打包（`.deb` / AppImage）会自动附带官方
  7-Zip **26.x** 引擎，也可在 `Tools > Options > Engine` 中手动指定路径

## 构建 / Build

```bash
cmake -S . -B build -G Ninja \
      -DCMAKE_PREFIX_PATH=/path/to/qt/6.x/gcc_64 \
      -DCMAKE_BUILD_TYPE=Release
cmake --build build
./build/zipbox
```

运行测试：

```bash
ctest --test-dir build --output-on-failure
```

开发辅助：`./build/zipbox --screenshot out.png` 渲染主窗口并保存 PNG
（用于无头环境下的 UI 冒烟检查）。

## 安装 / Install

```bash
cmake --install build --prefix ~/.local
```

安装内容：可执行文件、`share/applications/zipbox.desktop`（文件管理器右键
“打开方式”集成）、图标、翻译文件。

打包为 AppImage：

```bash
./packaging/appimage.sh      # 需要 linuxdeploy + linuxdeploy-plugin-qt
```

### Ubuntu 安装包 / .deb

```bash
./packaging/build-deb.sh                 # 默认在 ubuntu:24.04 容器里构建
./packaging/build-deb.sh --native        # 在本机构建（需要 qt6-base-dev 等）
```

用 `IMAGE=` 指定与目标系统一致的镜像（默认 `ubuntu:24.04`，即 Ubuntu 24.04 /
Linux Mint 22 等）。

产物：`dist/zipbox_<版本>_<架构>.deb`（主机只需 Docker，无需安装 Qt 开发库）。

```bash
sudo apt install ./dist/zipbox_0.1.0-1_amd64.deb
sudo apt remove zipbox
```

安装内容：

| 路径 | 说明 |
| --- | --- |
| `/usr/bin/zipbox` | 主程序 |
| `/usr/share/applications/zipbox.desktop` | 桌面启动项 |
| `/usr/share/icons/hicolor/.../zipbox.png` | 图标 |
| `/usr/lib/zipbox/7zz` | 内置 7-Zip 26.x 引擎 |
| `/usr/share/zipbox/translations/*.qm` | 界面翻译 |
| `/usr/share/nautilus-python/extensions/nautilus_zipbox.py` | Nautilus 右键菜单（全局） |
| `/usr/share/kio/servicemenus/zipbox.desktop` | Dolphin 右键菜单（全局） |
| `/usr/share/zipbox/packaging/` | 按用户安装脚本（可选） |

内置引擎：`/usr/lib/zipbox/7zz`（官方 7-Zip 26.x），`7zip` 只作为兜底放在
Recommends 里，不装也不影响使用。

依赖：`libxcb-cursor0`、`libqt6svg6`；推荐 `python3-nautilus`、
`gir1.2-nautilus-4.0`（Nautilus 菜单）与 `kio`（Dolphin 菜单）。`.deb` 安装
完成后会自动重启正在运行的文件管理器，让菜单立即出现；手动安装时执行一次
`nautilus -q` 即可。

从国内构建时，构建脚本默认把容器内的 apt 源换成
`https://mirrors.aliyun.com/ubuntu`（`archive.ubuntu.com` 经常很慢）；用
`APT_MIRROR= ./packaging/build-deb.sh` 可恢复官方源，或指定其他镜像。

## 文件管理器集成 / File manager integration

在文件管理器右键菜单里加入 **zipbox** 子菜单（压缩、解压、测试、CRC）：

```bash
./packaging/install-file-manager-integration.sh            # 自动查找可执行文件
./packaging/install-file-manager-integration.sh --binary ~/.local/bin/zipbox
./packaging/install-file-manager-integration.sh --force    # 覆盖系统级菜单
./packaging/install-file-manager-integration.sh --uninstall
```

如果已经通过 `.deb` 安装了系统级菜单，本脚本检测到之后只做提示、不再写用户级
文件（否则右键菜单会出现两份）。要让菜单改用当前构建的可执行文件，加
`--force`。

如果可执行文件需要额外的私有库（例如源码构建时 `~/local-libs` 里的
`libxcb-cursor.so.0`），用 `--libdir ~/local-libs` 或把目录放在二进制旁边，
安装脚本会自动补进 `LD_LIBRARY_PATH`；正式打包的版本不需要。

- **Nautilus (GNOME Files)**
  - 装有 `python3-nautilus` + `gir1.2-nautilus-4.0` 时：右键出现同级
    **zipbox** 菜单（文件和空白处都有）。用 `.deb` 安装时，安装程序会自动
    重启正在运行的 Nautilus（`nautilus --quit`，下次打开文件窗口时自动回来）；
    手动安装时执行一次 `nautilus -q`。
  - 未安装时自动退化为 Nautilus 脚本：右键 → 脚本/Scripts → **zipbox**。
    无需 root，立即生效。安装扩展的命令：
    `sudo apt install python3-nautilus gir1.2-nautilus-4.0`
  - 扩展目录：`~/.local/share/nautilus-python/extensions/nautilus_zipbox.py`
    （GNOME 43 及更新版本；旧版本使用 `~/.local/share/nautilus/python-extensions/`）。
- **Dolphin (KDE)**：右键 → **zipbox**（service menu，无需 root）。
- 其他文件管理器（Nemo / Caja / Thunar）可自定义动作，调用同样的命令行：
  `--extract-here`、`--extract-to DIR`、`--extract-dialog`、`--add-quick`、
  `--add-to ARCHIVE`、`--add-dialog`、`--test`、`--crc CRC32|CRC64|SHA1|SHA256|BLAKE2sp|…`、`--open`。
  这些命令只弹出操作对话框，不显示主窗口，结束后自动退出。

## 架构 / Architecture

```
src/
├── app/AppSettings.*        # QSettings 配置（~/.config/zipbox/zipbox.ini）
├── engine/
│   ├── SltParser.*          # 解析 `7z l -slt -ba` 机器可读输出（增量式）
│   ├── SevenZ.*             # 7-Zip 探测、列目录、分卷识别
│   ├── ArchiveJob.*         # 异步压缩/解压/测试/删除/重命名任务，进度解析
│   ├── FileSplitter.*       # 分割 / 合并（.001 .002 … 原始字节分卷）
│   └── FileScanner.*        # 本地目录扫描、类型名、挂载点
├── ui/
│   ├── MainWindow.*         # 菜单/工具栏/双栏编排、任务启动
│   ├── FilePanel.*          # 单侧面板（本地 / 压缩包两种模式）
│   ├── FileTableModel.*     # 虚拟化表格模型
│   ├── dialogs/             # 压缩/解压/密码/进度/属性/基准/选项
│   └── viewers/FileViewer.* # F3 文本/十六进制查看器
tests/                       # QTest：slt 解析器 + 引擎端到端往返
```

设计要点：

- **引擎层全部走 `7zz` 命令行**，功能与 7-Zip 100% 对齐（含加密、分卷、全部更新模式），
  输出用 `-slt` 机器格式解析，强制 UTF-8 控制台编码避免中文文件名乱码
- **stdin 永远关闭**，防止加密包在无密码时 7-Zip 阻塞等待控制台输入
  （此时会弹出密码框并自动重试一次）
- **大目录/大压缩包不卡界面**：解析在 `QtConcurrent` 工作线程进行，
  表格用 `QAbstractTableModel` 虚拟化
- Linux 上无盘符，驱动器栏映射挂载点（`/`、`$HOME`、`/media/*`、`/mnt/*`）

## 与原版的差异 / Known differences

逐项对照表见 **[docs/FEATURE-PARITY.md](docs/FEATURE-PARITY.md)**（✅ / ◐ / ❌ / ⛔
与 Windows 版 7-Zip File Manager 的完整功能对照）。当前主要差异：

- **压缩包注释**无法实现：官方 7-Zip 命令行没有 `c` 命令 / `-z` 开关
- **压缩包内复制 / 移动条目**暂未实现（需解压后重新添加，排期中）
- **拖放**（拖入面板添加、拖出解压）与 **目录树（F12）** 暂未实现
- F4 编辑压缩包内文件暂不支持（需解压后编辑再回写）
- 自解压 SFX 模块（Windows 用 `7zS.sfx`）尚未打包内置；计划提供 Linux `.run` 自解压包
- 应用内右键菜单已对齐 Windows 版 7-Zip（含多选与 CRC SHA）；文件管理器
  （Nautilus / Dolphin / Thunar）里的系统右键菜单需单独安装扩展

## 许可 / License

本项目代码按 MIT 许可。7-Zip 引擎由 Igor Pavlov 创建，
请遵循其原始许可（LGPL + unRAR restriction）。
