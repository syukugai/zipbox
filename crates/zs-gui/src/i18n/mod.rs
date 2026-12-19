//! Interface language support.
//!
//! The source text is English; [`t`] returns the translation for the
//! language in use.  The Simplified Chinese catalog comes from the Qt
//! translation of the original C++ version, so the wording stays
//! identical across the two implementations; the other languages keep
//! the same keys.

pub mod de;
pub mod es;
pub mod fi;
pub mod fr;
pub mod it;
pub mod ja;
pub mod ko;
pub mod nl;
pub mod pl;
pub mod pt;
pub mod ru;
pub mod sv;
pub mod vi;
pub mod zh_cn;
pub mod zh_hk;
pub mod zh_tw;

use std::sync::OnceLock;

static LANGUAGE: OnceLock<Language> = OnceLock::new();

/// The interface languages, in the order the Options dialog lists them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Language {
    En,
    ZhCn,
    ZhHk,
    ZhTw,
    Fr,
    De,
    Es,
    It,
    Ru,
    Ja,
    Ko,
    Pl,
    Pt,
    Nl,
    Fi,
    Sv,
    Vi,
}

impl Language {
    /// Every language, in menu order: English first, then the others by
    /// their displayed name.
    pub const ALL: [Language; 17] = [
        Language::En,
        Language::De,
        Language::Es,
        Language::Fr,
        Language::It,
        Language::Nl,
        Language::Pl,
        Language::Pt,
        Language::Fi,
        Language::Sv,
        Language::Vi,
        Language::Ru,
        Language::Ja,
        Language::Ko,
        Language::ZhCn,
        Language::ZhHk,
        Language::ZhTw,
    ];

    /// The code stored in the settings and understood by `ZS_LANG`.
    pub fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::ZhCn => "zh_CN",
            Language::ZhHk => "zh_HK",
            Language::ZhTw => "zh_TW",
            Language::Fr => "fr",
            Language::De => "de",
            Language::Es => "es",
            Language::It => "it",
            Language::Ru => "ru",
            Language::Ja => "ja",
            Language::Ko => "ko",
            Language::Pl => "pl",
            Language::Pt => "pt",
            Language::Nl => "nl",
            Language::Fi => "fi",
            Language::Sv => "sv",
            Language::Vi => "vi",
        }
    }

    /// The name shown in the language menu, written in that language.
    pub fn label(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::ZhCn => "简体中文",
            Language::ZhHk => "繁體中文（香港）",
            Language::ZhTw => "繁體中文（台灣）",
            Language::Fr => "Français",
            Language::De => "Deutsch",
            Language::Es => "Español",
            Language::It => "Italiano",
            Language::Ru => "Русский",
            Language::Ja => "日本語",
            Language::Ko => "한국어",
            Language::Pl => "Polski",
            Language::Pt => "Português",
            Language::Nl => "Nederlands",
            Language::Fi => "Suomi",
            Language::Sv => "Svenska",
            Language::Vi => "Tiếng Việt",
        }
    }

    /// Reads a settings value, a `ZS_LANG` value or a locale name.
    /// Case and `-` versus `_` do not matter; an unknown name means
    /// English.
    pub fn from_code(code: &str) -> Language {
        let name = code.trim().to_ascii_lowercase().replace('-', "_");
        if name.starts_with("zh") {
            if name.contains("hk") || name.contains("mo") {
                return Language::ZhHk;
            }
            if name.contains("tw") || name.contains("hant") {
                return Language::ZhTw;
            }
            return Language::ZhCn;
        }
        if name.starts_with("fr") {
            return Language::Fr;
        }
        if name.starts_with("de") {
            return Language::De;
        }
        if name.starts_with("es") {
            return Language::Es;
        }
        if name.starts_with("fi") {
            return Language::Fi;
        }
        if name.starts_with("it") {
            return Language::It;
        }
        if name.starts_with("ru") {
            return Language::Ru;
        }
        if name.starts_with("ja") {
            return Language::Ja;
        }
        if name.starts_with("ko") {
            return Language::Ko;
        }
        if name.starts_with("pl") {
            return Language::Pl;
        }
        if name.starts_with("pt") {
            return Language::Pt;
        }
        if name.starts_with("nl") {
            return Language::Nl;
        }
        if name.starts_with("sv") {
            return Language::Sv;
        }
        if name.starts_with("vi") {
            return Language::Vi;
        }
        Language::En
    }

    /// The translation of `source` in this language, if there is one.
    fn lookup(self, source: &str) -> Option<&'static str> {
        fn find(
            table: &'static [(&'static str, &'static str)],
            source: &str,
        ) -> Option<&'static str> {
            table
                .iter()
                .find(|(key, _)| *key == source)
                .map(|(_, value)| *value)
        }
        match self {
            Language::En => None,
            Language::ZhCn => find(EXTRA_ZH_CN, source).or_else(|| find(zh_cn::ZH_CN, source)),
            Language::ZhHk => find(zh_hk::ZH_HK, source),
            Language::ZhTw => find(zh_tw::ZH_TW, source),
            Language::Fr => find(fr::FR, source),
            Language::De => find(de::DE, source),
            Language::Es => find(es::ES, source),
            Language::It => find(it::IT, source),
            Language::Ru => find(ru::RU, source),
            Language::Ja => find(ja::JA, source),
            Language::Ko => find(ko::KO, source),
            Language::Pl => find(pl::PL, source),
            Language::Pt => find(pt::PT, source),
            Language::Nl => find(nl::NL, source),
            Language::Fi => find(fi::FI, source),
            Language::Sv => find(sv::SV, source),
            Language::Vi => find(vi::VI, source),
        }
    }
}

