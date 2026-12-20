# zipbox

7-Zip File Manager 的 Linux 复刻版 —— **Rust + GTK 4** 编写，压缩 / 解压由官方
7-Zip 命令行工具（`7zz` / `7z`）完成，界面与交互对齐 Windows 版 7-Zip File
Manager。

A Linux clone of the 7-Zip File Manager, written in Rust with GTK 4. The
compression engine is the official 7-Zip command line tool.

> 仓库里 `src/`、`CMakeLists.txt` 是旧的 Qt 实现，仅作历史保留（`v1.0.0`）。
> 当前版本全部在 `crates/` 下。

## 为什么做 zipbox / Why zipbox

在 Linux 上处理加密的 7z 压缩包往往需要手敲 `7z` 命令，输入密码、选择输出目录、
处理重名覆盖都很繁琐。zipbox 把这些操作放进熟悉的双栏图形界面，底层仍然使用
官方 7-Zip 引擎，支持 AES-256 加密、加密文件名，以及嵌套在其他压缩包里的加密
归档，无需记忆命令行参数。

On Linux, working with encrypted 7z archives often means typing `7z` commands by
hand — entering passwords, choosing output folders and handling overwrites is
tedious. zipbox brings these tasks into a familiar two-panel graphical interface
while still using the official 7-Zip engine, with AES-256 encryption, encrypted
file names and encrypted archives nested inside other archives. No command-line
parameters to remember.

## 功能 / Features

**文件管理**

- 双面板（`F9` 切换），每面板独立的视图、排序、路径与历史；`Tab` 在面板间切换焦点
- `File > Open...`（`Ctrl+O`）文件选择器打开压缩包，`File > Recent Archives` 记住最近 10 个压缩包（可在 `工具 > 选项 > 设置` 清除该记录及打开对话框的最近文件列表）；首次启动显示欢迎引导页
- 路径栏：前进 / 后退历史、已挂载驱动器下拉、可直接输入路径
- 视图：大图标 / 小图标 / 列表 / 详细信息，每个面板状态栏右端一键切换
- 排序：名称 / 类型 / 日期 / 大小 / 不排序，时间戳五档精度并可切换 UTC
- 扁平视图、显示隐藏文件、自动刷新、`..` 上级项、工具栏可配置
- 剪贴板：剪切 / 复制 / 粘贴（`Ctrl+X/C/V`、`Ctrl+Insert`、`Shift+Insert`）；
  本地↔本地、归档→本地、本地→归档、归档↔归档复制与剪切；归档↔归档剪切先复制后删除，
  删除失败会撤回复制，分卷归档直接拒绝编辑
- 长任务有独立进度窗口：操作名、当前文件、速度、已用/剩余时间、暂停/继续、取消；
  覆盖解压/压缩、本地复制/移动/删除/拆分/合并以及拖放复制；后续操作排队并显示等待数量
- 本地复制、移动或粘贴到已存在的项目时先询问处理方式：覆盖、重命名保存（自动选择
  `name (1).ext` 这类空闲名称）或取消；取消不会写入任何内容，目录冲突按内部同名项逐项询问
- 收藏夹 10 个位置（`Alt+0`…`Alt+9` 打开，`Alt+Shift+0`…`Alt+Shift+9` 存入）
- 明 / 暗主题切换（标题栏右侧按钮）
- 界面语言：英语 / 德语 / 西班牙语 / 法语 / 意大利语 / 荷兰语 / 波兰语 / 葡萄牙语 / 芬兰语 / 瑞典语 / 越南语 / 俄语 / 日语 / 韩语 / 简体中文 / 繁体中文（香港、台湾），
  切换后程序自动重启生效
- 在线更新：`帮助 > 检查更新...` 同时查询 Gitee 与 GitHub 上的最新发行版（优先界面语言对应的镜像，另一个自动回退），有新版时显示发行说明并可
  下载安装（内置 HTTP 客户端，按发行版的 `SHA256SUMS` + Ed25519 签名校验；deb 经
  `pkexec apt-get` 安装，snap 走 App Center，Flatpak/AppImage 提示各自渠道；窗口在
  应用窗口内居中，`重新检查` 可原地再查一次）；启动时每天最多检查一次，可在
  `工具 > 选项 > 设置` 关闭

