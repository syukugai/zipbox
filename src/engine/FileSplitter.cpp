#include "engine/FileSplitter.h"

#include <QCoreApplication>
#include <QFile>
#include <QFileInfo>
#include <QRegularExpression>

namespace {
constexpr qint64 kChunk = 1024 * 1024;

QString tr(const char *text)
{
    return QCoreApplication::translate("FileSplitter", text);
}
}

QString FileSplitter::baseNameFor(const QString &firstVolume)
{
    if (!firstVolume.endsWith(QLatin1String(".001")))
        return {};
    return firstVolume.left(firstVolume.size() - 4);
}

qint64 FileSplitter::parseSize(const QString &text)
{
    static const QRegularExpression re(
        QStringLiteral("^\\s*([0-9]+(?:\\.[0-9]+)?)\\s*([kKmMgGtT]?)[bB]?\\s*$"));
    const QRegularExpressionMatch m = re.match(text);
    if (!m.hasMatch())
        return 0;

    double value = m.captured(1).toDouble();
    const QString unit = m.captured(2).toUpper();
    if (unit == QLatin1String("K"))
        value *= 1024.0;
    else if (unit == QLatin1String("M"))
        value *= 1024.0 * 1024.0;
    else if (unit == QLatin1String("G"))
        value *= 1024.0 * 1024.0 * 1024.0;
    else if (unit == QLatin1String("T"))
        value *= 1024.0 * 1024.0 * 1024.0 * 1024.0;
    if (value < 1.0)
        return 0;
    return static_cast<qint64>(value);
}

QStringList FileSplitter::split(const QString &path, qint64 volumeBytes,
                                QString *error, const ProgressFn &progress)
{
    const auto fail = [error](const QString &message) {
        if (error)
            *error = message;
        return QStringList();
    };

    if (volumeBytes <= 0)
        return fail(tr("Invalid volume size"));
    const QFileInfo info(path);
    if (!info.isFile())
        return fail(tr("Not a file: %1").arg(path));
    if (info.size() == 0)
        return fail(tr("The file is empty"));

    QFile in(path);
    if (!in.open(QIODevice::ReadOnly))
        return fail(in.errorString());

    const qint64 total = info.size();
    QStringList volumes;
    qint64 done = 0;
    int index = 1;
    QByteArray buffer(kChunk, '\0');

    while (done < total) {
        const QString volumePath =
            QStringLiteral("%1.%2").arg(path, QString::number(index).rightJustified(3, QLatin1Char('0')));
        QFile out(volumePath);
        if (!out.open(QIODevice::WriteOnly | QIODevice::Truncate))
            return fail(out.errorString());

        qint64 left = qMin(volumeBytes, total - done);
        while (left > 0) {
            const qint64 want = qMin<qint64>(kChunk, left);
            const qint64 got = in.read(buffer.data(), want);
            if (got <= 0)
                return fail(in.errorString().isEmpty()
                                ? QStringLiteral("Unexpected end of file")
                                : in.errorString());
            if (out.write(buffer.constData(), got) != got)
                return fail(out.errorString());
            left -= got;
            done += got;
            if (progress && !progress(done, total)) {
                out.close();
                out.remove();
                for (const QString &volume : volumes)
                    QFile::remove(volume);
                return fail(tr("Cancelled"));
            }
        }
        out.close();
        volumes.append(volumePath);
        ++index;
    }
    return volumes;
}

bool FileSplitter::combine(const QString &firstVolume, const QString &outputPath,
                           QString *error, const ProgressFn &progress)
{
    const auto fail = [error](const QString &message) {
        if (error)
            *error = message;
        return false;
    };

    const QString base = baseNameFor(firstVolume);
    if (base.isEmpty())
        return fail(tr("The first volume must end with .001"));

    QStringList volumes;
    qint64 total = 0;
    for (int i = 1; i <= 999; ++i) {
        const QString candidate = QStringLiteral("%1.%2").arg(
            base, QString::number(i).rightJustified(3, QLatin1Char('0')));
        if (!QFileInfo::exists(candidate))
            break;
        volumes.append(candidate);
        total += QFileInfo(candidate).size();
    }
    if (volumes.isEmpty())
        return fail(tr("No volumes found"));

    // Refuse to silently combine a truncated set when later volumes exist.
    for (int i = volumes.size() + 1; i <= 999; ++i) {
        const QString candidate = QStringLiteral("%1.%2").arg(
            base, QString::number(i).rightJustified(3, QLatin1Char('0')));
        if (QFileInfo::exists(candidate))
            return fail(tr("Missing volume: %1").arg(
                QStringLiteral("%1.%2").arg(
                    base, QString::number(volumes.size() + 1)
                              .rightJustified(3, QLatin1Char('0')))));
    }

    QFile out(outputPath);
    if (!out.open(QIODevice::WriteOnly | QIODevice::Truncate))
        return fail(out.errorString());

    qint64 done = 0;
    QByteArray buffer(kChunk, '\0');
    for (const QString &volume : volumes) {
        QFile in(volume);
        if (!in.open(QIODevice::ReadOnly)) {
            out.close();
            out.remove();
            return fail(in.errorString());
        }
        while (!in.atEnd()) {
            const qint64 got = in.read(buffer.data(), kChunk);
            if (got <= 0)
                break;
            if (out.write(buffer.constData(), got) != got) {
                out.close();
                out.remove();
                return fail(out.errorString());
            }
            done += got;
            if (progress && !progress(done, total)) {
                out.close();
                out.remove();
                return fail(tr("Cancelled"));
            }
        }
    }
    out.close();
    return true;
}