/// Translations of the strings that only exist in the GTK version.  The
/// bulk comes from the Qt catalog; these are the ones the Qt dialogs did
/// not have, kept here so both interfaces stay in step.
static EXTRA_ZH_CN: &[(&str, &str)] = &[
    ("Interface Tour", "界面导览"),
    ("Main window: two panels, path bars, menus, toolbars and status bars.", "主窗口：双面板、路径栏、菜单、工具栏和状态栏。"),
    ("Drag and drop: right-drag local files or folders to choose Copy here or Move here; Shift-drag moves them.", "拖放：右键拖拽本地文件或文件夹可选择“复制到此处”或“移动到此处”；按住 Shift 拖拽则移动。"),
    ("Archives: open and browse an archive inside a panel; extract, test or edit its entries.", "压缩包：在面板中打开并浏览压缩包，可解压、测试或编辑其中的条目。"),
    ("File operations: copying onto an existing file asks Overwrite, Rename or Cancel before writing.", "文件操作：复制到已存在的文件时会先询问覆盖、重命名或取消，然后再写入。"),
    ("Options: file manager menus, 7-Zip engine, folders, editor, settings and language; Settings clears the recent archives list.", "选项：文件管理器菜单、7-Zip 引擎、目录、编辑器、设置和语言；其中的设置可清除最近压缩包记录。"),
    ("In Nautilus (GNOME Files) and Dolphin the zipbox submenu appears when you right-click files, folders or archives; install or remove it under Tools > Options > File manager. Archives get Open archive, Extract Here, Extract to Folder, Extract files... and Test archive.", "在 Nautilus（GNOME 文件）和 Dolphin 中右键单击文件、文件夹或压缩包会出现 zipbox 子菜单；可在 工具 > 选项 > 文件管理器 安装或移除。压缩包会显示打开压缩包、解压到当前文件夹、解压到同名文件夹、解压文件... 和测试压缩包。"),
    ("Any file or folder can be packed with Add to Archive..., Add to \".7z\" or Add to \".zip\"; the quick entries name the archive after the first selected item and skip the dialog.", "任意文件或文件夹都可以用 添加到压缩包...、添加到“.7z”或添加到“.zip”压缩；快速条目会以第一个选中项命名压缩包并跳过对话框。"),
    ("For a single file the CRC SHA submenu calculates checksums, writes a SHA-256 file (file.sha256) or tests a checksum file alongside it. When a menu action hits an existing target it asks whether to overwrite, rename or skip, and lists skipped files at the end.", "对单个文件，CRC SHA 子菜单可计算校验值、写入 SHA-256 文件（file.sha256）或校验旁边的校验文件。菜单操作遇到已存在目标时会询问覆盖、重命名或跳过，并在最后列出跳过的文件。"),
    ("The first start shows a welcome window with the first steps.", "首次启动会显示包含入门步骤的欢迎窗口。"),
    ("View offers large icons, small icons, list and details (Ctrl+1 ... Ctrl+4) plus Flat View, Show Hidden Files and Auto Refresh; sort by name, type, date, size or unsorted with Ctrl+F3 ... Ctrl+F7 or the column headers. The date submenu chooses the timestamp precision and UTC, and the switch at the right end of each status bar also changes that panel's view.", "视图提供大图标、小图标、列表和详细信息（Ctrl+1 ... Ctrl+4），以及平铺视图、显示隐藏文件和自动刷新；可用 Ctrl+F3 ... Ctrl+F7 或列标题按名称、类型、日期、大小或不排序。日期子菜单选择时间戳精度和 UTC，每个状态栏右端的切换按钮也会切换该面板的视图。"),
    ("Edit > Cut, Copy and Paste (Ctrl+X/C/V, Ctrl+Insert, Shift+Insert) work between folders and archives. Cutting between archives copies first and removes the source only after the copy succeeds; split archives cannot be edited.", "编辑 > 剪切、复制和粘贴（Ctrl+X/C/V、Ctrl+Insert、Shift+Insert）可在文件夹和压缩包之间使用。压缩包之间剪切会先复制，只有复制成功后才删除源条目；分卷压缩包不可编辑。"),
    ("Extracting and compressing also use the progress window; commands issued while a job runs wait in its queue, which has Pause, Resume and Cancel.", "解压和压缩也使用进度窗口；任务运行期间发出的命令会在其队列中等待，窗口提供暂停、继续和取消。"),
    ("The title-bar button switches between the light and dark theme. Right-click a row for its context menu, or the toolbar for the toolbar switches.", "标题栏按钮在浅色和深色主题之间切换。右键单击行可打开上下文菜单，右键单击工具栏可打开工具栏开关。"),
    ("Tools > Options covers the program, file manager menus, 7-Zip engine, work folder, editor, general settings and language; Settings there also clears File > Recent Archives and the recent files shown in the Open dialog. Tools > Benchmark tests the engine, and Tools > Delete Temporary Files removes zipbox's temporary files.", "工具 > 选项包含程序、文件管理器菜单、7-Zip 引擎、工作目录、编辑器、常规设置和语言；其中的设置还会清除“文件 > 最近压缩包”及打开对话框中的最近文件。工具 > 基准测试用于测试引擎，工具 > 删除临时文件用于清理 zipbox 的临时文件。"),
    ("7z, zip, tar, rar, iso, cab, wim, gz, bz2 and xz archives open inside the panel. Any volume of a split set (.001, .z01, .rNN, .partN.rar) can be opened; a missing volume offers a dialog to pick the first volume.", "7z、zip、tar、rar、iso、cab、wim、gz、bz2 和 xz 压缩包可直接在面板中打开。分卷集（.001、.z01、.rNN、.partN.rar）可从任意卷打开；缺少卷时会弹出对话框选择第一卷。"),
    ("Nested archives open read-only and are extracted to a cache on demand (up to 2 GiB). F4 edits a file inside a writable archive and writes it back with a check and a .bak copy; split and nested archives are read-only.", "嵌套压缩包以只读方式打开，并会按需解压到缓存（上限 2 GiB）。在可写压缩包内按 F4 编辑文件后，保存时会校验并写回且保留 .bak 副本；分卷和嵌套压缩包为只读。"),
    ("File > CRC SHA computes CRC32, CRC64, XXH64, MD5, SHA1, SHA256, SHA384, SHA512, SHA3-256 or BLAKE2sp for the selected local files; archive entries must be extracted first.", "文件 > CRC SHA 会为选中的本地文件计算 CRC32、CRC64、XXH64、MD5、SHA1、SHA256、SHA384、SHA512、SHA3-256 或 BLAKE2sp；压缩包内条目需先解压。"),
    ("Tools > Options > File manager installs or removes the Nautilus and Dolphin menus for the current user or all users.", "工具 > 选项 > 文件管理器可为当前用户或所有用户安装或移除 Nautilus 和 Dolphin 菜单。"),
    ("Help > Send Feedback opens a copyable report about the program and the system, with links to the Gitee and GitHub issue pages.", "帮助 > 发送反馈会打开可复制的程序与系统信息报告，并提供 Gitee 和 GitHub 问题页面链接。"),
    ("Tools > Delete Temporary Files removes temporary files zipbox left under /tmp, such as extracted viewers, drag staging and update downloads.", "工具 > 删除临时文件会清理 zipbox 留在 /tmp 下的临时文件，例如查看器解出的文件、拖放暂存和更新下载。"),
    ("Put --password PW before an action to supply the archive password without being asked.", "在命令行动作前加上 --password PW 即可直接提供压缩包密码而不必等待询问。"),
    ("The menus only show commands that work right now: entries that need a selection, a suitable focused item or clipboard contents stay hidden until they apply.", "菜单只显示当前可执行的命令：需要选中项目、合适的焦点项或剪贴板内容的条目在条件满足前会隐藏。"),
    ("Clears File > Recent Archives and the recent files shown in the Open dialog.", "清除“文件 > 最近压缩包”记录以及打开对话框中的最近文件。"),
    ("Clear Recent Archives", "清除最近压缩包记录"),
    ("Recent archives cleared", "已清除最近压缩包记录"),
    ("Copy or Move", "复制或移动"),
    ("Copy or move the dropped items here?", "要将拖放的项目复制或移动到这里吗？"),
    ("Right-drag local files or folders onto a folder to choose Copy here or Move here.", "右键拖拽本地文件或文件夹到文件夹上，可选择“复制到此处”或“移动到此处”。"),
    ("Hold Shift while dragging local files or folders to move them instead of copying them.", "拖拽本地文件或文件夹时按住 Shift，即可移动而不是复制。"),
    ("Copying, moving or pasting onto an existing item asks whether to overwrite it, save the new item under a free name (Rename) or cancel before anything is written.", "复制、移动或粘贴时若目标已存在，会先询问是覆盖、以空闲名称保存新项目（重命名）还是取消；取消时不会写入任何内容。"),
    ("Send Feedback...", "发送反馈..."),
    ("Recent Archives", "最近压缩包"),
    ("Welcome to zipbox", "欢迎使用 zipbox"),
    ("Open an archive with File > Open... (Ctrl+O) or drag it onto the window. F5 copies and F6 moves to the other panel; Help (F1) explains the shortcuts.", "用「文件 > 打开...」(Ctrl+O) 打开压缩包，或把压缩包拖到窗口中。F5 复制、F6 移到另一面板；F1 帮助里有快捷键说明。"),
    ("Snap sandbox cannot read this path. Connect external drives with: sudo snap connect zipbox:removable-media", "Snap 沙箱无法读取此路径。请先连接外接盘权限：sudo snap connect zipbox:removable-media"),
    ("The snap sandbox only allows your home folder and connected external drives.", "Snap 沙箱只允许访问主目录，以及连接 removable-media 后的外接盘。"),
    ("Snap file manager menus need the personal-files interface. Connect it first: sudo snap connect zipbox:dot-local-share-file-managers", "Snap 版的文件管理器菜单需要 personal-files 接口。请先连接：sudo snap connect zipbox:dot-local-share-file-managers"),
    ("The menus are installed for this user. Restart the file manager to load them.", "已为当前用户安装菜单。请重新启动文件管理器以加载菜单。"),
    ("File > Open... (Ctrl+O) opens an archive with a file dialog; File > Recent Archives lists the last ten archives you opened.", "「文件 > 打开...」(Ctrl+O) 用文件选择器打开压缩包；「文件 > 最近压缩包」列出最近打开的 10 个压缩包。"),
    ("Drag files, folders or archive entries onto the other panel or a folder icon to copy or extract them there; drop them on an archive icon or an archive panel to add them to that archive.", "将文件、文件夹或压缩包内条目拖到另一面板或文件夹图标上即可复制或解压到那里；拖到压缩包图标或打开压缩包的面板上即可加入该压缩包。"),
    ("Snap and Flatpak", "Snap 与 Flatpak"),
    ("External drives in the snap need the removable-media interface: sudo snap connect zipbox:removable-media", "Snap 版的外接盘需要 removable-media 接口：sudo snap connect zipbox:removable-media"),
    ("The update check queries Gitee and GitHub and uses whichever mirror answers.", "更新检查同时查询 Gitee 与 GitHub，并使用先应答的镜像。"),
    ("Copy, move, delete, split and combine show a progress window with the current file, speed, Pause and Cancel.", "复制、移动、删除、拆分与合并会显示进度窗口，包含当前文件、速度、暂停与取消。"),
    ("Send Feedback", "发送反馈"),
    ("Report a problem or suggest an improvement.", "报告问题或提出改进建议。"),
    ("Include this information when reporting an issue:", "反馈问题时请附上以下信息："),
    ("Copy Report", "复制报告"),
    ("Open Issue Page", "打开问题页面"),
    ("The report was copied to the clipboard.", "报告已复制到剪贴板。"),

    ("Ready", "就绪"),
    ("Up", "上级"),
    ("Home", "主目录"),
    ("Refresh", "刷新"),
    ("Compress", "压缩"),
    ("Add to Archive...", "添加到压缩包..."),
    ("Extract...", "解压..."),
    ("Test Archive", "测试压缩包"),
    ("Select something to test", "请先选择要测试的压缩包"),
    ("The archive was tested", "压缩包测试完成"),
    ("Add to .7z", "添加到 .7z"),
    ("Add to .zip", "添加到 .zip"),
    (r#"Add to "%1.7z""#, "添加到“%1.7z”"),
    (r#"Add to "%1.zip""#, "添加到“%1.zip”"),
    ("Extract Here", "解压到当前文件夹"),
    ("Extract to Folder", "解压到同名文件夹"),
    (r#"Extract to "%1/""#, "解压到“%1/”"),
    ("Extract files...", "解压文件..."),
    ("Delete", "删除"),
    ("Test", "测试"),
    ("Theme", "主题"),
    ("Open...", "打开..."),
    ("Open", "打开"),
    ("Open archive", "打开压缩包"),
    ("Name", "名称"),
    ("Size", "大小"),
    ("Type", "类型"),
    ("Modified", "修改时间"),
    ("all", "全部"),
    ("Folder", "文件夹"),
    ("Link", "链接"),
    ("File", "文件"),
    ("%1 file", "%1 文件"),
    ("%1 item(s)", "%1 个项目"),
    ("Enter the password", "请输入密码"),
    ("Enter the password for %1", "请输入 %1 的密码"),
    (
        "Enter the password to extract to %1",
        "请输入密码以解压到 %1",
    ),
    ("7-Zip engine not found", "未找到 7-Zip 引擎"),
    ("Reading the archive...", "正在读取压缩包..."),
    ("Compressing...", "正在压缩..."),
    ("Deleting...", "正在删除..."),
    ("Creating a folder...", "正在创建文件夹..."),
    ("Testing the archive...", "正在测试压缩包..."),
    ("Open an archive first", "请先打开压缩包"),
    ("Close the archive first", "请先关闭压缩包"),
    ("Select something to compress", "请先选择要压缩的内容"),
    ("No such folder", "找不到该文件夹"),
    (
        "Double click a folder or an archive",
        "双击文件夹或压缩包打开",
    ),
    (
        "Only entries inside an archive can be deleted",
        "只能删除压缩包内的条目",
    ),
    ("Cannot create a temporary folder", "无法创建临时文件夹"),
    ("Cannot add archive entries to an archive", "无法将压缩包条目添加到压缩包中"),
    ("Use Extract to unpack %1", "用“提取”来解出 %1"),
    ("Opened %1", "已打开 %1"),
    ("Extracted %1 item(s) to %2", "已提取 %1 个项目到 %2"),
    ("Wrote %1", "已写入 %1"),
    ("Extracted ", "已提取 "),
    ("Extract to:", "解压到:"),
    ("Browse...", "浏览..."),
    ("If the file exists:", "如果文件已存在:"),
    ("Overwrite", "覆盖"),
    ("Skip", "跳过"),
    ("Checking the target folder...", "正在检查目标文件夹..."),
    ("Files not extracted", "未解压的文件"),
    (
        "These files were not extracted because they already exist in the target folder:",
        "以下文件因目标文件夹中已存在而未被解压：",
    ),
    (
        "Warn when files are skipped because they already exist",
        "文件因已存在而被跳过时提示",
    ),
    (
        "After extraction, list the files that were skipped because the target folder already has them.",
        "解压完成后，列出因目标文件夹中已有同名文件而跳过的文件。",
    ),
    ("Auto rename", "自动重命名"),
    ("Auto rename existing", "自动重命名现有的"),
    ("Path mode:", "路径模式:"),
    ("Restore full paths", "还原完整路径"),
    ("Password:", "密码:"),
    ("Extract", "解压"),
    ("Archive name:", "归档名:"),
    ("Format:", "格式:"),
    ("Level:", "级别:"),
    ("Solid archive", "固实归档"),
    ("Split to volumes:", "分卷到卷:"),
    ("Compress", "压缩"),
    ("Remember this password", "记住此密码"),
    ("New Folder", "新建文件夹"),
    ("Menu", "菜单"),
    // P1: menu bar, toolbars, per-panel status bar, Favorites.
    ("Add", "添加"),
    ("Move", "移动"),
    ("Info", "信息"),
    ("Path", "路径"),
    ("Help", "帮助"),
    ("Tools", "工具"),
    ("Date", "日期"),
    ("Exit", "退出"),
    ("Contents", "帮助内容"),
    ("Contents...", "目录..."),
    ("Comment...", "注释..."),
    ("Select...", "选择..."),
    ("Deselect...", "取消选择..."),
    ("Split file...", "拆分文件..."),
    ("Combine files...", "合并文件..."),
    ("Alternate streams", "备用数据流"),
    ("Open Inside *", "在内部打开 *"),
    ("Open Inside #", "在内部打开 #"),
    ("Open Root Folder", "打开根文件夹"),
    ("Path Bar", "路径栏"),
    ("Toolbars", "工具栏"),
    ("Archive Toolbar", "归档工具栏"),
    ("Standard Toolbar", "标准工具栏"),
    ("Large Buttons", "大按钮"),
    ("Show Buttons Text", "显示按钮文字"),
    ("2 Panels", "双面板"),
    ("Single panel", "单面板"),
    ("Two panels", "双面板"),
    ("Delete Temporary Files...", "删除临时文件..."),
    ("Bookmark", "书签"),
    ("Add folder to Favorites as", "将当前文件夹添加到收藏夹"),
    ("Bookmark %1 is empty", "书签 %1 为空"),
    ("Bookmark %1: %2", "书签 %1：%2"),
    ("Already inside an archive", "已经在压缩包内部"),
    ("Select something to extract", "请先选择要提取的内容"),
    ("%1 is not implemented yet", "%1 尚未实现"),
    ("%1 / %2 object(s) selected", "已选择 %1 / %2 个对象"),
    ("%1: %2", "%1：%2"),
    (
        "A 7-Zip File Manager for Linux, built with GTK4 and Rust.\nCompression is done by the official 7-Zip command line tool.",
        "面向 Linux 的 7-Zip 文件管理器，使用 GTK4 与 Rust 构建。\n压缩由官方 7-Zip 命令行工具完成。",
    ),
    ("Enter  Open", "Enter  打开"),
    ("Backspace  Up one level", "Backspace  上一级"),
    ("Tab  Switch panel", "Tab  切换面板"),
    ("F9  One or two panels", "F9  单/双面板"),
    ("Alt+F1 / Alt+F2  Focus the path bar", "Alt+F1 / Alt+F2  聚焦路径栏"),
    ("Ctrl+R  Refresh", "Ctrl+R  刷新"),
    ("F7  Create folder", "F7  新建文件夹"),
    ("Delete  Delete (inside an archive)", "Delete  删除（压缩包内）"),
    ("Ctrl+A  Select all", "Ctrl+A  全选"),
    // P2: rename, copy/move, properties, view, edit, split/combine, link.
    ("No", "否"),
    ("Read-only", "只读"),
    ("Created", "创建时间"),
    ("New File", "新建文件"),
    ("Link to:", "链接目标:"),
    ("Target folder:", "目标文件夹:"),
    ("Combine to:", "合并为:"),
    ("Split %1 to volumes of:", "把 %1 分卷，每卷大小:"),
    ("Renamed %1 to %2", "已将 %1 重命名为 %2"),
    ("Copied %1 item(s) to %2", "已复制 %1 个项目到 %2"),
    ("Moved %1 item(s) to %2", "已移动 %1 个项目到 %2"),
    ("Deleted %1 item(s)", "已删除 %1 个项目"),
    ("Split %1 into %2 volume(s)", "已将 %1 拆分为 %2 个卷"),
    ("Combined %1 volume(s) into %2", "已将 %1 个卷合并为 %2"),
    ("Copying...", "正在复制..."),
    ("Moving...", "正在移动..."),
    ("Renaming...", "正在重命名..."),
    ("Splitting...", "正在拆分..."),
    ("Combining...", "正在合并..."),
    ("Creating a file...", "正在创建文件..."),
    ("Creating a link...", "正在创建链接..."),
    ("Opening...", "正在打开..."),
    ("Opened in the default application", "已在默认应用程序中打开"),
    ("Select something to copy", "请先选择要复制的内容"),
    ("Select something to delete", "请先选择要删除的内容"),
    (
        "the file is larger than the preview; only the first part is shown",
        "文件较大，仅显示开头部分",
    ),
    // P3: sorting, selection, flat view, auto refresh, timestamps.
    ("Mask:", "掩码:"),
    ("UTC", "UTC"),
    // P3 tail: the Options dialog.
    ("System", "系统"),
    ("Settings", "设置"),
    ("Opened in the editor", "已在编辑器中打开"),
    (
        "Archive files are opened with zipbox when it is the default program for them.",
        "当 zipbox 是压缩包的默认程序时，双击即可打开。",
    ),
    (
        "Set the default program in the file manager, or with xdg-mime.",
        "可在文件管理器或用 xdg-mime 设置默认程序。",
    ),
    (
        "The file manager context menus (Extract Here, Add to archive, ...) are installed with the package and work without opening the main window.",
        "文件管理器右键菜单（解压到当前文件夹、添加到压缩包等）随程序安装，无需打开主窗口。",
    ),
    (
        "Work folder: 7-Zip keeps the temporary files of an update here.",
        "工作目录：7-Zip 更新压缩包时在此存放临时文件。",
    ),
    (
        "Editor:  the program F4 opens a file with. Empty = the default application.",
        "编辑器：F4 用该程序打开文件。留空则用系统默认程序。",
    ),
    ("Show \"..\" in the lists", "在列表中显示“..”"),
    ("Apply", "应用"),
    ("Version", "版本"),
    ("Program", "程序"),
    ("Program file", "程序文件"),
    ("unknown", "未知"),
    (
        "All archive operations of the program run through this engine.",
        "程序的所有压缩包操作都通过该引擎完成。",
    ),
    (
        "Empty = the system temporary folder.",
        "留空则使用系统临时文件夹。",
    ),
    (
        "Auto Refresh reloads a folder when it changes on disk.",
        "自动刷新会在文件夹内容变化时重新载入列表。",
    ),
    ("Settings applied", "设置已应用"),
    (
        "Language (takes effect after OK or Apply; the program restarts):",
        "界面语言（按“确定”或“应用”后生效，程序将重启）：",
    ),
    (
        "The language changes when the program restarts",
        "语言将在程序重启后生效",
    ),
    ("The flat view stops at %1 rows", "平面视图最多显示 %1 行"),
    ("Show Hidden Files", "显示隐藏文件"),
    // P4: the Extract / Compress dialogs and the progress window.
    ("Working...", "正在处理..."),
    ("Cancelling...", "正在取消..."),
    ("Confirm file replace", "确认替换文件"),
    ("Compress options", "压缩选项"),
    ("Create a new folder:", "新建文件夹:"),
    ("Full pathnames", "完整路径名"),
    ("No pathnames", "不带路径名"),
    ("Absolute pathnames", "绝对路径名"),
    ("Relative pathnames", "相对路径名"),
    ("Ask before overwrite", "覆盖前询问"),
    ("Overwrite without prompt", "直接覆盖"),
    ("Auto rename existing files", "自动重命名现有文件"),
    ("Overwrite all", "全部覆盖"),
    ("Skip all", "全部跳过"),
    ("Auto rename all", "全部自动重命名"),
    (
        "Use the same answer for the remaining files",
        "其余文件使用相同处理",
    ),
    (
        "Ask before overwrite reads the archive first and asks about every file that already exists in the target folder; each one can be overwritten, renamed or skipped, and the check box spreads the same answer over the files that are left.  The files such an answer left alone are reported once the whole extraction has finished; Tools > Options > Settings can turn that report off.",
        "“覆盖前询问”会先读取压缩包，对目标文件夹中每个已存在的文件逐一询问；可分别选择覆盖、自动重命名或跳过，勾选复选框可将同一选择应用到其余文件。因选择而未被解压的文件会在整个解压结束后列出；可在“工具 > 选项 > 设置”中关闭该提示。",
    ),
    (
        "%1 file(s) already exist in the target folder",
        "目标文件夹中已存在 %1 个同名文件",
    ),
    ("Compression method:", "压缩方法:"),
    ("Number of CPU threads:", "CPU 线程数:"),
    ("0 lets the engine decide", "0 表示由引擎决定"),
    ("Update mode:", "更新模式:"),
    ("Add and replace files", "添加并替换文件"),
    ("Update and add files", "更新并添加文件"),
    ("Freshen existing files", "仅更新现有文件"),
    ("Synchronize files", "同步文件"),
    ("Delete files after compression", "压缩后删除源文件"),
    ("Encrypt file names", "加密文件名"),
    ("Parameters:", "参数:"),
    ("Store creation time", "存储创建时间"),
    ("Store access time", "存储访问时间"),
    ("Do not store modification time", "不存储修改时间"),
    (
        "Set archive time to the latest file time",
        "将压缩包时间设为最新文件时间",
    ),
    ("Store symbolic links", "存储符号链接"),
    ("%1 elapsed", "已用 %1"),
    ("%1 elapsed, about %2 left", "已用 %1，预计剩余 %2"),
    // P5: the extraction window of the menus and its password box.
    ("zipbox failed", "zipbox 出错"),
    ("Done", "完成"),
    ("Extracting", "正在解压"),
    ("Elapsed time:", "已用时间："),
    ("Remaining time:", "剩余时间："),
    ("Errors:", "发生错误："),
    ("Total size:", "总大小："),
    ("Speed:", "速度："),
    ("Processed:", "已处理："),
    ("Ratio:", "压缩率："),
    ("Background (B)", "后台(B)"),
    ("Pause (P)", "暂停(P)"),
    ("Resume (P)", "继续(P)"),
    ("Close (C)", "关闭(C)"),
    ("Enter password:", "输入密码:"),
    ("Show password (S)", "显示密码(S)"),
    ("The extraction finished with errors", "解压完成，但存在错误（见记录）"),
    // What the 7-Zip engine says when the password is wrong; the record
    // of the window reads like the one of the Windows program.
    (
        "Cannot open encrypted archive. Wrong password?",
        "无法打开加密压缩包。密码错误？",
    ),
    ("Headers Error", "头部错误"),
    (
        "Data Error in encrypted file. Wrong password?",
        "加密文件数据错误。密码错误？",
    ),
    ("Wrong password?", "密码错误？"),
    ("password required", "需要密码"),

    // ---- Help window (F1) -------------------------------------------
    ("Help", "帮助"),
    ("Contents", "帮助内容"),
    ("Quick Start", "快速上手"),
    ("Shortcuts", "快捷键"),
    ("Command Line", "命令行"),
    ("Troubleshooting", "疑难解答"),
    ("Close", "关闭"),
    ("unknown", "未知"),
    ("F1 opens this window, Esc closes it.", "按 F1 打开本窗口，按 Esc 关闭。"),
    (
        "zipbox is a two-panel file manager modelled on the 7-Zip File Manager of Windows. The panel with the keyboard focus is the active one, and every command works on it.",
        "zipbox 是仿照 Windows 版 7-Zip 文件管理器做的双面板文件管理器。有键盘焦点的面板是活动面板，所有命令都作用于它。",
    ),
    ("Getting around", "基本操作"),
    (
        "Enter or a double click opens the item under the cursor: a folder, an archive or a file.",
        "回车或双击打开光标所在项：文件夹、压缩包或文件。",
    ),
    (
        "An archive opens inside the panel and its contents replace the folder listing; Backspace or Ctrl+PgUp goes back out.",
        "压缩包在面板内打开，其内容取代文件夹列表；退格或 Ctrl+PgUp 退出压缩包。",
    ),
    (
        "The two arrows left of the path bar walk through the history of that panel; the button on its right lists the mounted drives.",
        "地址栏左侧的两个箭头在该面板的历史中前进后退；右侧的按钮列出已挂载的驱动器。",
    ),
    (
        "Type a path and press Enter to go there. Ctrl+L puts the cursor into the active path bar, Alt+F1 and Alt+F2 into the left and the right one.",
        "输入路径后按回车即可前往。Ctrl+L 把光标放进活动面板的地址栏，Alt+F1 与 Alt+F2 分别放进左、右面板的地址栏。",
    ),
    ("Two panels", "双面板"),
    (
        "F9 shows one panel or two. With two panels a command still runs on the active one only.",
        "F9 在单面板与双面板之间切换。双面板时命令仍只作用于活动面板。",
    ),
    (
        "Alt+Up shows the folder of the active panel in the other one; Alt+Left and Alt+Right open the item under the cursor there, a folder or an archive.",
        "Alt+Up 让另一个面板显示本面板的文件夹；Alt+Left 与 Alt+Right 在另一个面板中打开光标所在项（文件夹或压缩包）。",
    ),
    ("Tab moves the focus to the other panel.", "Tab 把焦点移到另一个面板。"),
    ("Favorites", "收藏夹"),
    (
        "Alt+0 ... Alt+9 opens a Favorites slot, Alt+Shift+0 ... Alt+Shift+9 stores the current folder in one.",
        "Alt+0 … Alt+9 打开收藏夹里的一个位置，Alt+Shift+0 … Alt+Shift+9 把当前文件夹存进其中一个。",
    ),
    ("The menu bar and the toolbars", "菜单栏与工具栏"),
    (
        "The menus carry the access keys of Windows: Alt+F opens File, Alt+E Edit, Alt+V View, Alt+A Favorites, Alt+T Tools and Alt+H Help.",
        "菜单沿用 Windows 的访问键：Alt+F 打开“文件”，Alt+E 打开“编辑”，Alt+V 打开“查看”，Alt+A 打开“收藏夹”，Alt+T 打开“工具”，Alt+H 打开“帮助”。",
    ),
    (
        "The toolbar has Add, Extract and Test as well as Copy, Move, Delete and Info; View > Toolbars decides which buttons appear.",
        "工具栏上有添加、提取、测试，以及复制、移动、删除、信息；“查看 > 工具栏”决定显示哪些按钮。",
    ),
    (
        "A right click on the toolbar opens the switches of View > Toolbars at the pointer.",
        "在工具栏上点右键，会在指针处打开“查看 > 工具栏”的开关。",
    ),
    (
        "The right end of each status bar switches that panel between large icons, small icons, a list and details.",
        "每个面板状态栏的右端可在“大图标 / 小图标 / 列表 / 详细信息”之间切换该面板的视图。",
    ),
    ("Extracting archives", "解压压缩包"),
    (
        "Extract Here writes into the folder the archive sits in, Extract to Folder into a folder named after the archive, and Extract files... asks for the target, the overwrite mode, the path mode, a mask and the password.",
        "“解压到当前文件夹”解到压缩包所在目录，“解压到同名文件夹”解到以压缩包命名的文件夹，“解压文件...”则询问目标目录、覆盖方式、路径模式、掩码与密码。",
    ),
    (
        "The overwrite modes are: overwrite the files on disk, skip them, rename the extracted files, or rename the files already there.",
        "覆盖方式有四种：覆盖磁盘上的文件、跳过、自动重命名解出的文件、自动重命名已有的文件。",
    ),
    ("Creating", "压缩"),
    (
        "Add to Archive... compresses the selection: name and format, level, method, dictionary, word size, threads, solid block, volumes, update mode, path mode, delete the sources, AES-256 with encrypted file names, and extra parameters.",
        "“添加到压缩包...”压缩所选内容：归档名与格式、压缩等级、方法、字典、字长、线程、固实块、分卷、更新模式、路径模式、压缩后删除源文件、AES-256 加密及加密文件名、附加参数。",
    ),
    (
        "Add to .7z and Add to .zip skip the dialog and name the archive after the first item.",
        "“添加到 .7z / .zip”不弹对话框，以第一项命名压缩包。",
    ),
    (
        "Files copied or dragged onto a panel that shows an archive are added to it.",
        "复制或拖到“显示压缩包的面板”上的文件会加入该压缩包。",
    ),
    ("Changing an archive", "编辑压缩包"),
    (
        "Delete moves files to the trash; Shift+Delete, or Shift with the toolbar Delete button, removes them from the disk after a confirmation.  Inside an archive, Delete asks for confirmation and removes the entry, Rename (F2) renames one, Create Folder (F7) adds a folder. The engine writes the change into archives of a writable format such as 7z, zip, tar and wim.",
        "删除会把文件移到回收站；按 Shift+Delete，或按住 Shift 点击工具栏的“删除”按钮，会在确认后从磁盘彻底删除。  在压缩包内，删除会先确认再移除条目，F2 重命名其中一项，F7 新建文件夹。引擎会把更改写入 7z、zip、tar、wim 等可写格式的压缩包。",
    ),
    (
        "With --menu, a target file that already exists is listed in a dialog first; every file can be overwritten, renamed or skipped, and the files an answer left alone are listed when the run is over.",
        "使用 --menu 时，已存在的目标文件会先在对话框中列出；每个文件都可以覆盖、重命名或跳过，被跳过的文件会在运行结束后列出。",
    ),
    ("Testing, hashes, volumes", "测试、校验与分卷"),
    (
        "Test Archive runs the engine's test over every selected archive. Split file... cuts a file into .001, .002, ... volumes and Combine files... joins them back, naming the volume it misses.",
        "“测试压缩包”对所选压缩包运行引擎自检；“分割文件...”把文件切成 .001、.002 … 分卷，“合并文件...”再把它们拼回去，并指出缺少哪一卷。",
    ),
    (
        "Link... creates a symbolic or hard link next to the selected file.",
        "“链接...”在所选项旁边创建符号链接或硬链接。",
    ),
    (
        "The keys of the file lists work on the active panel; the menus show their key on the right.",
        "文件列表的按键作用于活动面板；菜单在右侧显示各自的快捷键。",
    ),
    ("Panels and navigation", "面板与导航"),
    ("Files and folders", "文件与文件夹"),
    ("Selection", "选择"),
    ("Views and sorting", "视图与排序"),
    ("Window", "窗口"),
    ("Open the item under the cursor", "打开光标所在项"),
    ("Open the folder inside the archive", "打开压缩包内的文件夹"),
    ("One level up; leave the archive", "上一级；退出压缩包"),
    ("Focus the other panel", "焦点移到另一个面板"),
    ("One panel / two panels", "单面板 / 双面板"),
    ("Type into the active path bar", "输入到活动面板的地址栏"),
    ("Type into the left / right path bar", "输入到左 / 右面板的地址栏"),
    ("Show this folder in the other panel", "在另一个面板显示此文件夹"),
    ("Open the cursor item in the other panel", "在另一个面板打开光标项"),
    ("Go to a Favorites slot", "前往收藏夹位置"),
    ("Store the folder in a slot", "把文件夹存入收藏夹"),
    ("Edit; Shift+F4 creates a file", "编辑；Shift+F4 新建文件"),
    ("Delete; in an archive, remove the entry", "删除；压缩包内为移除条目"),
    ("Select by mask", "按掩码选择"),
    ("Deselect by mask", "按掩码取消选择"),
    ("Select all / deselect all", "全选 / 全不选"),
    ("Select / deselect by type", "按类型选择 / 取消选择"),
    ("Large icons, small icons, list, details", "大图标、小图标、列表、详细信息"),
    ("This help window", "本帮助窗口"),
    ("Open the File, Edit, View, Favorites, Tools, Help menu", "打开 文件 / 编辑 / 查看 / 收藏夹 / 工具 / 帮助 菜单"),
    ("Close the window", "关闭窗口"),
    (
        "The program is a file manager first; the actions below let the file manager menus and scripts work without a window. They report on the terminal and set the exit code.",
        "程序首先是文件管理器；下面的动作让文件管理器菜单和脚本无需窗口即可工作，结果输出到终端并作为退出码。",
    ),
    ("Syntax", "语法"),
    ("Actions", "动作"),
    ("extract into the folder the archive sits in", "解压到压缩包所在的目录"),
    ("extract each archive into a folder of its own", "把每个压缩包解到各自的文件夹"),
    ("extract with the dialog", "用对话框解压"),
    ("test the archives", "测试压缩包"),
    ("open \"Add to Archive\" over PATHS", "对 PATHS 打开“添加到压缩包”对话框"),
    ("compress into PATHS[0].7z or .zip", "压缩为 PATHS[0].7z 或 .zip"),
    ("show PATH in the window", "在窗口中显示 PATH"),
    ("print the checksums", "输出校验值"),
    ("write <file>.<method> next to each file", "在每个文件旁写入 <文件>.<方法>"),
    ("verify the .sha256/.md5 files in PATHS", "校验 PATHS 中的 .sha256/.md5 文件"),
    ("the dialogs of a file manager menu", "文件管理器菜单所用的对话框"),
    ("this list", "本列表"),
    ("print the version", "输出版本号"),
    ("Hash methods", "校验方法"),
    ("Example", "示例"),
    ("Environment", "环境变量"),
    (
        "SEVENZIP_GUI_BINARY overrides the engine the search finds.",
        "SEVENZIP_GUI_BINARY 覆盖引擎查找的结果。",
    ),
    (
        "ZS_LANG (de, en, es, fi, fr, it, ja, ko, nl, pl, pt, ru, sv, vi, zh_CN, zh_HK, zh_TW) overrides the language of the settings.",
        "ZS_LANG（de、en、es、fi、fr、it、ja、ko、nl、pl、pt、ru、sv、vi、zh_CN、zh_HK、zh_TW）覆盖设置里的界面语言。",
    ),
    (
        "XDG_CONFIG_HOME moves the settings away from ~/.config.",
        "XDG_CONFIG_HOME 让设置不再位于 ~/.config。",
    ),
    ("The 7-Zip engine was not found", "找不到 7-Zip 引擎"),
    (
        "Every archive operation runs through the 7-Zip command line tool. The .deb carries its own copy in /usr/lib/zipbox/7zz; otherwise install it (sudo apt install 7zip) or set the path under Tools > Options > 7-Zip.",
        "所有压缩包操作都通过 7-Zip 命令行工具完成。.deb 在 /usr/lib/zipbox/7zz 自带一份；否则请安装（sudo apt install 7zip），或在“工具 > 选项 > 7-Zip”中指定路径。",
    ),
    ("A password is asked", "提示输入密码"),
    (
        "Encrypted archives ask once per command. The actions of the file manager menus open their own password window, because a dialog behind other windows is easy to miss.",
        "加密压缩包每次操作询问一次密码。文件管理器右键菜单的动作会单独弹出密码窗口，避免对话框被其他窗口挡住而错过。",
    ),
    ("Where the settings live", "设置文件的位置"),
    (
        "The settings are ~/.config/zipbox/config.toml (folders, view modes, sort order, toolbars, editor, language) and ~/.config/zipbox/favorites. Deleting them restores the defaults.",
        "设置位于 ~/.config/zipbox/config.toml（文件夹、视图、排序、工具栏、编辑器、语言）以及 ~/.config/zipbox/favorites；删除后恢复默认值。",
    ),
    ("Temporary files", "临时文件"),
    (
        "Entries dragged out of an archive are unpacked into a temporary folder under /tmp and removed when the drag ends.",
        "从压缩包拖出的条目会先解到 /tmp 下的临时文件夹，拖放结束后删除。",
    ),
    ("The language", "界面语言"),
    (
        "Tools > Options > Language switches the interface language: Simplified Chinese, Traditional Chinese (Hong Kong and Taiwan), Dutch, English, Finnish, French, German, Italian, Japanese, Korean, Polish, Portuguese, Russian, Spanish, Swedish and Vietnamese; the program restarts itself to apply the change.",
        "“工具 > 选项 > 语言”用于切换界面语言：简体中文、繁体中文（香港与台湾）、荷兰语、英语、芬兰语、法语、德语、意大利语、日语、韩语、波兰语、葡萄牙语、俄语、西班牙语、瑞典语和越南语；程序会自动重启以让更改生效。",
    ),
    (
        "A 7-Zip File Manager for Linux, built with GTK4 and Rust.",
        "用 GTK4 与 Rust 编写的 Linux 版 7-Zip 文件管理器。",
    ),
    (
        "Compression is done by the official 7-Zip command line tool.",
        "压缩由官方 7-Zip 命令行工具完成。",
    ),
    ("7-Zip engine", "7-Zip 引擎"),
    ("7-Zip is created by Igor Pavlov.", "7-Zip 由 Igor Pavlov 制作。"),
    ("Licensed under the MIT license.", "以 MIT 许可发布。"),
    ("Contact:", "联系方式："),
    // Online update
    ("Check for Updates...", "检查更新..."),
    ("Check for Updates", "检查更新"),
    ("Check for updates at start-up", "启动时检查更新"),
    (
        "At most once a day, zipbox asks the project page for a newer release. Nothing is downloaded or installed without your consent.",
        "每天最多一次，zipbox 会向项目主页查询是否有新版本。未经你同意不会下载或安装任何内容。",
    ),
    ("Updates", "更新"),
    (
        "Help > Check for Updates... reads the newest release from the project page on Gitee. When it is newer, the window shows its release notes and can download the package. A copy installed from the .deb asks for the administrator password and installs it; a copy installed in any other way only downloads the package and opens it; a copy installed as a snap opens the App Center instead, because a snap cannot install packages. Check Again asks the server again without closing the window. The start-up check is turned on in Tools > Options > Settings and runs at most once a day.",
        "“帮助 > 检查更新...”会从 Gitee 项目主页读取最新发行版。若有新版本，窗口会显示发行说明并可下载安装包：以 .deb 安装的副本会请求管理员密码并安装，其他方式安装的副本只下载并打开安装包，以 snap 安装的副本则打开应用中心（snap 不能安装软件包）。“重新检查”会在不关闭窗口的情况下再问一次服务器。启动时的检查可在“工具 > 选项 > 设置”中关闭，每天最多运行一次。",
    ),
    ("Checking for updates...", "正在检查更新..."),
    ("Check Again", "重新检查"),
    ("There is nothing to install.", "没有需要安装的内容。"),
    (
        "The package is downloaded and installed after the administrator password is asked.",
        "下载后会请求管理员密码，然后安装。",
    ),
    (
        "The package is only downloaded; install it with your package manager.",
        "只会下载安装包，请用包管理器安装。",
    ),
    (
        "This release has no package for this system. Use the Release Page.",
        "此发行版没有适用于本系统的安装包，请使用发行页面。",
    ),
    ("Restart to use the new version.", "重启后即可使用新版本。"),
    ("Reading the release notes...", "正在读取发行说明…"),
    ("Try again, or open the Release Page.", "请重试，或打开发行页面。"),
    ("Open App Center", "打开应用中心"),
    (
        "This copy is a snap; the App Center installs the new version.",
        "此副本来自应用中心（snap），新版本由应用中心安装。",
    ),
    (
        "A snap cannot start other programs; opened in the default application instead.",
        "snap 无法启动其他程序，已改用默认应用打开。",
    ),
    ("The update server answered with %1", "更新服务器返回了 %1"),
    ("Release notes for zipbox %1", "zipbox %1 的发行说明"),
    ("This release has no notes.", "此发行版没有发行说明。"),
    (
        "The newest release could not be read from the project page.",
        "无法从项目主页读取最新发行版。",
    ),
    ("Could not check for updates: %1", "无法检查更新：%1"),
    ("The update server sent an unexpected answer", "更新服务器返回了无法识别的答复"),
    ("Could not reach the update server", "无法连接更新服务器"),
    ("Could not reach the update server (%1)", "无法连接更新服务器（%1）"),
    ("The download failed: %1", "下载失败：%1"),
    ("The downloaded file is not a zipbox package", "下载的文件不是 zipbox 安装包"),
    ("apt-get ended with status %1", "apt-get 以状态 %1 结束"),
    ("zipbox %1 is available. You have %2.", "有新版本 zipbox %1，当前为 %2。"),
    ("You have the newest version (%1).", "已是最新版本（%1）。"),
    ("Installed version: %1", "已安装版本：%1"),
    ("Release notes", "发行说明"),
    ("Download and Install", "下载并安装"),
    ("Download Package", "下载安装包"),
    ("Open Package", "打开安装包"),
    ("Restart Now", "立即重启"),
    ("Release Page", "发行页面"),
    ("Downloading the update...", "正在下载更新..."),
    (
        "zipbox %1 is installed. Restart it to use the new version.",
        "zipbox %1 已安装。重启后即可使用新版本。",
    ),
    (
        "The update was downloaded to %1. Install it with your package manager.",
        "更新已下载到 %1。请用包管理器安装。",
    ),
    ("The update failed: %1", "更新失败：%1"),
    ("Nested archives are read-only", "嵌套压缩包为只读"),
    ("Select the files to hash first.", "请先选择要计算校验值的文件。"),
    ("CRC of archive entries is not supported yet.\nExtract the file first.", "暂不支持计算压缩包内条目的 CRC。\n请先解压该文件。"),
    ("Cut", "剪切"),
    ("Paste", "粘贴"),
    ("Copied %1 item(s) to the clipboard.", "已复制 %1 个项目到剪贴板。"),
    ("Cut %1 item(s) to the clipboard.", "已剪切 %1 个项目到剪贴板。"),
    ("Cut is only supported between folders.", "仅支持在文件夹之间剪切。"),
    ("Copying...", "正在复制..."),
    ("Moving...", "正在移动..."),
    ("Pause", "暂停"),
    ("Resume", "继续"),
    ("Paused", "已暂停"),
    ("Running", "正在运行"),
    ("Comment", "注释"),
    ("No comment", "没有注释"),
    ("Editing...", "正在编辑..."),
    ("Updating archive...", "正在更新压缩包..."),
    ("Archive updated", "压缩包已更新"),
    ("Could not read the answer: %1", "无法读取服务器响应：%1"),
    ("The release has no checksum for this package", "该发行版没有此安装包的校验值"),
    ("The downloaded file does not match its checksum", "下载的文件与其校验值不一致"),
    ("The release's checksum file is not signed", "该发行版的校验值文件没有签名"),
    ("The checksum file signature is invalid", "校验值文件的签名无效"),
    ("This copy is a Flatpak; update it in your software center.", "这是 Flatpak 版本，请在软件中心更新。"),
    ("This is an AppImage; the package is only downloaded. Replace the running file yourself.", "这是 AppImage，只会下载安装包；请自行替换正在运行的文件。"),
    ("%1 task(s) waiting", "%1 个任务等待中"),
    ("Cannot add files and archive entries at once", "不能同时添加文件和压缩包内条目"),
    ("Cannot edit a split archive", "不能编辑分卷压缩包"),
    ("Cancelling; %1 task(s) dropped", "正在取消；已丢弃 %1 个等待任务"),
    ("Cannot move entries into the same archive", "不能把条目移动到同一个压缩包"),
    ("Cut from an archive is only supported between archives", "从压缩包剪切只支持压缩包之间"),
    ("This release is not signed.", "此发行版未签名。"),
    ("Open the Release Page to check it yourself.", "打开发行页面自行检查。"),
    // File manager menus
    ("File manager", "文件管理器"),
    ("The zipbox submenu of the file manager (Extract Here, Add to archive, ...) is separate from this window.", "文件管理器右键菜单中的 zipbox 子菜单（解压到当前文件夹、添加到压缩包等）独立于本窗口。"),
    ("GNOME Files (Nautilus)", "GNOME 文件（Nautilus）"),
    ("Dolphin (KDE)", "Dolphin (KDE)"),
    ("Not installed", "未安装"),
    ("Installed for this user", "已为当前用户安装"),
    ("Installed for all users", "已为所有用户安装"),
    ("Installed for all users and this user", "已为所有用户和当前用户安装"),
    ("Install for this user", "为当前用户安装"),
    ("Remove the user copy", "删除当前用户的副本"),
    ("Remove for all users...", "为所有用户删除..."),
    ("Refresh the file manager", "重启文件管理器"),
    ("The menus are installed for this user; a running file manager was restarted.", "已为当前用户安装菜单；正在运行的文件管理器已重启。"),
    ("The user copy of the menus is removed.", "已删除当前用户的菜单副本。"),
    ("The system copy of the menus is removed.", "已删除所有用户的菜单副本。"),
    ("The file manager was restarted.", "文件管理器已重启。"),
    ("GNOME Files needs the nautilus-python package to show the menu.", "GNOME 文件需要 nautilus-python 包才能显示该菜单。"),
    ("This copy runs in a sandbox; the file manager of the system cannot be changed from here.", "此副本运行在沙箱中，无法从这里更改系统文件管理器的菜单。"),
    ("Select at least one file manager.", "请至少选择一个文件管理器。"),
    ("Administrator rights are needed to change the menus of all users.", "更改所有用户的菜单需要管理员权限。"),
    ("The administrator password was not given; nothing changed.", "未提供管理员密码；没有任何更改。"),
    ("pkexec ended with status %1", "pkexec 退出状态为 %1"),
    ("pkexec is not installed; remove the files by hand: %1", "未安装 pkexec；请手动删除这些文件：%1"),
    ("Could not change %1: %2", "无法修改 %1：%2"),
    ("A package update puts the system copy back; remove it again after an update.", "更新软件包会恢复系统副本；更新后可再次删除。"),
];

/// Picks the language once, from `ZS_LANG`, the settings, or the locale.
///
/// `ZS_LANG=zh_TW` forces a language whatever the settings say; next is
/// what the user chose in the Options dialog; with nothing chosen the
/// locale decides.  The program calls [`init`] before building any
/// window, so the setting in the config is what the interface speaks.
pub fn init(configured: &str) {
    LANGUAGE.get_or_init(|| {
        Language::from_code(&pick(
            std::env::var("ZS_LANG").ok().as_deref(),
            configured,
            &locale_language(),
        ))
    });
}

/// The code of the language in use - or the one the locale implies
/// before [`init`] ran, for callers that never see the settings.
pub fn language() -> &'static str {
    current().code()
}

/// The language in use.
pub fn current() -> Language {
    *LANGUAGE.get_or_init(|| Language::from_code(&pick(None, "", &locale_language())))
}

/// The first non-empty candidate decides; its name is normalized to the
/// code of a known language, so `de_DE.UTF-8` becomes `de`.
fn pick(forced: Option<&str>, configured: &str, locale: &str) -> String {
    for candidate in [forced.unwrap_or(""), configured, locale] {
        if !candidate.is_empty() {
            return Language::from_code(candidate).code().to_string();
        }
    }
    String::from("en")
}

fn locale_language() -> String {
    for name in ["LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(name) {
            let base = value.split(['.', '@']).next().unwrap_or("");
            if !base.is_empty() {
                return base.to_string();
            }
        }
    }
    String::new()
}

/// Whether two language names mean the same interface language; an
/// unknown name means English.
pub fn same_language(a: &str, b: &str) -> bool {
    Language::from_code(a) == Language::from_code(b)
}

/// Pins the interface language, overriding the environment.  Called
/// once at start-up when the settings name a language; the first call
/// wins, so it must run before any text is built.
pub fn set_language(language: &str) {
    let _ = LANGUAGE.set(Language::from_code(language));
}

/// The translation of `source`, or `source` itself when there is none.
///
/// Source text is English and is used as the key, exactly like `tr()` in
/// the Qt version, so the interfaces and the catalogs share one set of
/// keys.  A missing entry falls back to English.
pub fn t(source: &str) -> String {
    current()
        .lookup(source)
        .map(str::to_string)
        .unwrap_or_else(|| source.to_string())
}

/// Replaces the `%1`, `%2`, ... placeholders the way Qt's `arg()` does.
pub fn format(template: &str, arguments: &[&str]) -> String {
    let mut result = t(template);
    for (index, argument) in arguments.iter().enumerate() {
        result = result.replace(&format!("%{}", index + 1), argument);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_fills_the_placeholders() {
        let result = format("%1 item(s) to %2", &["3", "/tmp"]);
        assert!(!result.contains("%1"), "{result}");
        assert!(!result.contains("%2"), "{result}");
        assert!(result.contains("3"), "{result}");
        assert!(result.contains("/tmp"), "{result}");
    }

    #[test]
    fn known_strings_are_translated() {
        assert_eq!(Language::ZhCn.lookup("Theme"), Some("主题"));
        assert_eq!(Language::ZhCn.lookup("Read this"), None); // unknown falls back
    }

    #[test]
    fn the_generated_table_is_sorted_longest_first() {
        // A shorter key must never shadow a longer one that contains it.
        let mut previous = usize::MAX;
        for (key, _) in zh_cn::ZH_CN {
            assert!(key.len() <= previous, "table is not sorted: {key}");
            previous = key.len();
        }
    }

    #[test]
    fn every_language_covers_the_catalog() {
        for language in [
            Language::ZhHk,
            Language::ZhTw,
            Language::Fr,
            Language::De,
            Language::Es,
            Language::It,
            Language::Ru,
            Language::Ja,
            Language::Ko,
            Language::Pl,
            Language::Pt,
            Language::Nl,
            Language::Fi,
            Language::Sv,
            Language::Vi,
        ] {
            for &(key, _) in EXTRA_ZH_CN.iter().chain(zh_cn::ZH_CN.iter()) {
                assert!(
                    language.lookup(key).is_some(),
                    "{} has no translation for {key:?}",
                    language.code()
                );
            }
        }
    }

    #[test]
    fn translations_keep_the_placeholders() {
        for language in [
            Language::ZhHk,
            Language::ZhTw,
            Language::Fr,
            Language::De,
            Language::Es,
            Language::It,
            Language::Ru,
            Language::Ja,
            Language::Ko,
            Language::Pl,
            Language::Pt,
            Language::Nl,
            Language::Fi,
            Language::Sv,
            Language::Vi,
        ] {
            for &(key, _) in EXTRA_ZH_CN.iter().chain(zh_cn::ZH_CN.iter()) {
                let value = language.lookup(key).unwrap_or_else(|| {
                    panic!("{} has no translation for {key:?}", language.code())
                });
                assert_eq!(
                    placeholders(key),
                    placeholders(value),
                    "{} changes the placeholders of {key:?}: {value:?}",
                    language.code()
                );
            }
        }
    }

    /// The `%1`, `%2`, ... placeholders of a string, sorted.
    fn placeholders(text: &str) -> Vec<&str> {
        let mut found = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('%') {
            let after = &rest[start + 1..];
            let end = after
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(after.len());
            if end > 0 {
                found.push(&rest[start..start + 1 + end]);
            }
            rest = &after[end..];
        }
        found.sort_unstable();
        found
    }

    #[test]
    fn the_environment_forces_a_language() {
        assert_eq!(pick(Some("en"), "zh_CN", "zh_CN"), "en");
    }

    #[test]
    fn the_setting_wins_over_the_locale() {
        assert_eq!(pick(None, "en", "zh_CN"), "en");
        assert_eq!(pick(None, "zh_CN", "en_US"), "zh_CN");
    }

    #[test]
    fn the_locale_decides_when_nothing_is_set() {
        assert_eq!(pick(None, "", "zh_CN"), "zh_CN");
        assert_eq!(pick(None, "", ""), "en");
    }

    #[test]
    fn english_is_first_and_the_rest_follow_the_displayed_name() {
        assert_eq!(Language::ALL[0], Language::En);
        let labels: Vec<&str> = Language::ALL[1..].iter().map(|l| l.label()).collect();
        assert_eq!(
            labels,
            [
                "Deutsch",
                "Español",
                "Français",
                "Italiano",
                "Nederlands",
                "Polski",
                "Português",
                "Suomi",
                "Svenska",
                "Tiếng Việt",
                "Русский",
                "日本語",
                "한국어",
                "简体中文",
                "繁體中文（香港）",
                "繁體中文（台灣）",
            ]
        );
    }

    #[test]
    fn language_codes_round_trip() {
        for language in Language::ALL {
            assert_eq!(Language::from_code(language.code()), language);
        }
    }

    #[test]
    fn locales_map_to_languages() {
        assert_eq!(Language::from_code("zh_TW"), Language::ZhTw);
        assert_eq!(Language::from_code("zh-Hant-HK"), Language::ZhHk);
        assert_eq!(Language::from_code("zh_SG"), Language::ZhCn);
        assert_eq!(Language::from_code("fr_CA"), Language::Fr);
        assert_eq!(Language::from_code("de_DE.UTF-8"), Language::De);
        assert_eq!(Language::from_code("es_MX"), Language::Es);
        assert_eq!(Language::from_code("ru_RU"), Language::Ru);
        assert_eq!(Language::from_code("ru-RU.UTF-8"), Language::Ru);
        assert_eq!(Language::from_code("ja_JP"), Language::Ja);
        assert_eq!(Language::from_code("ja-JP.UTF-8"), Language::Ja);
        assert_eq!(Language::from_code("ko_KR"), Language::Ko);
        assert_eq!(Language::from_code("ko-KR.UTF-8"), Language::Ko);
        assert_eq!(Language::from_code("pl_PL"), Language::Pl);
        assert_eq!(Language::from_code("pl-PL.UTF-8"), Language::Pl);
        assert_eq!(Language::from_code("pt_BR"), Language::Pt);
        assert_eq!(Language::from_code("pt-PT.UTF-8"), Language::Pt);
        assert_eq!(Language::from_code("nl_NL"), Language::Nl);
        assert_eq!(Language::from_code("nl-BE.UTF-8"), Language::Nl);
        assert_eq!(Language::from_code("fi_FI"), Language::Fi);
        assert_eq!(Language::from_code("fi-FI.UTF-8"), Language::Fi);
        assert_eq!(Language::from_code("sv_SE"), Language::Sv);
        assert_eq!(Language::from_code("sv-SE.UTF-8"), Language::Sv);
        assert_eq!(Language::from_code("vi_VN"), Language::Vi);
        assert_eq!(Language::from_code("vi-VN.UTF-8"), Language::Vi);
        assert_eq!(Language::from_code("en_GB"), Language::En);
        assert_eq!(Language::from_code(""), Language::En);
    }

    #[test]
    fn chinese_variants_are_different_languages() {
        assert!(same_language("zh_CN", "zh"));
        assert!(same_language("en", "en_US"));
        assert!(!same_language("en", "zh_CN"));
        assert!(!same_language("zh_CN", "zh_TW"));
        assert!(!same_language("zh_HK", "zh_TW"));
    }
}