**压缩包**

- 直接进入压缩包浏览（7z / zip / tar / rar / iso / cab / wim / gz / bz2 / xz …），
  支持从任意分卷（`.001` / `.z01` / `.rNN` / `.partN.rar`）打开，缺卷会提示并可手动选择首卷；
  `退格` 或 `Ctrl+PgUp` 退出
- 嵌套压缩包：压缩包里的压缩包可直接进入浏览（只读，惰性解到缓存，
  最多 8 层）；缓存默认上限 2 GiB
- 归档内 `F4`：解出条目 → 编辑器保存 → 自动写回归档（临时副本 + 校验 +
  `.bak` + 原子替换）；solid 归档会重写整个块
- 解压：解压到当前文件夹、解压到同名文件夹、解压文件…（目标目录、四种覆盖方式、
  路径模式、掩码、密码）；目标文件已存在时可逐个选择覆盖 / 重命名 / 跳过，解压完成后
  汇总因已存在而跳过的文件（可在 `工具 > 选项 > 设置` 关闭）
- 压缩：添加到压缩包…（格式、压缩等级、方法、字典、字长、线程、固实块、分卷、
  更新模式、路径模式、压缩后删除源文件、AES-256 加密、加密文件名、附加参数）；
  “添加到 .7z / .zip” 不弹对话框
- 在压缩包内编辑：删除条目、`F2` 重命名、`F7` 新建文件夹；拖入或复制文件即加入压缩包
- 测试压缩包；分割文件…（`.001`、`.002`…）与合并文件…（缺卷会提示）
- 符号链接 / 硬链接创建
- 拖放：拖出（压缩包内的条目先解到临时目录，再交给目标程序）、拖入（默认复制到文件夹，
  按住 `Shift` 拖放本地文件／目录则移动；拖到文件夹图标进入该文件夹、拖到压缩包图标
  或打开的压缩包面板则加入压缩包）；压缩包内条目可拖到文件夹解压或拖到另一个压缩包追加

**引擎与集成**

- 自带 7-Zip 26.x 引擎：`.deb` 内置官方 `7zz`（`/usr/lib/zipbox/7zz`），优先于
  系统里任何旧版，直接获得最新格式与安全修复
- 工具菜单：`7zz b` 基准测试（MIPS 与耗时显示在文本窗口）、清理系统临时目录里
  zipbox 自己留下的临时文件
- 命令行动作（`--extract-here`、`--test`、`--crc` 等），供文件管理器菜单与脚本使用；
  文件管理器菜单（`--menu`）遇到已存在的目标文件时同样先询问覆盖 / 重命名 / 跳过，
  并在结束时列出被跳过的文件
- Nautilus（GNOME 文件）与 Dolphin（KDE）右键菜单子项 **zipbox**，安装 / 卸载时
  自动重启正在运行的文件管理器，菜单立即生效；也可在「选项 ▸ 文件管理器」中按
  文件管理器单独为当前用户安装 / 删除，或经 pkexec 删除所有用户的系统副本。
  子菜单支持打开压缩包、解压到当前文件夹 / 同名文件夹 / 解压文件…、测试压缩包，
  以及添加到压缩包… / 添加到 .7z / .zip 和 CRC SHA（计算校验值、生成 .sha256、校验文件）

## 快捷键 / Shortcuts

列表键作用于活动面板；菜单右侧标注同样的组合。

