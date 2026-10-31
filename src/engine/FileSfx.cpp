#include "engine/FileSfx.h"

#include "engine/FileScanner.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QProcess>
#include <QSaveFile>
#include <QTemporaryDir>
#include <QTextStream>

namespace {

// The offset field is padded so that replacing it does not change the
// length of the header - the payload has to start where it says.
const char kOffsetTag[] = "ARCHIVE_OFFSET=\"0000000000\"";

QString headerText(const QString &comment)
{
    QString text;
    QTextStream out(&text);
    out << "#!/bin/sh\n";
    out << "# Self-extracting archive created by 7zipShell\n";
    if (!comment.trimmed().isEmpty()) {
        for (const QString &line :
             comment.split(QLatin1Char('\n'), Qt::SkipEmptyParts))
            out << "# " << line << "\n";
    }
    out << "#\n";
    out << "# Usage: sh " << "{name}.run" << " [output-directory]\n";
    out << kOffsetTag << "\n";
    out << "set -e\n";
    out << "OUT=\"${1:-.}\"\n";
    out << "mkdir -p \"$OUT\"\n";
    out << "tail -c +$((ARCHIVE_OFFSET + 1)) \"$0\" | tar -xzf - -C \"$OUT\"\n";
    out << "echo \"Extracted to $OUT\"\n";
    out << "exit 0\n";
    return text;
}

} // namespace

bool FileSfx::create(const QStringList &paths, const QString &output,
                     QString *error, const QString &comment)
{
    const auto fail = [error](const QString &message) {
        if (error)
            *error = message;
        return false;
    };

    if (paths.isEmpty())
        return fail(tr("Nothing to pack."));

    // tar runs inside the folder that holds the items and gets relative
    // names, so the package stores real files rather than the staging
    // links a temporary tree would produce.
    const QString base = QFileInfo(paths.first()).absolutePath();
    QStringList names;
    for (const QString &path : paths) {
        const QFileInfo info(path);
        if (info.absolutePath() != base)
            return fail(tr(
                "Select items from a single folder to pack them."));
        names.append(info.fileName());
    }

    // Build the payload with tar; gzip keeps the package small and tar/gzip
    // are present on every Linux system.
    QProcess tar;
    tar.setWorkingDirectory(base);
    tar.start(QStringLiteral("tar"),
              QStringList{QStringLiteral("-czf"), QStringLiteral("-")}
                  << names);
    if (!tar.waitForStarted(5000))
        return fail(tr("Cannot start tar."));
    if (!tar.waitForFinished(-1) || tar.exitCode() != 0)
        return fail(tr("tar failed: %1")
                        .arg(QString::fromLocal8Bit(tar.readAllStandardError())));
    const QByteArray payload = tar.readAllStandardOutput();
    if (payload.isEmpty())
        return fail(tr("tar produced no data."));

    // Header with the real payload offset filled in.
    QString header = headerText(comment);
    header.replace(QStringLiteral("{name}.run"),
                   QFileInfo(output).fileName());
    const int offset = header.toUtf8().size();
    header.replace(QString::fromLatin1(kOffsetTag),
                   // The script adds 1: tail -c counts bytes from 1.  The
                   // number is space padded (not zero padded) because POSIX
                   // sh reads a leading zero as octal.
                   QStringLiteral("ARCHIVE_OFFSET=\"%1\"")
                       .arg(offset, 10, 10, QLatin1Char(' ')));
    const QByteArray headerBytes = header.toUtf8();
    if (headerBytes.size() != offset)
        return fail(tr("Internal error building the header."));

    QSaveFile out(output);
    if (!out.open(QIODevice::WriteOnly))
        return fail(out.errorString());
    if (out.write(headerBytes) != headerBytes.size()
        || out.write(payload) != payload.size())
        return fail(out.errorString());
    if (!out.commit())
        return fail(out.errorString());

    // Make it executable: it is meant to be run directly.
    QFile::setPermissions(output,
                          QFile::permissions(output)
                              | QFileDevice::ExeUser
                              | QFileDevice::ExeGroup
                              | QFileDevice::ExeOther);
    return true;
}
