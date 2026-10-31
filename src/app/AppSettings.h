#pragma once

#include <QSettings>
#include <QString>

// Persistent application settings stored under
//   ~/.config/7zipShell/7zipShell.conf   (XDG_CONFIG_HOME aware)
class AppSettings
{
public:
    static QSettings &store();

    // Language: "en" (default) or "zh_CN".
    static QString language();

    // "system", "light" or "dark".
    static QString theme();
    static void setTheme(const QString &name);
    static void setLanguage(const QString &lang);

    // Path to the 7-Zip binary; empty = auto detect.
    static QString sevenZPath();

    // External programs (Options > Editor).  Empty = use the system default.
    static QString editorProgram();
    static void setEditorProgram(const QString &path);
    static QString diffProgram();
    static void setDiffProgram(const QString &path);
    static void setSevenZPath(const QString &path);

    // UI state
    static bool dualPanel();
    static void setDualPanel(bool on);

    static bool autoRefresh();
    static void setAutoRefresh(bool on);

    static bool showHidden();

    // Settings page of the Options dialog.
    static bool showDotDot();
    static void setShowDotDot(bool on);
    static bool showRealIcons();
    static void setShowRealIcons(bool on);
    static bool fullRowSelect();
    static void setFullRowSelect(bool on);
    static bool singleClickOpen();
    static void setSingleClickOpen(bool on);

    // Folders page: where 7-Zip puts the temporary files of an update.
    // "temp" = system temp, "current" = next to the archive, "specified".
    static QString workingFolderMode();
    static void setWorkingFolderMode(const QString &mode);
    static QString workingFolder();
    static void setWorkingFolder(const QString &path);
    static void setShowHidden(bool on);

    static bool showGrid();               // table grid lines
    static void setShowGrid(bool on);

    static bool alternateRowColors();
    static void setAlternateRowColors(bool on);

    static bool confirmDelete();
    static void setConfirmDelete(bool on);

    static bool confirmExit();
    static void setConfirmExit(bool on);

    static QString lastDirectory();
    static void setLastDirectory(const QString &path);

    // Favorite folders (View > Favorites).
    static QStringList favorites();
    static void setFavorites(const QStringList &paths);

    // Folder bookmarks: one slot per digit, Alt+0..9 opens, Shift+Alt+0..9
    // stores the current folder (same scheme as Windows 7-Zip).
    static QString bookmark(int index);
    static void setBookmark(int index, const QString &path);

    static QString defaultExtractDir();
    static void setDefaultExtractDir(const QString &path);

    static QString defaultArchiveFormat();
    static void setDefaultArchiveFormat(const QString &format);

    static int defaultCompressionLevel();
    static void setDefaultCompressionLevel(int level);

    // Window geometry
    static QByteArray windowGeometry();
    static void setWindowGeometry(const QByteArray &geometry);
    static QByteArray windowState();
    static void setWindowState(const QByteArray &state);
    static QByteArray splitterState();
    static void setSplitterState(const QByteArray &state);
};
