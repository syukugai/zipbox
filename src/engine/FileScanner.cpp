#include "engine/FileScanner.h"
#include "engine/SevenZ.h"

#include <QDateTime>
#include <algorithm>

#include <QDir>
#include <QSet>
#include <QFile>
#include <QFileInfo>
#include <QHash>
#include <QStorageInfo>
#include <QSysInfo>

#include <sys/stat.h>

namespace {

QString typeForSuffix(const QString &suffix)
{
    static const QHash<QString, QString> map = {
        {QStringLiteral("txt"), FileScanner::tr("Text Document")},
        {QStringLiteral("log"), FileScanner::tr("Text Document")},
        {QStringLiteral("md"), FileScanner::tr("Text Document")},
        {QStringLiteral("csv"), FileScanner::tr("Text Document")},
        {QStringLiteral("ini"), FileScanner::tr("Configuration Settings")},
        {QStringLiteral("conf"), FileScanner::tr("Configuration Settings")},
        {QStringLiteral("json"), FileScanner::tr("JSON Document")},
        {QStringLiteral("xml"), FileScanner::tr("XML Document")},
        {QStringLiteral("html"), FileScanner::tr("HTML Document")},
        {QStringLiteral("htm"), FileScanner::tr("HTML Document")},
        {QStringLiteral("pdf"), FileScanner::tr("PDF Document")},
        {QStringLiteral("doc"), FileScanner::tr("Word Document")},
        {QStringLiteral("docx"), FileScanner::tr("Word Document")},
        {QStringLiteral("xls"), FileScanner::tr("Excel Worksheet")},
        {QStringLiteral("xlsx"), FileScanner::tr("Excel Worksheet")},
        {QStringLiteral("ppt"), FileScanner::tr("PowerPoint Presentation")},
        {QStringLiteral("pptx"), FileScanner::tr("PowerPoint Presentation")},
        {QStringLiteral("png"), FileScanner::tr("PNG Image")},
        {QStringLiteral("jpg"), FileScanner::tr("JPEG Image")},
        {QStringLiteral("jpeg"), FileScanner::tr("JPEG Image")},
        {QStringLiteral("gif"), FileScanner::tr("GIF Image")},
        {QStringLiteral("bmp"), FileScanner::tr("Bitmap Image")},
        {QStringLiteral("svg"), FileScanner::tr("SVG Image")},
        {QStringLiteral("webp"), FileScanner::tr("WEBP Image")},
        {QStringLiteral("ico"), FileScanner::tr("Icon")},
        {QStringLiteral("mp3"), FileScanner::tr("MP3 Audio")},
        {QStringLiteral("wav"), FileScanner::tr("Wave Sound")},
        {QStringLiteral("flac"), FileScanner::tr("FLAC Audio")},
        {QStringLiteral("mp4"), FileScanner::tr("MP4 Video")},
        {QStringLiteral("mkv"), FileScanner::tr("MKV Video")},
        {QStringLiteral("avi"), FileScanner::tr("AVI Video")},
        {QStringLiteral("mov"), FileScanner::tr("MOV Video")},
        {QStringLiteral("sh"), FileScanner::tr("Shell Script")},
        {QStringLiteral("py"), FileScanner::tr("Python Script")},
        {QStringLiteral("js"), FileScanner::tr("JavaScript File")},
        {QStringLiteral("ts"), FileScanner::tr("TypeScript File")},
        {QStringLiteral("cpp"), FileScanner::tr("C++ Source")},
        {QStringLiteral("c"), FileScanner::tr("C Source")},
        {QStringLiteral("h"), FileScanner::tr("Header File")},
        {QStringLiteral("hpp"), FileScanner::tr("Header File")},
        {QStringLiteral("o"), FileScanner::tr("Object File")},
        {QStringLiteral("so"), FileScanner::tr("Shared Library")},
        {QStringLiteral("a"), FileScanner::tr("Static Library")},
        {QStringLiteral("deb"), FileScanner::tr("Debian Package")},
        {QStringLiteral("rpm"), FileScanner::tr("RPM Package")},
        {QStringLiteral("exe"), FileScanner::tr("Application")},
        {QStringLiteral("dll"), FileScanner::tr("Application Extension")},
        {QStringLiteral("db"), FileScanner::tr("Database File")},
        {QStringLiteral("sql"), FileScanner::tr("SQL File")},
        {QStringLiteral("ttf"), FileScanner::tr("TrueType Font")},
        {QStringLiteral("otf"), FileScanner::tr("OpenType Font")},
    };
    return map.value(suffix.toLower());
}

} // namespace

QList<FileRow> FileScanner::scanDirectory(const QString &path, bool showHidden)
{
    QList<FileRow> rows;
    QDir dir(path);
    if (!dir.exists())
        return rows;

    const QFileInfoList entries =
        dir.entryInfoList(QDir::AllEntries | QDir::NoDot | QDir::System,
                          QDir::DirsFirst | QDir::Name | QDir::IgnoreCase);
    for (const QFileInfo &info : entries) {
        if (!showHidden && info.isHidden())
            continue;
        rows.append(rowForFile(info));
    }
    return rows;
}