| 键 | 功能 | 键 | 功能 |
|---|---|---|---|
| `Enter` / 双击 | 打开光标项（文件夹 / 压缩包 / 文件） | `F2` | 重命名 |
| `Ctrl+O` | 打开压缩包... | `Ctrl+W` | 关闭窗口 |
| `Ctrl+PgDn` | 打开压缩包内的文件夹 | `F3` | 查看 |
| `退格` / `Ctrl+PgUp` | 上一级 / 退出压缩包 | `F4` | 编辑（`Shift+F4` 新建文件） |
| `Tab` | 焦点移到另一个面板 | `F5` / `F6` | 复制到… / 移动到… |
| `F9` | 单面板 / 双面板 | `F7` | 新建文件夹 |
| `Ctrl+L` | 输入到活动面板地址栏 | `Delete` | 删除到回收站（压缩包内为移除条目） |
| `Alt+F1` / `Alt+F2` | 输入到左 / 右面板地址栏 | `Alt+Enter` | 属性 |
| `Alt+Up` | 在另一个面板显示此文件夹 | `Ctrl+N` | 新建文件 |
| `Alt+Left` / `Alt+Right` | 在另一个面板打开光标项 | `Ctrl+A` | 全选 |
| `Alt+0`…`Alt+9` | 前往收藏夹位置 | `Num+` / `Num-` / `Num*` | 按掩码选择 / 取消 / 反选 |
| `Alt+Shift+0`…`Alt+Shift+9` | 把当前文件夹存入收藏夹 | `Shift+Num+` / `Shift+Num-` | 全选 / 全不选 |
| `Ctrl+1`…`Ctrl+4` | 大图标 / 小图标 / 列表 / 详细信息 | `Alt+Num+` / `Alt+Num-` | 按类型选择 / 取消 |
| `Ctrl+F3`…`Ctrl+F7` | 按名称 / 类型 / 日期 / 大小排序 / 不排序 | `Ctrl+H` | 显示隐藏文件 |
| `Ctrl+R` | 刷新 | `F1` | 帮助 |
| `Alt+F` `E` `V` `A` `T` `H` | 打开 文件 / 编辑 / 查看 / 收藏夹 / 工具 / 帮助 菜单 | `Ctrl+W` | 关闭窗口 |

`Shift+Delete` 或 `Shift` + 工具栏删除按钮彻底删除文件，删除前会弹出确认对话框；删除压缩包内的条目同样会先确认。

在 zipbox 内拖拽本地文件或文件夹时按住 `Shift` 为移动而不是复制（目标已存在时同样询问覆盖 / 重命名 / 取消）。用鼠标右键拖拽本地文件或文件夹到文件夹上，会弹出“复制或移动”对话框，可选择“复制到此处”“移动到此处”或取消。

菜单只显示当前可执行的条目：没有选中项目时自动隐藏打开、打开内部、打开外部、注释、查看/编辑、重命名、复制/移动/删除等命令；剪贴板为空时隐藏粘贴，空目录隐藏选择类命令，嵌套压缩包隐藏只读修改项。

程序内 `F1` 打开的帮助窗口里有同样的表格和更详细的说明（随界面语言显示）。

## 命令行 / Command line

```bash
zipbox [PATH...]                     # 打开窗口；给出路径则直接打开
zipbox [--password PW] ACTION [PATH...]

--extract-here PATHS                 # 解压到压缩包所在目录
--extract-to-name PATHS              # 每个压缩包解到各自的文件夹
--extract-dialog PATHS               # 用对话框解压
--test PATHS                         # 测试压缩包
--add-dialog PATHS                   # 对 PATHS 打开“添加到压缩包”对话框
--add-quick 7z|zip PATHS             # 压缩为 PATHS[0].7z 或 .zip
--open PATH                          # 在窗口中显示 PATH
--crc METHOD PATHS                   # 输出校验值
--crc-save METHOD PATHS              # 在每个文件旁写入 <文件>.<方法>
--crc-check PATHS                    # 校验 PATHS 中的 .sha256/.md5 文件
--menu                               # 文件管理器菜单使用的对话框
--help / --version
```

`METHOD`：`CRC32` `CRC64` `XXH64` `MD5` `SHA1` `SHA256` `SHA384` `SHA512`
`SHA3-256` `BLAKE2sp`（`-h` 是校验动作，不是 help）。

