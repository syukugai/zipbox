#include "engine/ArchiveJob.h"
#include "engine/SevenZ.h"

#include <QFileInfo>
#include <QRegularExpression>

ArchiveJob::ArchiveJob(QObject *parent)
    : QObject(parent)
{
}

void ArchiveJob::start(const Request &request)
{
    if (m_process)
        return;
    m_request = request;
    m_cancelled = false;
    m_percent = -1;
    m_progressFile.clear();
    m_line.clear();
    m_lastError.clear();

    auto *proc = new QProcess(this);
    m_process = proc;
    proc->setProcessChannelMode(QProcess::SeparateChannels);
    if (!request.workingDir.isEmpty())
        proc->setWorkingDirectory(request.workingDir);

    connect(proc, &QProcess::readyReadStandardOutput,
            this, &ArchiveJob::onReadyReadStdout);
    connect(proc, &QProcess::readyReadStandardError,
            this, &ArchiveJob::onReadyReadStderr);
    connect(proc, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished),
            this, &ArchiveJob::onFinished);

    const QString exe = SevenZ::executable();
    if (exe.isEmpty()) {
        emit finished(false, -1, tr("Failed to start 7-Zip."));
        return;
    }
    const QStringList args = buildArguments();
    proc->start(exe, args);
    if (!proc->waitForStarted(5000)) {
        m_process = nullptr;
        proc->deleteLater();
        emit finished(false, -1, tr("Failed to start 7-Zip."));
        return;
    }
    // Never let 7-Zip block on console input (password prompt).
    proc->closeWriteChannel();
    emit logLine(commandLine());
}

void ArchiveJob::cancel()
{
    if (!m_process)
        return;
    m_cancelled = true;
    m_process->kill();
}

QString ArchiveJob::commandLine() const
{
    QStringList shown = buildArguments();
    for (int i = 0; i < shown.size(); ++i) {
        if (shown[i].startsWith(QLatin1String("-p")) && shown[i].size() > 2)
            shown[i] = QLatin1String("-p***");
    }
    return QStringLiteral("%1 %2")
        .arg(SevenZ::executable(), shown.join(QLatin1Char(' ')));
}

