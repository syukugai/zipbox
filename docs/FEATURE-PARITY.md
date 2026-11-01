# 功能对照：Windows 7-Zip File Manager ↔ 7zipShell（Rust/GTK4）

基线：**7-Zip 26.05（2026-10-21）**，逐项依据见
[`7ZIP-FM-SPEC.md`](7ZIP-FM-SPEC.md)。本文只记录**当前代码的真实状态**，
不含计划；计划见 SPEC 与阶段任务。

图例：✅ 一致 ｜ ◐ 可用但有差异 ｜ ❌ 未实现 ｜ ⛔ 不可实现（见 SPEC §9）

> 本文替代旧的 Qt 版验收记录。当前分支是 Rust 实现，旧记录已不适用。

---

## 0. 总览

| 区域 | 完成度 | 说明 |
|---|---|---|
| 窗口骨架 | ◐ | 双面板 + 顶栏按钮 + ☰ 菜单；没有菜单栏/工具栏/每面板状态栏 |
| 菜单体系 | ❌ | 6 个菜单都没有，命令散落在按钮和 ☰ 菜单里 |
| 快捷键 | ◐ | 只有 F2/F5/F6/F7/F8/Delete/Enter，且 F2 被占用为「刷新」 |
| 文件操作 | ◐ | 打开/解压/压缩/删除（仅归档内）/新建文件夹（仅归档内）/测试 |
| 列表体验 | ❌ | 固定 Details、固定 4 列、无排序、无视图模式、无选择命令 |
| 归档导航 | ◐ | 可进入归档、进入子目录；无 Open Inside 变体、无嵌套归档、无多卷识别 |
| 工具 | ❌ | 只有测试；无校验值 UI、无 Benchmark、无历史、无收藏、无 Options |
| 对话框 | ◐ | 解压/压缩基础字段；缺路径模式、-spe、SFX、更新模式、Options 子页 |
| 系统集成 | ◐ | .desktop + mime 关联可用；右键菜单已移除（待 P5 单份重做） |

---

## 1. 窗口与布局

| 项 | Windows 7zFM | 现在 | 状态 |
|---|---|---|---|
| 菜单栏 | File/Edit/View/Favorites/Tools/Help | 无 | ❌ |
| 工具栏（归档组） | Add/Extract/Test | 顶栏有 Extract/Compress/Test | ◐ 名称与顺序不同 |
| 工具栏（标准组） | Copy/Move/Delete/Info | Copy/Move/Info 无 | ❌ |
| 工具栏开关（两套、大按钮、文字） | 有 | 无 | ❌ |
| 地址栏 | 每面板可编辑组合框 + 历史下拉 + 路径图标 | 每面板 `Entry`，无历史 | ◐ |
| 路径栏 Enter/Esc | Enter 跳转，Esc 还原 | Enter 跳转；Esc 无处理 | ◐ |
| 双面板 | 有（F9） | 固定双面板，无 F9 | ◐ |
| 单面板模式 | 有 | 无 | ❌ |
| 面板状态栏 | 每面板 4 段 | 底部一条全局 Label | ❌ |
| 进度 | 独立进度窗口（速度/剩余/文件列表） | 底部进度条 | ◐ |
| 窗口标题带路径 | 有 | 固定 `7zipShell` | ❌ |
| 主题 | 无（跟随系统） | 手动浅/深切换 | ◐ Linux 增强 |

---

## 2. 菜单与命令