```bash
zipbox ~/Downloads/photo.7z
zipbox --extract-here ~/Downloads/*.7z
zipbox --crc SHA256 ~/Downloads/photo.7z
```

## 依赖 / Requirements

- GTK 4.14+、glib、graphene（`.deb` 的 `Depends` 由 `dpkg-shlibdeps` 自动生成）
- Rust 1.80+（`cargo`）
- 7-Zip 命令行：`.deb` 自带 `/usr/lib/zipbox/7zz`；从源码运行时装系统包
  （`sudo apt install 7zip`）或用 `SEVENZIP_GUI_BINARY` 指定

## 构建 / Build

```bash
cargo build --release          # → target/release/zipbox
cargo test                     # 单元测试
cargo fmt --check
cargo clippy --all-targets
```

无头环境检查界面（Xvfb）：

```bash
Xvfb :99 -screen 0 1280x800x24 &
DISPLAY=:99 ./target/release/zipbox
```

## 安装 / Install

### Ubuntu 安装包 / .deb

```bash
./packaging/build-deb-rust.sh      # 产物：dist/zipbox_<版本>_<架构>.deb
sudo apt install ./dist/zipbox_<版本>_<架构>.deb
sudo apt remove zipbox
```

构建脚本会下载官方 7-Zip 26.05 引擎并打进包里（`ENGINE_TARBALL=` 可复用已下载的
tarball），`DEBVERSION=` 可覆盖版本号。包名 `zipbox` 带 `Conflicts/Replaces/
Provides: 7zipshell`，可直接替换旧的 `7zipshell` 包。

### 自建 APT 仓库

```bash
bash ci/deb-repo.sh                 # build-deb/repo
REPO=~/public_html/zipbox bash ci/deb-repo.sh
```

需要 `reprepro` 或 `aptly`。脚本把 `dist/zipbox_*.deb` 加进 `stable`
仓库；正式对外时请给 Release 文件签名，否则客户端要写
`deb [trusted=yes] ...` 才能安装。

发布时运行 `bash ci/checksums.sh` 生成 `dist/SHA256SUMS`，再运行
`bash ci/sign.sh` 生成 `dist/SHA256SUMS.sig`；上传前用
`bash ci/preflight-release.sh dist/release-<版本>` 确认签名和每个包的哈希，
再把两者与 `.deb` / `.snap`
一起上传到 Gitee 与 GitHub 发行版；更新器同时查询两个镜像，先验证 Ed25519 签名，再核对包的
SHA-256。没有任何签名表的发行版（旧版或被人删掉了附件）不会被自动安装，
更新窗口只提供 Release Page；新发布必须带上 `SHA256SUMS` 和 `.sig`。
签名私钥默认在 `~/.config/zipbox/release-signing/ed25519.pem`，务必离线
备份；公钥内嵌在 `crates/zs-gui/src/update.rs` 的 `RELEASE_KEYS`。
发布前可运行 `bash ci/update-e2e.sh`，对线上发行版完整跑一遍验签与哈希
校验（需要网络）。

安装内容：

| 路径 | 说明 |
|---|---|
| `/usr/bin/zipbox` | 主程序 |
| `/usr/lib/zipbox/7zz` | 内置 7-Zip 26.x 引擎 |
| `/usr/lib/zipbox/refresh-file-managers.sh` | 重启文件管理器的辅助脚本 |
| `/usr/share/applications/zipbox.desktop` | 桌面启动项、压缩包默认打开方式 |
| `/usr/share/icons/hicolor/scalable/apps/zipbox.svg` | 图标 |
| `/usr/share/nautilus-python/extensions/zipbox.py` | Nautilus 右键菜单 |
| `/usr/share/kio/servicemenus/zipbox-*.desktop` | Dolphin 右键菜单 |
| `/usr/share/man/man1/zipbox.1.gz` | 手册页（`man zipbox`） |
| `/usr/share/doc/zipbox/` | README、版权、按用户安装脚本 |

