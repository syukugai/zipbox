#include "app/AppSettings.h"

#include <QDir>
#include <QStandardPaths>

QSettings &AppSettings::store()
{
    static QSettings settings(QSettings::IniFormat, QSettings::UserScope,
                              QStringLiteral("7zipShell"),
                              QStringLiteral("7zipShell"));
    return settings;
}

QString AppSettings::theme()
{
    return store().value(QStringLiteral("theme"),
                         QStringLiteral("system")).toString();
}

void AppSettings::setTheme(const QString &name)
{
    store().setValue(QStringLiteral("theme"), name);
}

QString AppSettings::language()
{
    return store().value(QStringLiteral("ui/language"), QStringLiteral("en"))
        .toString();
}

void AppSettings::setLanguage(const QString &lang)
{
    store().setValue(QStringLiteral("ui/language"), lang);
}

QString AppSettings::editorProgram()
{
    return store().value(QStringLiteral("editorProgram")).toString();
}

void AppSettings::setEditorProgram(const QString &path)
{
    store().setValue(QStringLiteral("editorProgram"), path);
}

QString AppSettings::diffProgram()
{
    return store().value(QStringLiteral("diffProgram")).toString();
}

void AppSettings::setDiffProgram(const QString &path)
{
    store().setValue(QStringLiteral("diffProgram"), path);
}

QString AppSettings::sevenZPath()
{
    return store().value(QStringLiteral("engine/sevenZPath")).toString();
}

void AppSettings::setSevenZPath(const QString &path)
{
    store().setValue(QStringLiteral("engine/sevenZPath"), path);
}

bool AppSettings::dualPanel()
{
    return store().value(QStringLiteral("ui/dualPanel"), true).toBool();
}

void AppSettings::setDualPanel(bool on)
{
    store().setValue(QStringLiteral("ui/dualPanel"), on);
}

bool AppSettings::autoRefresh()
{
    return store().value(QStringLiteral("autoRefresh"), false).toBool();
}

void AppSettings::setAutoRefresh(bool on)
{
    store().setValue(QStringLiteral("autoRefresh"), on);
}

bool AppSettings::showDotDot()
{
    return store().value(QStringLiteral("showDotDot"), true).toBool();
}

void AppSettings::setShowDotDot(bool on)
{
    store().setValue(QStringLiteral("showDotDot"), on);
}

bool AppSettings::showRealIcons()
{
    return store().value(QStringLiteral("showRealIcons"), false).toBool();
}

void AppSettings::setShowRealIcons(bool on)
{
    store().setValue(QStringLiteral("showRealIcons"), on);
}

bool AppSettings::fullRowSelect()
{
    return store().value(QStringLiteral("fullRowSelect"), true).toBool();
}

void AppSettings::setFullRowSelect(bool on)
{
    store().setValue(QStringLiteral("fullRowSelect"), on);
}

bool AppSettings::singleClickOpen()
{
    return store().value(QStringLiteral("singleClickOpen"), false).toBool();
}

void AppSettings::setSingleClickOpen(bool on)
{
    store().setValue(QStringLiteral("singleClickOpen"), on);
}

QString AppSettings::workingFolderMode()
{
    return store().value(QStringLiteral("workingFolderMode"),
                         QStringLiteral("temp")).toString();
}

void AppSettings::setWorkingFolderMode(const QString &mode)
{
    store().setValue(QStringLiteral("workingFolderMode"), mode);
}

QString AppSettings::workingFolder()
{
    return store().value(QStringLiteral("workingFolder")).toString();
}

void AppSettings::setWorkingFolder(const QString &path)
{
    store().setValue(QStringLiteral("workingFolder"), path);
}

bool AppSettings::showHidden()
{
    return store().value(QStringLiteral("ui/showHidden"), false).toBool();
}

void AppSettings::setShowHidden(bool on)
{
    store().setValue(QStringLiteral("ui/showHidden"), on);
}

bool AppSettings::showGrid()
{
    return store().value(QStringLiteral("ui/showGrid"), false).toBool();
}

void AppSettings::setShowGrid(bool on)
{
    store().setValue(QStringLiteral("ui/showGrid"), on);
}

bool AppSettings::alternateRowColors()
{
    return store().value(QStringLiteral("ui/alternateRowColors"), false).toBool();
}

void AppSettings::setAlternateRowColors(bool on)
{
    store().setValue(QStringLiteral("ui/alternateRowColors"), on);
}

bool AppSettings::confirmDelete()
{
    return store().value(QStringLiteral("ui/confirmDelete"), true).toBool();
}

void AppSettings::setConfirmDelete(bool on)
{
    store().setValue(QStringLiteral("ui/confirmDelete"), on);
}

bool AppSettings::confirmExit()
{
    return store().value(QStringLiteral("ui/confirmExit"), true).toBool();
}

void AppSettings::setConfirmExit(bool on)
{
    store().setValue(QStringLiteral("ui/confirmExit"), on);
}

QStringList AppSettings::favorites()
{
    return store().value(QStringLiteral("favorites")).toStringList();
}

void AppSettings::setFavorites(const QStringList &paths)
{
    store().setValue(QStringLiteral("favorites"), paths);
}

QString AppSettings::bookmark(int index)
{
    return store().value(QStringLiteral("bookmark%1").arg(index)).toString();
}

void AppSettings::setBookmark(int index, const QString &path)
{
    store().setValue(QStringLiteral("bookmark%1").arg(index), path);
}

QString AppSettings::lastDirectory()
{
    return store()
        .value(QStringLiteral("paths/lastDirectory"), QDir::homePath())
        .toString();
}

void AppSettings::setLastDirectory(const QString &path)
{
    store().setValue(QStringLiteral("paths/lastDirectory"), path);
}

QString AppSettings::defaultExtractDir()
{
    return store()
        .value(QStringLiteral("paths/defaultExtractDir"), QDir::homePath())
        .toString();
}

void AppSettings::setDefaultExtractDir(const QString &path)
{
    store().setValue(QStringLiteral("paths/defaultExtractDir"), path);
}

QString AppSettings::defaultArchiveFormat()
{
    return store().value(QStringLiteral("archive/format"), QStringLiteral("7z"))
        .toString();
}

void AppSettings::setDefaultArchiveFormat(const QString &format)
{
    store().setValue(QStringLiteral("archive/format"), format);
}

int AppSettings::defaultCompressionLevel()
{
    return store().value(QStringLiteral("archive/level"), 5).toInt();
}

void AppSettings::setDefaultCompressionLevel(int level)
{
    store().setValue(QStringLiteral("archive/level"), level);
}

QByteArray AppSettings::windowGeometry()
{
    return store().value(QStringLiteral("ui/geometry")).toByteArray();
}

void AppSettings::setWindowGeometry(const QByteArray &geometry)
{
    store().setValue(QStringLiteral("ui/geometry"), geometry);
}

QByteArray AppSettings::windowState()
{
    return store().value(QStringLiteral("ui/state")).toByteArray();
}

void AppSettings::setWindowState(const QByteArray &state)
{
    store().setValue(QStringLiteral("ui/state"), state);
}

QByteArray AppSettings::splitterState()
{
    return store().value(QStringLiteral("ui/splitter")).toByteArray();
}

void AppSettings::setSplitterState(const QByteArray &state)
{
    store().setValue(QStringLiteral("ui/splitter"), state);
}
