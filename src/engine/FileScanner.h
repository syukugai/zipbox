#pragma once

#include "engine/FileRow.h"

#include <QCoreApplication>
#include <QFileInfo>
#include <QList>
#include <QString>

// Builds FileRow lists for local directories and translates extension to a
// 7-Zip style type name ("7z archive", "File Folder", "Text Document", ...).
class FileScanner
{
    Q_DECLARE_TR_FUNCTIONS(FileScanner)

public:
    // Local directory listing.  Adds a ".." row when the path has a parent.
    static QList<FileRow> scanDirectory(const QString &path, bool showHidden);

    // One row for a file or directory on disk (name and full path are set).
    static FileRow rowForFile(const QFileInfo &info);

    // Flat View listing: every file below `path`, name = path relative to
    // `path`.  The walk never enters the same directory twice, so circular
    // symbolic links cannot make it recurse for ever.
    static QList<FileRow> scanFlat(const QString &path, bool showHidden,
                                  int maxRows = 200000);

    // Type name for a local file / directory.
    static QString typeName(const QString &name, bool isDir);

private:
    static QString typeNameUncached(const QString &name);

public:

    // Type name for an archive entry.
    static QString typeNameForEntry(const FileRow &row);

    // "drwxr-xr-x" style text.
    static QString permissionString(const QString &path);
    static QString permissionString(const QFileInfo &info);
    static QString permissionText(bool isDir, bool isSymLink,
                                 QFileDevice::Permissions perms);

    // Human readable size, 7-Zip style ("1.50 MB", "123 bytes").
    static QString formatSize(quint64 bytes);
    static QString formatSizeShort(quint64 bytes);

    // Mount points shown in the drive combo: "/", "/home", /media/*, /mnt/*.
    struct Mount {
        QString path;
        QString label;
    };
    static QList<Mount> mountPoints();
};