`postinst` / `postrm` 会刷新 desktop / mime / 图标缓存，并在**原用户会话**里重启
正在运行的 Nautilus（`nautilus --quit`）与 KDE 菜单缓存（`kbuildsycoca`），装完
右键菜单立即可用，无需注销。

### Snap（应用中心）/ Snap

```bash
sudo snap install zipbox
```

Ubuntu 24.04 的**应用中心**里搜索 zipbox 也能安装；也可直接进入
<https://snapcraft.io/zipbox> 点“在桌面商店中查看”。构建与上架流程见
[`docs/SNAP.md`](docs/SNAP.md)。

snap 版运行在**严格沙箱**里，和 `.deb` 版的差别：

| 项目 | snap 版 |
|---|---|
| 可访问范围 | 家目录；外接盘需 `sudo snap connect zipbox:removable-media`。`/usr`、`/etc` 等系统目录不可读 |
| 右键菜单 | 用户级 Nautilus / Dolphin 菜单：先 `sudo snap connect zipbox:dot-local-share-file-managers`，再在 设置 ▸ 文件管理器 安装并重启文件管理器；系统级菜单仍需 `.deb`（设置页也有 Release Page 链接） |
| 命令行 | 内置的 7-Zip 命令也可用 `7zz` 调用（受沙箱限制） |
| 更新 | 由应用中心安装新版本；更新窗口里是“打开应用中心”按钮 |
| 设置与收藏 | `~/snap/zipbox/current/.config/zipbox/` |
| 外部编辑器（F4 自定义命令） | 沙箱内无法启动系统程序，改用默认应用打开 |

```bash
sudo snap refresh zipbox     # 手动更新
sudo snap remove zipbox      # 卸载
```

### AppImage

```bash
bash packaging/appimage.sh
# 产物：dist/zipbox-<版本>-x86_64.AppImage
```

需要 `linuxdeploy`、`linuxdeploy-plugin-gtk`、`appimagetool` 在 `PATH`
中，并用 `APPIMAGE_RUNTIME_FILE` 指向 type2 runtime。脚本会构建
release、装入 `7zz`、desktop、图标和 AppStream 元数据，再由 GTK 插件
部署依赖，最后用 `appimagetool --no-appstream` 打包（AppStream 已由
`appstreamcli` 单独校验）。AppImage 不经过包管理器，更新窗口只下载新包
并提示替换正在运行的文件；右键菜单可在「选项 ▸ 文件管理器」中为当前用户安装
（菜单直接启动这个 AppImage 文件）。

### Flatpak

需要 `flatpak-builder`（可用 Flathub 的 `org.flatpak.Builder`）以及
`org.gnome.Platform//49`、`org.gnome.Sdk//49` 和 Rust 扩展：

```bash
flatpak run org.flatpak.Builder \
  --force-clean --user --install --install-deps-from=flathub \
  --repo=build-flatpak/repo --state-dir=build-flatpak/state \
  build-flatpak/build packaging/flatpak/com.github.syukugai.ZipBox.yml

flatpak build-bundle build-flatpak/repo \
  dist/zipbox-<版本>-x86_64.flatpak com.github.syukugai.ZipBox
```

本地构建细节、`--filesystem=host` 与 Flathub 提交差异见
[`packaging/flatpak/README.md`](packaging/flatpak/README.md)。Flatpak
沙盒能运行捆绑的 `7zz`，压缩/解压正常；更新由软件中心负责。

### 手动安装 / Make-less install

```bash
install -m 755 target/release/zipbox ~/.local/bin/zipbox
install -m 644 packaging/zipbox.desktop ~/.local/share/applications/
```

## 文件管理器集成 / File manager integration

`.deb` 已包含系统级菜单；只想装菜单（不装包）时：

```bash
sh packaging/shell/install.sh                 # root 装系统级，普通用户装用户级
sh packaging/shell/install.sh --uninstall     # 清理所有新旧副本
BINARY=/path/to/zipbox sh packaging/shell/install.sh
```

