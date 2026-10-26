#pragma once

#include <QObject>
#include <QProcess>
#include <QStringList>

// Runs one 7-Zip operation (compress / extract / test) asynchronously and
// translates the console output into Qt signals.
//
// Progress lines come from `-bsp1` (progress to stdout) and look like:
//   "  35%  12 + folder\file.txt"
// Everything else is forwarded verbatim through logLine().
class ArchiveJob : public QObject
{
    Q_OBJECT
public:
    enum class Type { Compress, Extract, Test };

    struct Request {
        Type type = Type::Extract;

        // Common
        QString archive;
        QStringList items;          // files to compress / entries to extract
        QString password;
        bool encryptNames = false;  // -mhe=on
        bool assumeYes = true;      // -y

        // Compress
        QString format = QStringLiteral("7z");
        int level = 5;              // 0..9  (0 = store)
        QString method;             // empty = format default ("LZMA2")
        QString dictionarySize;     // e.g. "64m", empty = default
        int threads = 0;            // 0 = 7-Zip default
        bool solid = true;          // -ms=on/off
        QString volumeSize;         // e.g. "100m", empty = no split
        QString excludes;           // newline separated exclude masks

        // Extract
        QString outputDir;
        QString overwriteMode = QStringLiteral("a");  // a=Overwrite, s=Skip,
                                                      // t=autoRename, u=rename
        bool restorePaths = true;   // -x vs -e
        QString includeMask;        // empty = all

        // Test
        QString listFile;           // optional @listfile with entry names
    };

    explicit ArchiveJob(QObject *parent = nullptr);

    void start(const Request &request);
    void cancel();
    bool isRunning() const { return m_process != nullptr; }

    Type type() const { return m_request.type; }
    const Request &request() const { return m_request; }

    // Command line actually executed (password masked), for logging.
    QString commandLine() const;

    // True once cancel() killed the running process; lets callers tell a
    // user cancellation apart from a real failure.
    bool wasCancelled() const { return m_cancelled; }

    // Turns 7-Zip's console output (backspace based progress refresh, CR
    // overwriting) into clean printable text.  Public for tests.
    static QString sanitizeLine(const QString &line);

signals:
    void progress(int percent, const QString &currentFile);
    void logLine(const QString &line);
    void finished(bool ok, int exitCode, const QString &message);

private:
    void onReadyReadStdout();
    void onReadyReadStderr();
    void onFinished(int exitCode, QProcess::ExitStatus status);
    void parseProgressLine(const QString &line);
    QStringList buildArguments() const;

    Request m_request;
    QProcess *m_process = nullptr;
    QString m_pending;              // partial line awaiting its newline
    QString m_lastError;            // first "ERROR: ..." line, if any
    int m_percent = -1;
    bool m_cancelled = false;
};