QStringList ArchiveJob::buildArguments() const
{
    QStringList args;
    const Request &r = m_request;

    switch (r.type) {
    case Type::Compress: {
        // Windows 7-Zip maps the "Update mode" combo onto the command and
        // the -u option set (see 7-Zip "Update options" documentation).
        if (r.updateMode == QLatin1String("u")) {
            args << QStringLiteral("u");
        } else {
            args << QStringLiteral("a");
            if (r.updateMode == QLatin1String("freshen"))
                args << QStringLiteral("-up1q1r0x1y2z1w2");
            else if (r.updateMode == QLatin1String("sync"))
                args << QStringLiteral("-up1q0r2x1y2z1w2");
        }
        // Adding to an existing archive keeps its format, solid mode and
        // volume layout; only compression parameters are applied.
        if (!r.append) {
            args << QStringLiteral("-t%1").arg(r.format);
            if (r.format == QLatin1String("7z"))
                args << (r.solid ? QStringLiteral("-ms=on")
                                 : QStringLiteral("-ms=off"));
            if (!r.volumeSize.isEmpty())
                args << QStringLiteral("-v%1").arg(r.volumeSize);
        }
        args << QStringLiteral("-mx=%1").arg(qBound(0, r.level, 9));
        // Method and its parameters.  7-Zip rejects "-md" for methods without
        // a dictionary and takes PPMd's parameters inline instead.
        const QString method = r.method.trimmed();
        const QString dictionary = r.dictionarySize.trimmed();
        const QString word = r.wordSize.trimmed();
        if (method.compare(QLatin1String("PPMd"), Qt::CaseInsensitive) == 0) {
            QString spec = QStringLiteral("PPMd");
            if (!dictionary.isEmpty())
                spec += QStringLiteral(":mem=") + dictionary;
            if (!word.isEmpty())
                spec += QStringLiteral(":o=") + word;
            args << QStringLiteral("-mm=%1").arg(spec);
        } else {
            // Method the archive actually uses (the format default when the
            // request does not name one).
            QString effective = method;
            if (effective.isEmpty()) {
                if (r.format == QLatin1String("zip")
                    || r.format == QLatin1String("gzip"))
                    effective = QStringLiteral("Deflate");
                else if (r.format == QLatin1String("bzip2"))
                    effective = QStringLiteral("BZip2");
                else if (r.format == QLatin1String("tar")
                         || r.format == QLatin1String("wim"))
                    effective = QStringLiteral("Copy");
                else
                    effective = QStringLiteral("LZMA2");
            }
            if (!method.isEmpty())
                args << QStringLiteral("-mm=%1").arg(method);
            const QString upper = effective.toUpper();
            const bool hasDictionary = upper == QLatin1String("LZMA")
                                       || upper == QLatin1String("LZMA2")
                                       || upper == QLatin1String("BZIP2");
            if (hasDictionary && !dictionary.isEmpty())
                args << QStringLiteral("-md=%1").arg(dictionary);
        }
        if (r.threads > 0)
            args << QStringLiteral("-mmt=%1").arg(r.threads);
        if (!r.memoryLimit.trimmed().isEmpty())
            args << QStringLiteral("-mmemuse=%1").arg(r.memoryLimit.trimmed());
        if (r.pathMode == QLatin1String("absolute"))
            args << QStringLiteral("-spf");
        if (r.deleteAfterCompress)
            args << QStringLiteral("-sdel");
        if (!r.password.isEmpty()) {
            args << QStringLiteral("-p%1").arg(r.password);
            if (r.encryptNames)
                args << QStringLiteral("-mhe=on");
        }
        if (!r.excludes.trimmed().isEmpty()) {
            const QStringList masks =
                r.excludes.split(QLatin1Char('\n'), Qt::SkipEmptyParts);
            for (const QString &mask : masks)
                args << QStringLiteral("-xr!%1").arg(mask.trimmed());
        }
        break;
    }
    case Type::Extract: {
        args << (r.restorePaths ? QStringLiteral("x") : QStringLiteral("e"));
        args << QStringLiteral("-o%1").arg(r.outputDir);
        args << QStringLiteral("-ao%1").arg(r.overwriteMode);
        if (r.eliminateRootDuplication)
            args << QStringLiteral("-spe");
        if (!r.password.isEmpty())
            args << QStringLiteral("-p%1").arg(r.password);
        if (!r.includeMask.trimmed().isEmpty()) {
            const QStringList masks =
                r.includeMask.split(QLatin1Char('\n'), Qt::SkipEmptyParts);
            for (const QString &mask : masks)
                args << QStringLiteral("-ir!%1").arg(mask.trimmed());
        }
        break;
    }
    case Type::Test: {
        args << QStringLiteral("t");
        if (!r.password.isEmpty())
            args << QStringLiteral("-p%1").arg(r.password);
        break;
    }
    case Type::Delete: {
        args << QStringLiteral("d");
        if (!r.password.isEmpty())
            args << QStringLiteral("-p%1").arg(r.password);
        break;
    }
    case Type::Rename: {
        args << QStringLiteral("rn");
        if (!r.password.isEmpty())
            args << QStringLiteral("-p%1").arg(r.password);
        break;
    }
    }

    // Free-form "Parameters" from the Add dialog, one token per switch.
    if (!r.extraParams.trimmed().isEmpty()) {
        const QStringList tokens =
            r.extraParams.split(QRegularExpression(QStringLiteral("\\s+")),
                                Qt::SkipEmptyParts);
        for (const QString &token : tokens)
            args << token;
    }

    if (!r.workDir.isEmpty()) {
        // A single space means "system temporary directory": 7-Zip reads
        // an empty -w path that way.
        args << (r.workDir == QLatin1String(" ")
                     ? QStringLiteral("-w")
                     : QStringLiteral("-w%1").arg(r.workDir));
    }

    if (r.assumeYes)
        args << QStringLiteral("-y");
    args << QStringLiteral("-bsp1");   // progress to stdout
    args << QStringLiteral("-bso1");   // status to stdout
    args << QStringLiteral("-bse1");   // errors to stdout

    if (!r.listFile.isEmpty())
        args << QStringLiteral("@%1").arg(r.listFile);

    args << QStringLiteral("--") << r.archive;
    switch (r.type) {
    case Type::Compress:
    case Type::Extract:
    case Type::Delete:
        for (const QString &item : r.items)
            args << item;
        break;
    case Type::Rename:
        for (const auto &pair : r.renames) {
            args << pair.first << pair.second;
        }
        break;
    case Type::Test:
        break;
    }
    return args;
}

