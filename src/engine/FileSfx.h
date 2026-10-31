#pragma once

#include <QCoreApplication>
#include <QString>
#include <QStringList>

// Builds a self-extracting package for Linux: a shell script header with a
// compressed payload appended, so it runs on any machine with /bin/sh and
// tar - no 7-Zip installation required.  This is the counterpart of the
// Windows 7-Zip SFX module (7zS.sfx), which produces a .exe.
class FileSfx
{
    Q_DECLARE_TR_FUNCTIONS(FileSfx)

public:
    // Pack `paths` (files and folders) into `output` (a .run file).
    // Returns false and fills *error on failure.
    static bool create(const QStringList &paths, const QString &output,
                       QString *error = nullptr,
                       const QString &comment = QString());
};
