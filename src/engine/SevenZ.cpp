#include "engine/SevenZ.h"
#include "engine/SltParser.h"
#include "app/AppSettings.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QHash>
#include <QProcess>
#include <QRegularExpression>
#include <QSet>
#include <QStandardPaths>

namespace {
QString g_cachedExecutable;
QString g_cachedVersion;
} // namespace

QString SevenZ::detect()
{
    if (const QByteArray env = qgetenv("SEVENZIP_GUI_BINARY"); !env.isEmpty()) {
        const QString candidate = QString::fromLocal8Bit(env);
        if (QFileInfo(candidate).isExecutable())
            return candidate;
    }

    const QString configured = AppSettings::sevenZPath();
    if (!configured.isEmpty() && QFileInfo(configured).isExecutable())
        return configured;

    // Engine bundled with the application (deb installs it next to the
    // program, AppImage keeps it inside the bundle).  It is preferred over
    // whatever happens to be in $PATH so that the shipped 7-Zip version is
    // the one that runs.
    const QString appDir = QCoreApplication::applicationDirPath();
    const QStringList bundled{
        appDir + QStringLiteral("/7zz"),
        appDir + QStringLiteral("/../lib/7zipshell/7zz"),
        appDir + QStringLiteral("/../libexec/7zipShell/7zz"),
        QStringLiteral("/usr/lib/7zipshell/7zz"),
        QStringLiteral("/usr/local/lib/7zipshell/7zz"),
    };
    for (const QString &candidate : bundled) {
        const QFileInfo info(candidate);
        if (info.isExecutable() && info.isFile())
            return info.canonicalFilePath();
    }

    const QStringList names{QStringLiteral("7zz"), QStringLiteral("7z"),
                            QStringLiteral("7za"), QStringLiteral("7zr")};
    for (const QString &name : names) {
        const QString found = QStandardPaths::findExecutable(name);
        if (!found.isEmpty())
            return found;
    }
    // Ubuntu keeps the real binary at /usr/lib/7zip/7z behind a wrapper.
    const QString fallback = QStringLiteral("/usr/lib/7zip/7z");
    if (QFileInfo(fallback).isExecutable())
        return fallback;
    return {};
}

QString SevenZ::executable()
{
    if (g_cachedExecutable.isEmpty())
        g_cachedExecutable = detect();
    return g_cachedExecutable;
}

void SevenZ::invalidate()
{
    g_cachedExecutable.clear();
    g_cachedVersion.clear();
}

bool SevenZ::isAvailable()
{
    return !executable().isEmpty();
}

QString SevenZ::version()
{
    if (!g_cachedVersion.isEmpty())
        return g_cachedVersion;
    const QString exe = executable();
    if (exe.isEmpty())
        return {};

    QProcess proc;
    proc.start(exe, {});
    if (!proc.waitForFinished(3000))
        return {};
    const QString output = QString::fromLocal8Bit(proc.readAllStandardOutput());
    static const QRegularExpression re(
        QStringLiteral("7-Zip[^0-9]*([0-9]+\\.[0-9]+)"));
    const QRegularExpressionMatch match = re.match(output);
    if (match.hasMatch()) {
        g_cachedVersion = match.captured(1);
        return g_cachedVersion;
    }
    return {};
}

QString SevenZ::versionBanner()
{
    const QString exe = executable();
    if (exe.isEmpty())
        return {};
    QProcess proc;
    proc.start(exe, {});
    if (!proc.waitForFinished(3000))
        return {};
    const QString output = QString::fromLocal8Bit(proc.readAllStandardOutput());
    const QStringList lines = output.split(QLatin1Char('\n'));
    return lines.isEmpty() ? QString() : lines.first().trimmed();
}

bool SevenZ::list(const QString &archive, QVector<ArchiveEntry> *entries,
                  QString *error, const QString &password)
{
    entries->clear();
    const QString exe = executable();
    if (exe.isEmpty()) {
        if (error)
            *error = QStringLiteral("7-Zip executable not found");
        return false;
    }
    if (!QFileInfo::exists(archive)) {
        if (error)
            *error = QStringLiteral("Archive does not exist: %1").arg(archive);
        return false;
    }

    QProcess proc;
    QStringList args{QStringLiteral("l"), QStringLiteral("-slt"),
                     QStringLiteral("-ba"), QStringLiteral("-sccUTF-8")};
    if (!password.isEmpty())
        args << QStringLiteral("-p%1").arg(password);
    args << QStringLiteral("--") << archive;

    proc.start(exe, args);
    if (!proc.waitForStarted(5000)) {
        if (error)
            *error = QStringLiteral("Failed to start 7-Zip");
        return false;
    }
    // Never let 7-Zip block on console input (e.g. password prompt).
    proc.closeWriteChannel();

    SltParser parser;
    while (!proc.waitForFinished(50)) {
        parser.feed(proc.readAllStandardOutput());
    }
    parser.feed(proc.readAllStandardOutput());
    parser.finish();

    const int exitCode = proc.exitCode();
    if (proc.exitStatus() != QProcess::NormalExit || exitCode != 0) {
        // Exit code 1 = warnings; the listing may still be usable.
        if (entries->isEmpty() && parser.entryCount() == 0) {
            const QString errText =
                QString::fromLocal8Bit(proc.readAllStandardError()).trimmed();
            if (error) {
                *error = errText.isEmpty()
                             ? QStringLiteral("7-Zip listing failed (exit code %1)")
                                   .arg(exitCode)
                             : errText;
            }
            return false;
        }
    }

    *entries = parser.takeEntries();
    return true;
}

