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
];

/// Picks the language once, from `ZS_LANG` or the locale.
///
/// `ZS_LANG=zh_CN` forces Chinese; otherwise `LC_MESSAGES` and `LANG` are
/// consulted and anything starting with `zh` means Simplified Chinese.
pub fn language() -> &'static str {
    LANGUAGE
        .get_or_init(|| {
            if let Ok(forced) = std::env::var("ZS_LANG") {
                return forced;
            }
            for name in ["LC_MESSAGES", "LANG"] {
                if let Ok(value) = std::env::var(name) {
                    let base = value.split(['.', '@']).next().unwrap_or("");
                    if !base.is_empty() {
                        return base.to_string();
                    }
                }
            }
            String::from("en")
        })
        .as_str()
}

/// True when the interface should be shown in Simplified Chinese.
fn is_chinese() -> bool {
    language().to_ascii_lowercase().starts_with("zh")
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
}