脚本会先清掉所有历史安装名（`7zipshell` 与 `zipbox`）再装一份，避免菜单重复。
装完自动调用 `refresh-file-managers.sh` 重启正在运行的文件管理器；也可手动执行：

```bash
sudo sh /usr/lib/zipbox/refresh-file-managers.sh
```

菜单动作：打开压缩包、解压到当前文件夹、解压到同名文件夹、解压文件…、测试压缩包、
添加到压缩包…、添加到 “<名称>.7z” / “.zip”、CRC / 哈希（SHA-256 等）、
校验校验文件。这些动作在 zipbox 自己的对话框里执行，不打开主窗口。

## 配置 / Configuration

设置文件：`~/.config/zipbox/config.toml`（`XDG_CONFIG_HOME` 可改），收藏夹：
`~/.config/zipbox/favorites`。键与默认值：

| 键 | 默认 | 说明 |
|---|---|---|
| `left_folder` / `right_folder` | 空 | 上次的两个面板目录 |
| `active` | `0` | 活动面板：0 左、1 右 |
| `two_panels` | `true` | 单 / 双面板 |
| `view_mode_left` / `view_mode_right` | `3` | 0 大图标、1 小图标、2 列表、3 详细信息 |
| `sort_left` / `sort_right` | `0` | 0 名称、1 类型、2 日期、3 大小、4 不排序 |
| `sort_asc_left` / `sort_asc_right` | `true` | 升序 |
| `toolbar_archive` / `toolbar_standard` | `true` | 工具栏组 |
| `toolbar_large` / `toolbar_text` | `false` / `false` | 大按钮 / 按钮文字 |
| `show_path_bar` / `show_parent` | `true` | 地址栏 / `..` 项 |
| `timestamp_level` | `1` | 时间戳精度 0–4 |
| `timestamp_utc` | `false` | 显示 UTC 时间 |
| `auto_refresh` / `flat` / `show_hidden` | `false` | 视图选项 |
| `editor` / `work_dir` | 空 | F4 的编辑器 / 工作目录 |
| `language` | 空 | `de`、`en`、`es`、`fi`、`fr`、`it`、`ja`、`ko`、`nl`、`pl`、`pt`、`ru`、`sv`、`vi`、`zh_CN`、`zh_HK`、`zh_TW`，空 = 跟随系统 |
| `check_updates` | `true` | 启动时检查更新（每天最多一次） |
| `last_update_check` | `0` | 上次自动检查的 Unix 时间戳（秒） |
| `nested_cache_mb` | `2048` | 嵌套归档缓存上限（MiB），也可用 `ZIPBOX_NESTED_CACHE_MB` |

环境变量：

- `SEVENZIP_GUI_BINARY` —— 指定 7-Zip 可执行文件，跳过自动查找
- `ZS_LANG` —— `de` / `en` / `es` / `fi` / `fr` / `it` / `ja` / `ko` / `nl` / `pl` / `pt` / `ru` / `sv` / `vi` / `zh_CN` / `zh_HK` / `zh_TW`，覆盖设置里的语言
- `XDG_CONFIG_HOME` —— 设置目录

升级自 1.x（`7zipshell`）时，首次启动会自动读取旧的
`~/.config/7zipshell/config.toml` 与 `favorites`。

## 疑难解答 / Troubleshooting

- **找不到 7-Zip 引擎**：所有压缩包操作都走 7-Zip 命令行。`.deb` 自带
  `/usr/lib/zipbox/7zz`；源码运行时安装 `7zip`，或用 `SEVENZIP_GUI_BINARY`
  指定路径（`工具 > 选项 > 7-Zip` 里能看到当前使用的引擎与版本）。
- **提示输入密码**：加密压缩包每次操作询问一次；文件管理器菜单的动作会单独弹出
  密码窗口，避免被其他窗口挡住。
- **改了语言没生效**：`工具 > 选项 > 语言` 保存后程序会自动重启；也可以
  `ZS_LANG=zh_TW zipbox` 直接指定。