QString SevenZ::firstVolume(const QString &path)
{
    static const QRegularExpression splitRx(
        QStringLiteral("\\.(\\d{3})$"));                 // .001 / .002
    static const QRegularExpression partRx(
        QStringLiteral("\\.part(\\d+)\\.(rar|7z|zip)$"),
        QRegularExpression::CaseInsensitiveOption);      // .part1.rar

    QRegularExpressionMatch m = partRx.match(path);
    if (m.hasMatch()) {
        const QString first = path.left(m.capturedStart(1)) + QLatin1String("1")
                              + path.mid(m.capturedEnd(1));
        if (QFileInfo::exists(first))
            return first;
        return path;
    }

    m = splitRx.match(path);
    if (m.hasMatch() && m.captured(1) != QLatin1String("001")) {
        const QString first = path.left(m.capturedStart(1)) + QLatin1String("001");
        if (QFileInfo::exists(first))
            return first;
    }
    return path;
}

QStringList SevenZ::volumes(const QString &path)
{
    QStringList result;
    const QString first = firstVolume(path);
    const QFileInfo info(first);
    if (!info.exists())
        return result;

    static const QRegularExpression splitRx(QStringLiteral("\\.\\d{3}$"));
    if (splitRx.match(first).hasMatch()) {
        const QString base = first.left(first.size() - 3);
        for (int i = 1; i < 1000; ++i) {
            const QString candidate =
                base + QStringLiteral("%1").arg(i, 3, 10, QLatin1Char('0'));
            if (!QFileInfo::exists(candidate))
                break;
            result.append(candidate);
        }
        return result;
    }

    static const QRegularExpression partRx(
        QStringLiteral("\\.part(\\d+)\\.(rar|7z|zip)$"),
        QRegularExpression::CaseInsensitiveOption);
    const QRegularExpressionMatch m = partRx.match(first);
    if (m.hasMatch()) {
        const QString prefix = first.left(m.capturedStart(1));
        const QString suffix = first.mid(m.capturedEnd(1));
        for (int i = 1; i < 1000; ++i) {
            const QString candidate = prefix + QString::number(i) + suffix;
            if (!QFileInfo::exists(candidate))
                break;
            result.append(candidate);
        }
        return result;
    }

    result.append(first);
    return result;
}

QList<SevenZ::FormatInfo> SevenZ::supportedWriteFormats(){
    return {
        {QStringLiteral("7z"), QStringLiteral("7z"), true, true, true},
        {QStringLiteral("zip"), QStringLiteral("Zip"), true, false, true},
        {QStringLiteral("tar"), QStringLiteral("Tar"), false, false, false},
        {QStringLiteral("wim"), QStringLiteral("Wim"), false, false, false},
        {QStringLiteral("gzip"), QStringLiteral("GZip"), false, false, false},
        {QStringLiteral("bzip2"), QStringLiteral("BZip2"), false, false, false},
        {QStringLiteral("xz"), QStringLiteral("XZ"), false, false, false},
    };
}

QString SevenZ::archiveTypeForExtension(const QString &ext)
{
    static const QHash<QString, QString> map = {
        {QStringLiteral("7z"), QStringLiteral("7z archive")},
        {QStringLiteral("zip"), QStringLiteral("Zip archive")},
        {QStringLiteral("rar"), QStringLiteral("Rar archive")},
        {QStringLiteral("tar"), QStringLiteral("Tar archive")},
        {QStringLiteral("gz"), QStringLiteral("GZip archive")},
        {QStringLiteral("tgz"), QStringLiteral("GZip archive")},
        {QStringLiteral("bz2"), QStringLiteral("BZip2 archive")},
        {QStringLiteral("xz"), QStringLiteral("XZ archive")},
        {QStringLiteral("lzma"), QStringLiteral("LZMA archive")},
        {QStringLiteral("lz4"), QStringLiteral("LZ4 archive")},
        {QStringLiteral("zst"), QStringLiteral("ZStd archive")},
        {QStringLiteral("cab"), QStringLiteral("Cab archive")},
        {QStringLiteral("iso"), QStringLiteral("Iso image")},
        {QStringLiteral("wim"), QStringLiteral("Wim archive")},
        {QStringLiteral("7z.001"), QStringLiteral("7z archive")},
        {QStringLiteral("001"), QStringLiteral("Split archive")},
    };
    return map.value(ext.toLower());
}

bool SevenZ::isModifiable(const QString &archivePath)
{
    static const QRegularExpression volumeRx(QStringLiteral("\\.\\d{3}$"));
    if (volumeRx.match(archivePath).hasMatch())
        return false;                      // split volumes: read only

    const QString ext = QFileInfo(archivePath).suffix().toLower();
    return ext == QLatin1String("7z") || ext == QLatin1String("zip")
        || ext == QLatin1String("tar") || ext == QLatin1String("wim");
}
