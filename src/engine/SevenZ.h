#pragma once

#include "engine/ArchiveEntry.h"

#include <QString>
#include <QStringList>
#include <QVector>

// Thin wrapper around the official 7-Zip command line binary (7zz / 7z).
// All parsing relies on the stable "-slt" (technical) listing format.
class SevenZ
{
public:
    // Locate the 7-Zip executable.  Order:
    //   1. $SEVENZIP_GUI_BINARY
    //   2. configured value in AppSettings
    //   3. the engine bundled with the application
    //      (<prefix>/lib/7zipshell/7zz, next to the binary, AppImage)
    //   4. 7zz, 7z, 7za, 7zr in $PATH
    //   5. /usr/lib/7zip/7z (Ubuntu's wrapper target)
    // The result is cached; call invalidate() after changing settings.
    static QString executable();
    static void invalidate();
    static bool isAvailable();

    // "23.01" style version string, empty when the binary cannot run.
    static QString version();
    static QString versionBanner();       // full first line of `7z`

    // Synchronous listing.  Returns false and fills *error on failure.
    // Intended to be called from a worker thread for large archives.
    // When the archive header is encrypted a password can be supplied;
    // without one 7-Zip would wait for console input, so stdin is always
    // closed to make it fail fast instead of hanging.
    static bool list(const QString &archive, QVector<ArchiveEntry> *entries,
                     QString *error = nullptr, const QString &password = {});

    // Given one volume of a split archive (foo.7z.001 / foo.zip.001 /
    // foo.part1.rar style), return the first volume path, or the input when
    // the file is not a split volume.
    static QString firstVolume(const QString &path);

    // Split volume siblings of the given path (including the given file).
    static QStringList volumes(const QString &path);

    // Formats the GUI offers when creating archives.
    struct FormatInfo {
        QString id;          // "7z", "zip", ...
        QString label;       // "7z", "Zip", "Tar", ...
        bool supportsEncryption = true;
        bool supportsSolid = true;
        bool supportsVolumes = true;
    };
    static QList<FormatInfo> supportedWriteFormats();

    // Short description of the archive type from the file extension
    // (used by the "Type" column and the Properties dialog).
    static QString archiveTypeForExtension(const QString &ext);

    // True when 7-Zip can modify the archive in place (add / delete /
    // rename): 7z, zip, tar and wim.  Multi-volume archives (.001) are
    // read-only for us.
    static bool isModifiable(const QString &archivePath);

private:
    static QString detect();
};