- **想恢复默认设置**：删除 `~/.config/zipbox/` 即可。
- **检查更新失败**：手动检查会把原因显示在更新窗口里；启动时的自动检查失败则静默跳过。
  检查使用内置 HTTP 客户端（支持 `HTTPS_PROXY` / `HTTP_PROXY`），同时查询 Gitee 与
  GitHub，任一可达即可。以 `.deb` 安装的副本会
  用 `pkexec` 请求管理员密码、由 `apt-get` 安装；源码或其他方式安装的副本只下载
  安装包并用默认程序打开，需要自行安装；以 snap 安装的副本会打开应用中心，
  由应用中心更新。
- **拖出的临时文件**：压缩包条目拖出时解到 `/tmp` 下的临时目录，拖放结束即删除。
- **嵌套压缩包**：内层归档解到 `~/.cache/zipbox/nested`，默认上限 2 GiB
  （`ZIPBOX_NESTED_CACHE_MB` 可改）；嵌套视图是只读的，删除/重命名/添加会被
  拒绝。清空该目录可强制重新解出。
- **CRC / 哈希**：`File ▸ CRC SHA` 对本地选中的文件计算校验值，结果在只读窗口显示；
  压缩包内条目需要先解压。命令行 `--crc` 和文件管理器右键菜单同样可用。
- **尚未接通的菜单项**（为对齐 Windows 版保留）：打开内部 `*` / `#`、比较文件、
  备用数据流目前不在菜单中显示，以免出现一批永远点不动的条目。
- **注释**：`File ▸ Comment` 与 Properties 显示归档条目的注释（只读）。

## 开发 / Development

```
crates/zs-engine/     7-Zip 引擎封装：参数拼装、列表解析、错误摘要
crates/zs-gui/        GTK4 界面（Relm4）：面板、菜单、对话框、任务
  src/app.rs          组件与全部命令
  src/help.rs         F1 帮助窗口与关于框
  src/menu.rs         菜单、动作、快捷键表
  src/dialogs.rs      各类对话框（选项、属性、查看器…）
  src/cli.rs          命令行动作
docs/                 实现依据（7-Zip 26.05 规格）、功能对照表、CI、snap 说明、隐私政策与截图
packaging/            deb / snap / 文件管理器菜单 / 图标 / AppStream 元数据
snap/                 snapcraft.yaml 与商店图标
ci/                   本地与 CI 共用的检查、GUI 冒烟脚本
tests/gui/            AT-SPI 冒烟测试与依赖说明
```

提交前跑 `bash ci/check.sh`（fmt、clippy、测试、元数据、release 构建）。
GUI 冒烟单独跑 `bash ci/gui-smoke.sh`（Xvfb + AT-SPI + 截图），基准跑
`bash ci/bench.sh`（`--all` 含 10 万条目）。依赖、流水线配置与基线数据
见 [docs/CI.md](docs/CI.md) 和 [docs/benchmarks.md](docs/benchmarks.md)。

程序崩溃时会把消息、位置和回溯追加到 `~/.cache/zipbox/crash.log`，
可用 `ZS_CRASH_LOG` 改路径。

## 反馈 / Feedback

- 问题与建议：<https://gitee.com/syukugai/zipbox/issues>（国内）或 <https://github.com/syukugai/zipbox/issues>（海外）
- 应用内：`帮助 > 发送反馈...` 会生成一份环境报告（版本/安装方式/架构/系统/桌面/7-Zip/日志路径），可一键复制后粘贴到 issue；窗口里同时提供 Gitee 与 GitHub 两个问题入口。
- 也可直接邮件联系：<mailto:syukugai@hotmail.com>

## 隐私 / Privacy

zipbox 不收集或上传用户文件、路径、使用统计或遥测数据；更新检查与反馈功能涉及的联网说明见 [docs/PRIVACY.md](docs/PRIVACY.md)。

## 许可 / License

MIT，见 [LICENSE](LICENSE)。7-Zip 由 Igor Pavlov 制作，引擎按其许可分发。
