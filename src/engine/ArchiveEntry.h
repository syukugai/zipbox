#pragma once

#include <QDateTime>
#include <QString>

// One entry (file / directory / link) inside an archive, as reported by
// `7z l -slt -ba`.  Field availability varies with archive format:
//   - 7z / zip : "Attributes = D drwxr-xr-x" style prefix flags
//   - tar      : "Folder = +", "Mode = ...", "Symbolic Link = ..."
// so every field is optional and callers must use the helpers below.
struct ArchiveEntry
{
    QString path;          // full path inside the archive, '/' separated
    QString name;          // last path component
    QString parentPath;    // everything before the last component

    QString type;          // raw "Type" field when present (e.g. "7z", "Directory")
    QString attributes;    // raw "Attributes" field
    QString mode;          // raw "Mode" field (tar)
    QString crc;
    QString method;
    QString comment;
    QString symLinkTarget;
    QString hardLinkTarget;

    quint64 size = 0;
    quint64 packedSize = 0;

    QDateTime modified;
    QDateTime created;
    QDateTime accessed;

    bool isDir = false;
    bool isSymLink = false;
    bool isHardLink = false;
    bool encrypted = false;
    bool packedKnown = false;   // "Packed Size" was present in the listing
    int block = -1;             // solid block index, -1 when unknown

    // Path helpers ------------------------------------------------------
    QString dirPath() const
    {
        const qsizetype slash = path.lastIndexOf(QLatin1Char('/'));
        return slash < 0 ? QString() : path.left(slash);
    }

    bool isUnder(const QString &prefix) const
    {
        if (prefix.isEmpty())
            return true;
        return path.startsWith(prefix) && (path.size() == prefix.size()
                                           || path.at(prefix.size()) == QLatin1Char('/'));
    }

    // Immediate child of dir "prefix" ("" = archive root)?
    bool isDirectChildOf(const QString &prefix) const
    {
        if (!isUnder(prefix))
            return false;
        const qsizetype rest = prefix.isEmpty() ? 0 : prefix.size() + 1;
        return path.indexOf(QLatin1Char('/'), rest) < 0;
    }
};
