#pragma once

#include <QString>
#include <QStringList>

#include <functional>

// Raw byte level split / combine, the Linux counterpart of the 7-Zip File
// Manager commands "Split File..." and "Combine Files...".  No archive is
// created: the bytes are simply cut into <name>.001, <name>.002, ... so any
// file can be transported in pieces and joined again losslessly.
class FileSplitter
{
public:
    // Called with (done, total) bytes; return false to cancel.
    using ProgressFn = std::function<bool(qint64 done, qint64 total)>;

    // Split `path` into volumes of `volumeBytes` each.  Existing volume files
    // are overwritten.  Returns the created volumes (empty on failure).
    static QStringList split(const QString &path, qint64 volumeBytes,
                             QString *error = nullptr,
                             const ProgressFn &progress = {});

    // Join `firstVolume` (.001) and its following siblings into
    // `outputPath`.  Missing intermediate volumes are an error.
    static bool combine(const QString &firstVolume, const QString &outputPath,
                        QString *error = nullptr,
                        const ProgressFn &progress = {});

    // "<path>.001" -> "<path>" (empty when the name does not end in .001).
    static QString baseNameFor(const QString &firstVolume);

    // Parse a user supplied volume size ("100m", "1g", "700000000").
    // Returns 0 when the text is not a valid size.
    static qint64 parseSize(const QString &text);
};