| 命令 | 快捷键 | 现在 | 状态 |
|---|---|---|---|
| Open | Enter | 双击/Enter 打开；文件非归档只提示 | ◐ |
| Open Inside / `*` / `#` | Ctrl+PgDn | 无 | ❌ |
| Open Outside | Shift+Enter | 无 | ❌ |
| View | F3 | 无 | ❌ |
| Edit | F4 | 无 | ❌ |
| Rename | F2 | 无（F2 现在是刷新） | ❌ |
| Copy To | F5 | 无（F5 现在是解压） | ❌ |
| Move To | F6 | 无（F6 现在是压缩） | ❌ |
| Delete | Del | 仅归档内条目 | ◐ |
| Delete（本地文件/目录） | Del | 无 | ❌ |
| Shift+Delete（永久删除） | Shift+Del | 无 | ❌ |
| Split / Combine | — | 无 | ❌ |
| Properties | Alt+Enter | 无 | ❌ |
| Comment | Ctrl+Z | 无 | ⛔ |
| CRC（10 算法 + `*`） | — | 仅 CLI `--crc` | ◐ |
| Diff | — | 无 | ❌ |
| Create Folder | F7 | 仅归档内（写空目录条目） | ◐ |
| Create File | Ctrl+N / Shift+F4 | 无 | ❌ |
| Link | — | 无 | ❌ |
| Alternate streams | — | 无 | ⛔ |
| Exit | Alt+F4 | 窗口关闭可用 | ✅ |
| Select All / None / Invert | Shift+Num± / Num* | 无 | ❌ |
| Select / Deselect（掩码） | Num± | 无 | ❌ |
| Select by Type | Alt+Num± | 无 | ❌ |
| 视图模式 Ctrl+1..4 | 有 | 无 | ❌ |
| 排序 Ctrl+F3..F7 | 有 | 无（列表按名称+目录优先） | ❌ |
| Flat View | 有 | 无 | ❌ |
| 2 Panels | F9 | 无 | ❌ |
| Toolbars 子菜单 | 有 | 无 | ❌ |
| 时间戳精度 / UTC | 有 | 固定 `%Y-%m-%d %H:%M` | ❌ |
| Open Root / Up / Refresh | `\` / Backspace / Ctrl+R | 顶栏按钮 Up/Home/Refresh（只作用于左面板） | ◐ |
| Folders History | Alt+F12 | 无 | ❌ |
| Auto Refresh | 有 | 无 | ❌ |
| Favorites 书签 | Alt+0..9 / Alt+Shift+0..9 | 无 | ❌ |
| Options | 有（6 页） | 无 | ❌ |
| Benchmark | 有 | 无 | ❌ |
| Delete Temporary Files | 有 | 无 | ❌ |
| Help / About | F1 | 无 | ❌ |

---

## 3. 快捷键

| 键 | Windows | 现在 | 状态 |
|---|---|---|---|
| Enter | 打开 | 打开 | ✅ |
| Shift+Enter | Open Outside | 无 | ❌ |
| Ctrl+PgDn / Ctrl+PgUp | 进入归档 / 上一级 | 无 | ❌ |
| Tab | 切换面板 | GTK 默认焦点切换（不是面板切换） | ❌ |
| F9 | 单/双面板 | 无 | ❌ |
| Alt+F1 / Alt+F2 | 聚焦左/右路径栏 | 无 | ❌ |
| Alt+Up / Alt+Left / Alt+Right | 另一面板联动 | 无 | ❌ |
| F1 | 帮助 | 无 | ❌ |
| Alt+F12 | 文件夹历史 | 无 | ❌ |
| F2 | 重命名 | **刷新** | ❌ 冲突 |
| F3 / F4 | 查看 / 编辑 | 无 | ❌ |
| F5 / F6 | 复制 / 移动 | **解压 / 压缩** | ❌ 冲突 |
| F7 | 新建文件夹 | 新建文件夹 | ✅ |
| F8 | （无） | **测试**（自定义） | ◐ 需移除 |
| Delete / Shift+Delete | 删除 / 永久删除 | 仅归档内删除 | ◐ |
| Insert / Ctrl+Insert / Shift+Insert | 切换选择 / 复制 / 粘贴 | 无 | ❌ |
| Ctrl+A / X / C / V | 全选 / 归档内剪切复制粘贴 | 无 | ❌ |
| Ctrl+N | 新建文件 | 无 | ❌ |
| Ctrl+R / Ctrl+W / Ctrl+Z | 刷新 / 关闭 / 注释 | 无 | ❌ |
| Ctrl+1..4 | 视图模式 | 无 | ❌ |
| Ctrl+F3..F7 | 排序 | 无 | ❌ |
| Num+ / Num- / Num* | 选择 / 取消 / 反选 | 无 | ❌ |
| Alt+0..9 / Alt+Shift+0..9 | 书签 | 无 | ❌ |
| Backspace | 上一级 | 无 | ❌ |
| `\` | 根目录 | 无 | ❌ |

---

## 4. 列表

| 项 | Windows | 现在 | 状态 |
|---|---|---|---|
| 视图模式 | 大图标/小图标/列表/详细 | 只有详细 | ❌ |
| 列（FS） | Name/Size/Modified/Created（其余可开） | Name/Size/Type/Modified | ◐ |
| 列（归档） | + Packed/CRC/Encrypted/Method/Block/Comment/HostOS | 无（只映射 Name/Size/Type/Modified） | ❌ |
| 列宽可调 / 列序 / 显隐 | 有，按文件夹类型记忆 | 可调宽，不记忆 | ◐ |
| 排序（点列头） | 升/降，次级键文件名，26.00 自然序 | 固定：目录优先 + 名称字典序 | ❌ |
| 目录优先 | 有 | 有 | ✅ |
| 上级项 `..` | 可配置显示 | 总是显示 | ◐ |
| 选择（Ctrl/Shift 多选） | 有 | 单选用 `SingleSelection` | ❌ |
| 替代选择模式 | 有 | 无 | ❌ |
| 扁平视图 | 有 | 无 | ❌ |
| 自动刷新 | 有 | 无（手动） | ❌ |
| 文件图标 | 系统图标 | 无图标（纯文本） | ❌ |
| 网格线 / 整行选中 | 可配置 | GTK 默认 | ❌ |

---

## 5. 归档

| 项 | Windows | 现在 | 状态 |
|---|---|---|---|
| 打开归档 | 双击 / Enter | 双击 / Enter | ✅ |
| 进入子目录 | 有 | 有 | ✅ |
| 归档内显示完整路径 | 否（逐层） | 是（扁平 + 完整路径） | ◐ 层级语义不同 |
| 嵌套归档 | 有（内存/临时文件） | 无 | ❌ |
| 多卷 | `.001` / `z01` 自动识别 | 只把 `.001` 当归档，未合并 | ◐ |
| 加密归档 | 密码框 + 记住 | 密码框 + 记住 + 批量共用 | ✅ |
| 归档内复制/移动/粘贴 | 有 | 无 | ❌ |
| 归档内重命名 | 有（`7z rn`） | 无 | ❌ |
| 归档内新建文件 | 有 | 无 | ❌ |
| 修改后写回（F4 编辑） | 有 | 无 | ❌ |
| 归档注释读取 | 有 | 无 | ❌ |

---

## 6. 对话框

| 对话框 | Windows 字段 | 现在 | 状态 |
|---|---|---|---|
| Extract | 目标(可编辑+历史)、名称、Path mode(4)、-spe、覆盖(5)、密码、NTFS security | 目标、覆盖(3)、还原完整路径、密码 | ◐ |
| Add to Archive | 路径/格式/级别/方法/字典/字长/固实块/线程/内存/分卷/参数/更新模式/路径模式/SFX/加密/删除源/Options | 名称/格式/级别/固实/密码/分卷 | ◐ |
| Compress Options | NTFS 4 项 + 时间 6 项 | 无 | ❌ |
| Options | 6 页 | 无 | ❌ |
| Copy To / Move To | 目标 + 历史 | 无 | ❌ |
| Create Folder / File | 名称 + 默认名 | 无（F7 直接建 `New Folder`，仅归档内） | ❌ |
| Select / Deselect | Mask | 无 | ❌ |
| Split / Combine | 卷大小 / 输出名 | 无 | ❌ |
| Link | 符号/硬链接 | 无 | ❌ |
| Properties | 系统属性 + 7-Zip 字段 | 无 | ❌ |
| 覆盖确认（5 选项） | 有 | 自动重命名，无询问 | ❌ |
| 进度窗口 | 速度/剩余/文件/暂停 | 底部进度条 | ◐ |

---

## 7. 工具与集成

| 项 | Windows | 现在 | 状态 |
|---|---|---|---|
| CRC SHA 菜单（10 算法） | 有 | 仅 CLI | ◐ |
| `file.sha256` 生成/校验 | 有 | 无 | ❌ |
| Benchmark | 有 | 无 | ❌ |
| 文件夹历史 | 有 | 无 | ❌ |
| 收藏夹/书签 | 有 | 无 | ❌ |
| Options | 无 | 无 | ❌ |
| 命令行动作 | `7z` 支持 | 7 个动作 | ✅ |
| MIME 关联（双击打开） | 有 | 有 | ✅ |
| 文件管理器右键 | 有 | 已移除（P5 单份重做） | ❌ |
| 拖放（拖出解压/拖入添加） | 有 | 无 | ❌ |
| 单实例 | — | 有 | ✅ |
| 中英文界面 | 有（多语言） | 中/英 | ✅ |
| 深色模式 | 无 | 有 | ✅ Linux 增强 |

---

## 8. 引擎

| 项 | 说明 |
|---|---|
| 版本 | 打包版内置 7zz 26.05；源码构建用系统 7-Zip |
| 参数构造 | `crates/zs-engine/src/args.rs`（压缩/解压/列表/测试/删除） |
| 已封装命令 | `a` / `x` / `l` / `t` / `d` |
| 尚未封装 | `rn`（重命名）、`h`（哈希）、`b`（基准）、`-t#`（解析器）、`-spe`、`-spod` |
| 输出解析 | `-slt` 解析为 `ArchiveEntry`（含 size/packed/crc/method/encrypted/times） |
| 单元测试 | `cargo test --workspace` 60 项通过，clippy 零警告 |

---

## 9. 已知缺陷（要在 P1 一起处理）

1. `build()` 里有两段完全重复的「双面板 + 状态栏 + 接线」代码，后一段覆盖前一段。
2. `Msg::SelectionChanged` 只接受单选，多选要换 `MultiSelection`。
3. `Up/Home/Refresh` 按钮硬编码作用于左面板；应作用于当前面板。
4. F2/F5/F6/F8 的语义与 7zFM 冲突，P1 必须重排。
5. `--crc` 的算法名映射在 GUI 里不可达。
