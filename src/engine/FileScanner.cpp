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
    rows.reserve(qMin(maxRows, 100000));
    const QDir root(path);
    if (!root.exists())
        return rows;

    // Remember the directories that were already entered.  QDirIterator
    // follows symlinked folders, so a circular link would make it recurse
    // for ever and the process would be killed for using all the memory.
    QSet<QString> visited;
    QList<QPair<QDir, QString>> pending;   // directory + its relative prefix
    const QString canonicalRoot = QFileInfo(path).canonicalFilePath();
    visited.insert(canonicalRoot.isEmpty() ? path : canonicalRoot);
    pending.append(qMakePair(root, QString()));

    QDir::Filters filters = QDir::AllEntries | QDir::NoDotAndDotDot
                            | QDir::System;
    if (showHidden)
        filters |= QDir::Hidden;

    while (!pending.isEmpty() && rows.size() < maxRows) {
        const auto current = pending.takeLast();
        const QDir &dir = current.first;
        const QString &prefix = current.second;
        // Unsorted (NOT QDir::NoSort, which is -1 and turns every sort
        // flag on): the result is sorted once at the end anyway.
        const QFileInfoList entries =
            dir.entryInfoList(filters, QDir::Unsorted);
        for (const QFileInfo &info : entries) {
            if (rows.size() >= maxRows)
                break;
            if (info.isDir()) {
                // Only symbolic links can make a cycle, and only they need
                // the (expensive) canonical path to detect one.
                QString key;
                if (info.isSymLink()) {
                    key = info.canonicalFilePath();
                    if (key.isEmpty() || visited.contains(key))
                        continue;      // circular link or broken link
                } else {
                    key = info.absoluteFilePath();
                }
                visited.insert(key);
                const QString name = prefix.isEmpty() ? info.fileName()
                                                      : prefix + QLatin1Char('/')
                                                            + info.fileName();
                pending.append(qMakePair(QDir(info.absoluteFilePath()), name));
                continue;
            }
            // Flat View shows hundreds of thousands of rows, so the two
            // metadata fields that need their own stat() per file are left
            // empty and filled on demand for the rows actually displayed
            // (see FileTableModel::ensureMetadata).
            FileRow row;
            row.name = prefix.isEmpty() ? info.fileName()
                                        : prefix + QLatin1Char('/')
                                              + info.fileName();
            row.fullPath = info.absoluteFilePath();
            row.isDir = false;
            row.isSymLink = info.isSymLink();
            row.size = quint64(info.size());
            row.type = typeName(row.name, false);
            if (row.isSymLink) {
                row.linkTarget = info.symLinkTarget();
                if (!row.linkTarget.isEmpty())
                    row.type = tr("Link");
            }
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
    // Permission text from the data QFileInfo already read: a fresh stat()
    // per file made listing a large tree noticeably slow.
    row.attributes = permissionString(info);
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

    // The type only depends on the extension, and a tree can hold hundreds
    // of thousands of files with a handful of extensions.  Resolving it
    // each time costs a QFileInfo plus one or two tr() lookups, which is
    // what made listing a large folder take seconds.
    // thread_local: the flat listing runs on a worker thread while the GUI
    // thread lists directories too, and a plain static QHash written from
    // both ends corrupts the heap ("double free or corruption").
    thread_local static QHash<QString, QString> cache;
    const qsizetype firstDot = name.indexOf(QLatin1Char('.'));
    const QString key = firstDot < 0 ? QString() : name.mid(firstDot);
    const auto cached = cache.constFind(key);
    if (cached != cache.constEnd())
        return cached.value();

    const QString result = typeNameUncached(name);
    cache.insert(key, result);
    return result;
}

QString FileScanner::typeNameUncached(const QString &name)
{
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

QString FileScanner::permissionText(bool isDir, bool isSymLink,
                                   QFileDevice::Permissions perms)
{
    QString result;
    result += isDir ? QLatin1Char('d')
              : isSymLink ? QLatin1Char('l')
                          : QLatin1Char('-');
    const struct {
        QFileDevice::Permission perm;
        char ch;
    } map[] = {
        {QFileDevice::ReadUser, 'r'},   {QFileDevice::WriteUser, 'w'},
        {QFileDevice::ExeUser, 'x'},    {QFileDevice::ReadGroup, 'r'},
        {QFileDevice::WriteGroup, 'w'}, {QFileDevice::ExeGroup, 'x'},
        {QFileDevice::ReadOther, 'r'},  {QFileDevice::WriteOther, 'w'},
        {QFileDevice::ExeOther, 'x'},
    };
    for (const auto &entry : map)
        result += (perms & entry.perm) ? QLatin1Char(entry.ch)
                                       : QLatin1Char('-');
    return result;
}

QString FileScanner::permissionString(const QFileInfo &info)
{
    return permissionText(info.isDir(), info.isSymLink(), info.permissions());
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
