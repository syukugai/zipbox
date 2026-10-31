#pragma once

#include <QList>
#include <QObject>
#include <QPair>
#include <QProcess>
#include <QStringList>

#include <memory>

// Runs one 7-Zip operation (compress / extract / test) asynchronously and
// translates the console output into Qt signals.
//
// Progress lines come from `-bsp1` (progress to stdout) and look like:
//   "  35%  12 + folder\file.txt"   (compressing, + = added)
//   "  35%   3 - folder\file.txt"   (extracting / testing, - = processed)
// 7-Zip does not terminate them with a newline: it erases the previous one
// with backspaces and redraws, so the parser keeps a "current line" and
// reports progress after every chunk.
// Everything else is forwarded verbatim through logLine().
class ArchiveJob : public QObject
{
    Q_OBJECT
public:
    enum class Type { Compress, Extract, Test, Delete, Rename };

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
        QString wordSize;           // PPMd order, e.g. "64", empty = default
        int threads = 0;            // 0 = 7-Zip default
        bool solid = true;          // -ms=on/off
        QString volumeSize;         // e.g. "100m", empty = no split
        QString excludes;           // newline separated exclude masks

        // Update mode of the Add dialog, mirroring the Windows combo:
        //   "a"       : Add and replace files (default)
        //   "u"       : Update and add files
        //   "freshen" : Freshen existing files only
        //   "sync"    : Synchronize (also delete files missing on disk)
        QString updateMode = QStringLiteral("a");

        // Delete the source files once they are stored (-sdel).
        bool deleteAfterCompress = false;

        // Memory usage limit for compressing/decompressing, e.g. "4g"
        // (-mmemuse=).  Empty = no limit.
        QString memoryLimit;

        // How the given paths are stored in the archive:
        //   ""        : full paths as given (7-Zip default)
        //   "none"    : only file names, folders are dropped
        //   "absolute": fully qualified paths (-spf)
        QString pathMode;

        // Extra switches passed to 7-Zip verbatim ("Parameters" field of
        // the Add dialog), e.g. "-mf=BCJ2 -mmt=2".
        QString extraParams;

        // Compress into an existing archive (7z a): the format, solid mode
        // and volume size come from the archive, so they are not passed.
        bool append = false;

        // Base directory for the (relative) item names.  Needed to store
        // new entries inside a subfolder of an archive.
        QString workingDir;

        // Where 7-Zip keeps the temporary files of an update (-w).
        // Empty = the engine default.
        QString workDir;

        // Rename: pairs of old -> new paths inside the archive.
        QList<QPair<QString, QString>> renames;

        // Keeps temporary resources (e.g. the temp tree used to add files to
        // an archive subfolder) alive until the job and any retry are done.
        std::shared_ptr<void> keepAlive;

        // Extract
        QString outputDir;
        QString overwriteMode = QStringLiteral("a");  // a=Overwrite, s=Skip,
                                                      // t=autoRename, u=rename
        bool restorePaths = true;   // -x vs -e
        QString includeMask;        // empty = all

        // -spe: drop the root folder when the archive has a single root
        // folder with the same name as the output folder.
        bool eliminateRootDuplication = false;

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

    // Public for tests: feeds one raw console chunk exactly as it would
    // arrive from QProcess, emitting progress() for the line being drawn.
    void feedConsoleOutput(const QString &chunk);

signals:
    void progress(int percent, const QString &currentFile);
    void logLine(const QString &line);
    void finished(bool ok, int exitCode, const QString &message);

private:
    void onReadyReadStdout();
    void onReadyReadStderr();
    void onFinished(int exitCode, QProcess::ExitStatus status);

    void handleLogLine(const QString &line);
    bool parseProgressLine(const QString &line);
    QStringList buildArguments() const;

    Request m_request;
    QProcess *m_process = nullptr;
    QString m_line;                 // line currently being written/redrawn
    QString m_lastError;            // first "ERROR: ..." line, if any
    int m_percent = -1;
    QString m_progressFile;         // last reported file, for de-duplication
    bool m_cancelled = false;
};
