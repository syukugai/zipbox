#pragma once

#include <QDateTime>
#include <QString>

// One row of the file panel table.  Shared between local directory listings
// and archive listings so a single model can render both.
struct FileRow
{
    QString name;
    QString fullPath;       // absolute fs path, or path inside the archive
    QString type;           // "File Folder", "7z archive", "Text Document", ...
    QString attributes;     // permissions text ("drwxr-xr-x") or win attrs
    QString crc;
    QString method;
    QString linkTarget;

    quint64 size = 0;
    quint64 packedSize = 0;
    bool packedKnown = false;

    QDateTime modified;

    bool isDir = false;
    bool isSymLink = false;
    bool isHardLink = false;
    bool encrypted = false;

    // Local directory listings only:
    bool isDrive = false;   // the ".." / drive style pseudo entry
    bool isDotDot = false;

    // Archive listings only:
    bool isVirtualDir = false;  // implied directory (no entry stored in archive)
};