QString ArchiveJob::sanitizeLine(const QString &line)
{
    QString out;
    out.reserve(line.size());
    for (const QChar ch : line) {
        const char c = ch.toLatin1();
        if (c == '\b') {                 // backspace: drop the previous glyph
            if (!out.isEmpty())
                out.chop(1);
        } else if (c == '\r') {          // carriage return: restart the line
            out.clear();
        } else if (ch.category() == QChar::Other_Control) {
            continue;                    // other control noise
        } else {
            out.append(ch);
        }
    }
    return out.trimmed();
}

void ArchiveJob::onReadyReadStdout()
{
    feedConsoleOutput(QString::fromUtf8(m_process->readAllStandardOutput()));
}

void ArchiveJob::feedConsoleOutput(const QString &chunk)
{
    for (const QChar ch : chunk) {
        const ushort u = ch.unicode();
        if (u == u'\n') {
            handleLogLine(m_line.trimmed());
            m_line.clear();
        } else if (u == u'\r') {
            m_line.clear();                 // progress redrawn in place
        } else if (u == u'\b') {
            if (!m_line.isEmpty())
                m_line.chop(1);             // erase the previous glyph
        } else if (ch.category() == QChar::Other_Control) {
            continue;
        } else {
            m_line.append(ch);
        }
    }
    // 7-Zip writes progress without a newline (it erases and redraws), so
    // the in-progress line already holds the newest percentage.
    parseProgressLine(m_line.trimmed());
}

void ArchiveJob::handleLogLine(const QString &line)
{
    if (line.isEmpty())
        return;
    if (m_lastError.isEmpty() && line.startsWith(QLatin1String("ERROR:")))
        m_lastError = line;
    parseProgressLine(line);
    emit logLine(line);
}

void ArchiveJob::onReadyReadStderr()
{
    const QString chunk = QString::fromUtf8(m_process->readAllStandardError());
    for (const QString &raw : chunk.split(QLatin1Char('\n'), Qt::SkipEmptyParts))
        handleLogLine(sanitizeLine(raw));
}

bool ArchiveJob::parseProgressLine(const QString &line)
{
    // "  35%  12 + path" while adding, "  35%   3 - path" while extracting.
    static const QRegularExpression progressRx(
        QStringLiteral("^\\s*(\\d{1,3})%\\s+(\\d+)\\s*([+-]?)\\s*(.*)$"));
    const QRegularExpressionMatch m = progressRx.match(line);
    if (!m.hasMatch())
        return false;
    const int percent = m.captured(1).toInt();
    const QString file = m.captured(4).trimmed();
    if (percent != m_percent || file != m_progressFile) {
        m_percent = percent;
        m_progressFile = file;
        emit progress(percent, file);
    }
    return true;
}

void ArchiveJob::onFinished(int exitCode, QProcess::ExitStatus status)
{
    if (!m_process)
        return;
    // Drain the remaining buffered output.
    feedConsoleOutput(QString::fromUtf8(m_process->readAllStandardOutput()));
    handleLogLine(m_line.trimmed());
    m_line.clear();
    const QString errChunk = QString::fromUtf8(m_process->readAllStandardError());
    for (const QString &raw : errChunk.split(QLatin1Char('\n'), Qt::SkipEmptyParts))
        handleLogLine(sanitizeLine(raw));

    QString message;
    bool ok = (status == QProcess::NormalExit) && (exitCode == 0);
    if (m_cancelled) {
        ok = false;
        message = tr("Operation cancelled.");
    } else if (status == QProcess::CrashExit) {
        message = tr("7-Zip terminated unexpectedly.");
    } else if (exitCode == 1) {
        ok = true;
        message = tr("Finished with warnings.");
    } else if (exitCode == 2) {
        message = m_lastError.isEmpty() ? tr("Fatal error.")
                                        : m_lastError;
    } else if (exitCode == 7) {
        message = tr("Command line error.");
    } else if (exitCode == 8) {
        message = tr("Not enough memory.");
    } else if (exitCode == 255) {
        message = m_lastError.isEmpty() ? tr("Operation cancelled.")
                                        : m_lastError;
    } else if (!ok) {
        message = m_lastError.isEmpty()
                      ? tr("7-Zip exited with code %1.").arg(exitCode)
                      : m_lastError;
    } else {
        message = tr("Operation completed successfully.");
    }

    QProcess *proc = m_process;
    m_process = nullptr;
    proc->deleteLater();
    emit finished(ok, exitCode, message);
}