QList<FileRow> FileScanner::scanFlat(const QString &path, bool showHidden,
                                    int maxRows)
{
    QList<FileRow> rows;
    const QDir root(path);
    if (!root.exists())
        return rows;

    // Remember the directories that were already entered.  QDirIterator
    // follows symlinked folders, so a circular link would make it recurse
    // for ever and the process would be killed for using all the memory.
    QSet<QString> visited;
    QList<QDir> pending;
    const QString canonicalRoot = QFileInfo(path).canonicalFilePath();
    visited.insert(canonicalRoot.isEmpty() ? path : canonicalRoot);
    pending.append(root);

    QDir::Filters filters = QDir::AllEntries | QDir::NoDotAndDotDot
                            | QDir::System;
    if (showHidden)
        filters |= QDir::Hidden;

    while (!pending.isEmpty() && rows.size() < maxRows) {
        const QDir dir = pending.takeLast();
        const QFileInfoList entries =
            dir.entryInfoList(filters, QDir::Name | QDir::IgnoreCase);
        for (const QFileInfo &info : entries) {
            if (rows.size() >= maxRows)
                break;
            if (info.isDir()) {
                const QString canonical = info.canonicalFilePath();
                if (canonical.isEmpty() || visited.contains(canonical))
                    continue;          // circular link or broken link
                visited.insert(canonical);
                pending.append(QDir(info.absoluteFilePath()));
                continue;
            }
            FileRow row = rowForFile(info);
            row.name = root.relativeFilePath(info.absoluteFilePath());
            rows.append(row);
        }
    }

    std::sort(rows.begin(), rows.end(), [](const FileRow &a, const FileRow &b) {
        return a.name.compare(b.name, Qt::CaseInsensitive) < 0;
    });
    return rows;
}

FileRow FileScanner::rowForFile(const QFileInfo &info)
{
    FileRow row;
    row.name = info.fileName();
    row.fullPath = info.absoluteFilePath();
    row.isDir = info.isDir();
    row.isSymLink = info.isSymLink();
    row.modified = info.lastModified();
    row.size = row.isDir ? 0 : quint64(info.size());
    row.attributes = permissionString(row.fullPath);
    row.type = typeName(row.name, row.isDir);
    if (row.isSymLink) {
        row.linkTarget = info.symLinkTarget();
        if (!row.linkTarget.isEmpty())
            row.type = tr("Link");
    }
    return row;
}

QString FileScanner::typeName(const QString &name, bool isDir)
{
    if (isDir)
        return tr("File Folder");

    const QFileInfo info(name);
    const QString suffix = info.suffix();
    const QString archiveType = SevenZ::archiveTypeForExtension(suffix);
    if (!archiveType.isEmpty())
        return archiveType;

    // Compound extensions such as "tar.gz" / "7z.001"
    const QString compound = info.completeSuffix();
    const QString compoundType = SevenZ::archiveTypeForExtension(compound);
    if (!compoundType.isEmpty())
        return compoundType;

    const QString bySuffix = typeForSuffix(suffix);
    if (!bySuffix.isEmpty())
        return bySuffix;

    if (suffix.isEmpty())
        return tr("File");
    return tr("%1 File").arg(suffix.toUpper());
}

QString FileScanner::typeNameForEntry(const FileRow &row)
{
    if (row.isDir)
        return tr("File Folder");
    return typeName(row.name, false);
}

QString FileScanner::permissionString(const QString &path)
{
    struct stat st{};
    if (::stat(path.toLocal8Bit().constData(), &st) != 0)
        return {};

    QString result;
    result += S_ISDIR(st.st_mode) ? QLatin1Char('d')
              : S_ISLNK(st.st_mode) ? QLatin1Char('l')
                                    : QLatin1Char('-');
    const mode_t perms[] = {S_IRUSR, S_IWUSR, S_IXUSR,
                            S_IRGRP, S_IWGRP, S_IXGRP,
                            S_IROTH, S_IWOTH, S_IXOTH};
    const char chars[] = {'r', 'w', 'x', 'r', 'w', 'x', 'r', 'w', 'x'};
    for (int i = 0; i < 9; ++i)
        result += (st.st_mode & perms[i]) ? QLatin1Char(chars[i]) : QLatin1Char('-');
    return result;
}

QString FileScanner::formatSize(quint64 bytes)
{
    static const struct {
        const char *unit;
        double factor;
    } units[] = {
        {"TB", 1024.0 * 1024.0 * 1024.0 * 1024.0},
        {"GB", 1024.0 * 1024.0 * 1024.0},
        {"MB", 1024.0 * 1024.0},
        {"KB", 1024.0},
    };
    for (const auto &unit : units) {
        if (bytes >= quint64(unit.factor)) {
            return QStringLiteral("%1 %2")
                .arg(double(bytes) / unit.factor, 0, 'f', 2)
                .arg(QLatin1String(unit.unit));
        }
    }
    return tr("%1 bytes").arg(bytes);
}

QString FileScanner::formatSizeShort(quint64 bytes)
{
    return QLocale().toString(bytes);
}

QList<FileScanner::Mount> FileScanner::mountPoints()
{
    QList<Mount> result;
    QSet<QString> seen;

    auto add = [&result, &seen](const QString &path, const QString &label) {
        const QFileInfo info(path);
        if (!info.exists() || !info.isDir() || seen.contains(path))
            return;
        seen.insert(path);
        result.append({path, label});
    };

    add(QStringLiteral("/"), tr("Root"));

    const QString home = QDir::homePath();
    add(home, tr("Home"));

    for (const QStorageInfo &storage : QStorageInfo::mountedVolumes()) {
        if (!storage.isValid() || !storage.isReady())
            continue;
        const QString root = QString::fromLocal8Bit(storage.rootPath().toUtf8());
        if (root == QLatin1String("/"))
            continue;
        // Only show removable / media style mounts plus /mnt/* to keep the
        // combo close to 7-Zip's drive list.
        if (!root.startsWith(QLatin1String("/media"))
            && !root.startsWith(QLatin1String("/mnt"))
            && !root.startsWith(QLatin1String("/run/media")))
            continue;
        QString label = storage.displayName();
        if (label.isEmpty())
            label = storage.name();
        if (label.isEmpty())
            label = root;
        add(root, label);
    }

    // Manual entries from settings (comma separated paths).
    return result;
}
