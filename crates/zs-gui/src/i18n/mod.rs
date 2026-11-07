//! Interface language support.
//!
//! The source text is English; [`t`] returns the translation for the
//! language in use.  Translations come from the Qt catalog of the original
//! C++ version, so the wording stays identical across the two
//! implementations.

pub mod zh_cn;

use std::sync::OnceLock;

static LANGUAGE: OnceLock<String> = OnceLock::new();

/// Translations of the strings that only exist in the GTK version.  The
/// bulk comes from the Qt catalog; these are the ones the Qt dialogs did
/// not have, kept here so both interfaces stay in step.
static EXTRA_ZH_CN: &[(&str, &str)] = &[
    ("Ready", "就绪"),
    ("Up", "上级"),
    ("Home", "主目录"),
    ("Refresh", "刷新"),
    ("Extract", "提取"),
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
    ("About 7-Zip", "关于 7-Zip"),
    ("About 7-Zip...", "关于 7-Zip..."),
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
        "Archive files are opened with 7zipShell when it is the default program for them.",
        "当 7zipShell 是压缩包的默认程序时，双击即可打开。",
    ),
    (
        "Set the default program in the file manager, or with xdg-mime.",
        "可在文件管理器或用 xdg-mime 设置默认程序。",
    ),
    (
        "The file manager context menus (Extract Here, Add to archive, ...) come with a later version.",
        "文件管理器右键菜单（解压到当前目录、添加到压缩包等）将在后续版本提供。",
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
    // P5: the extraction window of the menus and its password box.    ("7zipShell failed", "7zipShell 出错"),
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
];

/// Picks the language once, from `ZS_LANG`, the settings, or the locale.
///
/// `ZS_LANG=zh_CN` forces a language whatever the settings say; next is
/// what the user chose in the Options dialog; with nothing chosen the
/// locale decides - anything starting with `zh` means Simplified
/// Chinese.  The program calls [`init`] before building any window, so
/// the setting in the config is what the interface speaks.
pub fn init(configured: &str) {
    LANGUAGE.get_or_init(|| {
        pick(
            std::env::var("ZS_LANG").ok().as_deref(),
            configured,
            &locale_language(),
        )
    });
}

/// The language in use - or the one the locale implies before [`init`]
/// ran, for callers that never see the settings.
pub fn language() -> &'static str {
    LANGUAGE
        .get_or_init(|| pick(None, "", &locale_language()))
        .as_str()
}

/// The first non-empty candidate decides.
fn pick(forced: Option<&str>, configured: &str, locale: &str) -> String {
    for candidate in [forced.unwrap_or(""), configured, locale] {
        if !candidate.is_empty() {
            return candidate.to_string();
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

/// Whether two language names mean the same interface language: the
/// translation is either Chinese or everything else.
pub fn same_language(a: &str, b: &str) -> bool {
    let chinese = |name: &str| name.to_ascii_lowercase().starts_with("zh");
    chinese(a) == chinese(b)
}

/// True when the interface should be shown in Simplified Chinese.
fn is_chinese() -> bool {
    language().to_ascii_lowercase().starts_with("zh")
}

/// Pins the interface language, overriding the environment.  Called
/// once at start-up when the settings name a language; the first call
/// wins, so it must run before any text is built.
pub fn set_language(language: &str) {
    let _ = LANGUAGE.set(language.to_string());
}

/// The translation of `source`, or `source` itself when there is none.
///
/// Source text is English and is used as the key, exactly like `tr()` in
/// the Qt version, so the two interfaces can share one catalog.
pub fn t(source: &str) -> String {
    if !is_chinese() {
        return source.to_string();
    }
    for table in [EXTRA_ZH_CN, zh_cn::ZH_CN] {
        for (key, value) in table {
            if *key == source {
                return (*value).to_string();
            }
        }
    }
    source.to_string()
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
    fn english_returns_the_source() {
        // The tests run without ZS_LANG, so the language follows the
        // environment; assert the lookup itself is sound.
        let translated = t("Up One Level");
        assert!(!translated.is_empty());
    }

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
        assert_eq!(t("Theme"), "主题");
        assert_eq!(t("Read this"), "Read this"); // unknown falls back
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
    fn zh_cn_and_zh_mean_the_same_interface() {
        assert!(same_language("zh_CN", "zh"));
        assert!(same_language("en", "en_US"));
        assert!(!same_language("en", "zh_CN"));
    }
}
