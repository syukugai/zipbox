#include "engine/ArchiveJob.h"
#include "engine/SevenZ.h"
#include "engine/SltParser.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

// End to end exercise of the 7-Zip engine layer:
//   compress -> list -> test -> extract -> verify contents.
class TestArchiveJob : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase();
    void sanitizeConsoleOutput();
    void streamedProgressIsReported();
    void compressListExtractRoundTrip();
    void compressWithPassword();
    void splitVolumeRoundTrip();
    void archiveUpdateOperations();
    void compressUpdateModes();
    void compressionMethodSelection();
    void extraSwitchesReachTheEngine();
    void deleteSourceAfterCompression();

private:
    bool runJob(ArchiveJob::Request request, QString *message = nullptr);
    QTemporaryDir *m_sourceDir = nullptr;
};

void TestArchiveJob::initTestCase()
{
    QVERIFY2(SevenZ::isAvailable(), "7-Zip binary not found on this system");

    m_sourceDir = new QTemporaryDir;
    QVERIFY(m_sourceDir->isValid());
    QDir dir(m_sourceDir->path());
    QVERIFY(dir.mkpath(QStringLiteral("sub")));
    QFile hello(dir.filePath(QStringLiteral("hello.txt")));
    QVERIFY(hello.open(QIODevice::WriteOnly));
    hello.write("hello 7z-gui\n");
    hello.close();
    QFile deep(dir.filePath(QStringLiteral("sub/中文 文件.bin")));
    QVERIFY(deep.open(QIODevice::WriteOnly));
    deep.write(QByteArray(256, 'x'));
    deep.close();
}

bool TestArchiveJob::runJob(ArchiveJob::Request request, QString *message)
{
    ArchiveJob job;
    QSignalSpy finishedSpy(&job, &ArchiveJob::finished);
    job.start(request);
    if (!finishedSpy.wait(120000))
        return false;

    const QList<QVariant> args = finishedSpy.takeFirst();
    if (message)
        *message = args.at(2).toString();
    return args.at(0).toBool();
}

void TestArchiveJob::sanitizeConsoleOutput()
{
    // 7-Zip refreshes progress with backspaces: "0M Scan" + BS run.
    QCOMPARE(ArchiveJob::sanitizeLine(QStringLiteral("0M Scan")),
             QStringLiteral("0M"));
    QCOMPARE(ArchiveJob::sanitizeLine(QStringLiteral("0%") + QString(2, QChar(8)) + QStringLiteral("1 file, 254 bytes")),
             QStringLiteral("1 file, 254 bytes"));

    // CR restarts the line (in place update).
    QCOMPARE(ArchiveJob::sanitizeLine(QStringLiteral("old text\rnew text")),
             QStringLiteral("new text"));

    // Backspace never underflows; other control chars are dropped.
    QCOMPARE(ArchiveJob::sanitizeLine(QStringLiteral("ERROR: boom")),
             QStringLiteral("ERROR: boom"));
    QCOMPARE(ArchiveJob::sanitizeLine(QStringLiteral("a") + QChar(9) + QStringLiteral("b") + QChar(1) + QStringLiteral("c")),
             QStringLiteral("abc"));

    // Normal text with unicode survives untouched.
    QCOMPARE(ArchiveJob::sanitizeLine(QStringLiteral("\u89e3\u538b \u4e2d\u6587 \u6587\u4ef6.txt")),
             QStringLiteral("\u89e3\u538b \u4e2d\u6587 \u6587\u4ef6.txt"));
}

void TestArchiveJob::streamedProgressIsReported()
{
    ArchiveJob job;
    QSignalSpy progressSpy(&job, &ArchiveJob::progress);

    // 7-Zip redraws the progress line without a newline: every update first
    // erases the previous text with backspaces, then writes the new text.
    const QString first = QStringLiteral("  8% 1 - a/b.txt");
    const QString erase = QString(first.size(), QChar('\b'))
                          + QString(first.size(), QLatin1Char(' '))
                          + QString(first.size(), QChar('\b'));

    job.feedConsoleOutput(QStringLiteral("Extracting archive: x.7z\n"));
    job.feedConsoleOutput(first);
    job.feedConsoleOutput(erase + QStringLiteral(" 45% 2 - a/c.txt"));
    job.feedConsoleOutput(erase + QStringLiteral("100% 2 - a/c.txt") + QLatin1Char('\n'));

    QCOMPARE(progressSpy.count(), 3);
    QCOMPARE(progressSpy.at(0).at(0).toInt(), 8);
    QCOMPARE(progressSpy.at(0).at(1).toString(), QStringLiteral("a/b.txt"));
    QCOMPARE(progressSpy.at(1).at(0).toInt(), 45);
    QCOMPARE(progressSpy.at(1).at(1).toString(), QStringLiteral("a/c.txt"));
    QCOMPARE(progressSpy.at(2).at(0).toInt(), 100);

    // Compressing uses '+' instead of '-'; the name must not keep the sign.
    ArchiveJob compressJob;
    QSignalSpy addSpy(&compressJob, &ArchiveJob::progress);
    compressJob.feedConsoleOutput(QStringLiteral("  5% 2 + dir/file.bin"));
    QCOMPARE(addSpy.count(), 1);
    QCOMPARE(addSpy.at(0).at(1).toString(), QStringLiteral("dir/file.bin"));
}

void TestArchiveJob::compressListExtractRoundTrip()
{
    QTemporaryDir workDir;
    QVERIFY(workDir.isValid());

    // --- compress -------------------------------------------------------
    ArchiveJob::Request compress;
    compress.type = ArchiveJob::Type::Compress;
    compress.archive = workDir.filePath(QStringLiteral("out.7z"));
    compress.items = {m_sourceDir->path()};

    QString message;
    QVERIFY2(runJob(compress, &message), qPrintable(message));

    // --- list -----------------------------------------------------------
    QVector<ArchiveEntry> entries;
    QVERIFY(SevenZ::list(compress.archive, &entries));
    QVERIFY(entries.size() >= 3);          // root dir, sub dir, 2 files

    bool sawUnicodeFile = false;
    bool sawNested = false;
    for (const ArchiveEntry &entry : entries) {
        if (entry.name == QStringLiteral("中文 文件.bin") && entry.size == 256)
            sawUnicodeFile = true;
        if (entry.path.endsWith(QStringLiteral("hello.txt")))
            sawNested = true;
    }
    QVERIFY2(sawUnicodeFile, "unicode file missing from listing");
    QVERIFY2(sawNested, "nested file missing from listing");

    // --- test -----------------------------------------------------------
    ArchiveJob::Request test;
    test.type = ArchiveJob::Type::Test;
    test.archive = compress.archive;
    QVERIFY(runJob(test, &message));

    // --- extract --------------------------------------------------------
    QTemporaryDir extractDir;
    QVERIFY(extractDir.isValid());
    ArchiveJob::Request extract;
    extract.type = ArchiveJob::Type::Extract;
    extract.archive = compress.archive;
    extract.outputDir = extractDir.path();
    QVERIFY2(runJob(extract, &message), qPrintable(message));

    // --- verify ---------------------------------------------------------
    const QString baseName = QFileInfo(m_sourceDir->path()).fileName();
    const QString extractedRoot = extractDir.filePath(baseName);
    QFile extracted(extractDir.filePath(baseName + QStringLiteral("/sub/中文 文件.bin")));
    QVERIFY2(extracted.exists(), qPrintable(extracted.fileName()));
    QVERIFY(extracted.open(QIODevice::ReadOnly));
    QCOMPARE(extracted.size(), qint64(256));
    QVERIFY(QFile::exists(extractDir.filePath(baseName + QStringLiteral("/hello.txt"))));
}

void TestArchiveJob::compressWithPassword()
{
    QTemporaryDir workDir;
    QVERIFY(workDir.isValid());

    ArchiveJob::Request compress;
    compress.type = ArchiveJob::Type::Compress;
    compress.archive = workDir.filePath(QStringLiteral("secret.7z"));
    compress.items = {m_sourceDir->path()};
    compress.password = QStringLiteral("hunter2");
    compress.encryptNames = true;

    QString message;
    QVERIFY2(runJob(compress, &message), qPrintable(message));

    // Listing without a password must fail: the header itself is encrypted.
    QVector<ArchiveEntry> entries;
    QString error;
    QVERIFY(!SevenZ::list(compress.archive, &entries, &error));
    QVERIFY(!error.isEmpty());

    // Listing with the password works and hides nothing from us.
    QVERIFY(SevenZ::list(compress.archive, &entries, &error,
                         QStringLiteral("hunter2")));
    QVERIFY(!entries.isEmpty());

    // Extracting with the right password works.
    QTemporaryDir extractDir;
    QVERIFY(extractDir.isValid());
    ArchiveJob::Request extract;
    extract.type = ArchiveJob::Type::Extract;
    extract.archive = compress.archive;
    extract.outputDir = extractDir.path();
    extract.password = QStringLiteral("hunter2");
    QVERIFY2(runJob(extract, &message), qPrintable(message));

    const QString baseName = QFileInfo(m_sourceDir->path()).fileName();
    QVERIFY(QFile::exists(extractDir.filePath(baseName + QStringLiteral("/hello.txt"))));
}

void TestArchiveJob::splitVolumeRoundTrip()
{
    QTemporaryDir workDir;
    QVERIFY(workDir.isValid());

    // A 256-byte payload split into 100 byte volumes must produce 3 files.
    ArchiveJob::Request compress;
    compress.type = ArchiveJob::Type::Compress;
    compress.archive = workDir.filePath(QStringLiteral("split.7z"));
    compress.items = {m_sourceDir->path()};
    compress.volumeSize = QStringLiteral("100");
    compress.level = 0;

    QString message;
    QVERIFY2(runJob(compress, &message), qPrintable(message));

    const QStringList volumes =
        SevenZ::volumes(workDir.filePath(QStringLiteral("split.7z.001")));
    QVERIFY2(volumes.size() >= 2, "expected multiple split volumes");
    QCOMPARE(volumes.first(), workDir.filePath(QStringLiteral("split.7z.001")));

    // Opening any volume resolves to the first one and lists the content.
    QVector<ArchiveEntry> entries;
    QVERIFY(SevenZ::list(SevenZ::firstVolume(volumes.last()), &entries));
    QVERIFY(!entries.isEmpty());
}

// Delete / rename entries and append files (also into an archive subfolder),
// i.e. the operations behind 7-Zip File Manager's archive editing commands.
void TestArchiveJob::archiveUpdateOperations()
{
    QTemporaryDir workDir;
    QVERIFY(workDir.isValid());
    const QString archive = workDir.filePath(QStringLiteral("edit.7z"));
    const QString base = QFileInfo(m_sourceDir->path()).fileName();

    ArchiveJob::Request compress;
    compress.type = ArchiveJob::Type::Compress;
    compress.archive = archive;
    compress.items = {m_sourceDir->path()};
    compress.level = 0;

    QString message;
    QVERIFY2(runJob(compress, &message), qPrintable(message));
    QVERIFY(SevenZ::isModifiable(archive));

    const auto paths = [&archive]() {
        QVector<ArchiveEntry> entries;
        SevenZ::list(archive, &entries);
        QStringList result;
        for (const ArchiveEntry &entry : entries)
            result.append(entry.path);
        return result;
    };

    // --- delete ---------------------------------------------------------
    ArchiveJob::Request del;
    del.type = ArchiveJob::Type::Delete;
    del.archive = archive;
    del.items = {base + QStringLiteral("/hello.txt")};
    QVERIFY2(runJob(del, &message), qPrintable(message));
    QVERIFY(!paths().contains(base + QStringLiteral("/hello.txt")));
    QVERIFY(paths().contains(base + QStringLiteral("/sub/中文 文件.bin")));

    // --- rename a folder (children move with it) ------------------------
    ArchiveJob::Request ren;
    ren.type = ArchiveJob::Type::Rename;
    ren.archive = archive;
    ren.renames.append(qMakePair(base + QStringLiteral("/sub"),
                                 base + QStringLiteral("/renamed")));
    QVERIFY2(runJob(ren, &message), qPrintable(message));
    QVERIFY(paths().contains(base + QStringLiteral("/renamed/中文 文件.bin")));
    QVERIFY(!paths().contains(base + QStringLiteral("/sub")));

    // --- append at the archive root (absolute item -> base name) --------
    ArchiveJob::Request add;
    add.type = ArchiveJob::Type::Compress;
    add.append = true;
    add.archive = archive;
    add.items = {m_sourceDir->path() + QStringLiteral("/hello.txt")};
    QVERIFY2(runJob(add, &message), qPrintable(message));
    QVERIFY(paths().contains(QStringLiteral("hello.txt")));

    // --- append into a subfolder (staged temp tree + working dir) -------
    // The staged path mirrors the folder inside the archive, exactly like
    // MainWindow::appendToArchive() does for a non-root archive folder.
    const QString innerDir = base + QStringLiteral("/renamed");
    QTemporaryDir tree;
    QVERIFY(tree.isValid());
    QVERIFY(QDir(tree.path()).mkpath(innerDir));
    QVERIFY(QFile::link(m_sourceDir->path() + QStringLiteral("/hello.txt"),
                        tree.filePath(innerDir + QStringLiteral("/added.txt"))));

    ArchiveJob::Request addInside;
    addInside.type = ArchiveJob::Type::Compress;
    addInside.append = true;
    addInside.archive = archive;
    addInside.workingDir = tree.path();
    addInside.items = {innerDir + QStringLiteral("/added.txt")};
    QVERIFY2(runJob(addInside, &message), qPrintable(message));
    QVERIFY(paths().contains(base + QStringLiteral("/renamed/added.txt")));

    // --- the updated archive still extracts -----------------------------
    QTemporaryDir out;
    QVERIFY(out.isValid());
    ArchiveJob::Request extract;
    extract.type = ArchiveJob::Type::Extract;
    extract.archive = archive;
    extract.outputDir = out.path();
    QVERIFY2(runJob(extract, &message), qPrintable(message));
    QFile added(out.filePath(base + QStringLiteral("/renamed/added.txt")));
    QVERIFY(added.exists());
    QVERIFY(added.open(QIODevice::ReadOnly));
    QCOMPARE(added.readAll(), QByteArray("hello 7z-gui\n"));
}

namespace {
void writeFile(const QString &path, const QByteArray &content)
{
    QFile file(path);
    if (file.open(QIODevice::WriteOnly | QIODevice::Truncate))
        file.write(content);
}

QStringList archivePaths(const QString &archive)
{
    QVector<ArchiveEntry> entries;
    SevenZ::list(archive, &entries);
    QStringList result;
    for (const ArchiveEntry &entry : entries)
        result.append(entry.path);
    return result;
}

QByteArray readArchiveEntry(const QString &archive, const QString &entry,
                            const QString &outputDir)
{
    ArchiveJob::Request extract;
    extract.type = ArchiveJob::Type::Extract;
    extract.archive = archive;
    extract.items = {entry};
    extract.outputDir = outputDir;
    ArchiveJob job;
    QSignalSpy spy(&job, &ArchiveJob::finished);
    job.start(extract);
    spy.wait(15000);
    QFile file(QDir(outputDir).filePath(entry));
    if (!file.open(QIODevice::ReadOnly))
        return {};
    return file.readAll();
}
} // namespace

// The four update modes of the Add dialog (7-Zip -u option sets):
// freshen must not add new files, synchronize must delete archive entries
// that are missing on disk.
void TestArchiveJob::compressUpdateModes()
{
    QTemporaryDir workDir;
    QVERIFY(workDir.isValid());
    const QString archive = workDir.filePath(QStringLiteral("modes.7z"));

    const QString oldDir = workDir.filePath(QStringLiteral("old"));
    const QString newDir = workDir.filePath(QStringLiteral("new"));
    QVERIFY(QDir().mkpath(oldDir));
    QVERIFY(QDir().mkpath(newDir));
    writeFile(oldDir + QStringLiteral("/keep.txt"), "old\n");
    writeFile(oldDir + QStringLiteral("/gone.txt"), "gone\n");
    writeFile(newDir + QStringLiteral("/keep.txt"), "new\n");
    writeFile(newDir + QStringLiteral("/new.txt"), "new file\n");

    ArchiveJob::Request base;
    base.type = ArchiveJob::Type::Compress;
    base.archive = archive;
    base.items = {oldDir + QStringLiteral("/keep.txt"),
                  oldDir + QStringLiteral("/gone.txt")};
    base.level = 0;

    QString message;
    QVERIFY2(runJob(base, &message), qPrintable(message));
    const QStringList initial = archivePaths(archive);
    QCOMPARE(initial.size(), 2);
    QVERIFY(initial.contains(QStringLiteral("gone.txt")));
    QVERIFY(initial.contains(QStringLiteral("keep.txt")));

    // --- freshen: update keep.txt, do not add new.txt -------------------
    ArchiveJob::Request freshen = base;
    freshen.items = {newDir + QStringLiteral("/keep.txt"),
                     newDir + QStringLiteral("/new.txt")};
    freshen.updateMode = QStringLiteral("freshen");
    QVERIFY2(runJob(freshen, &message), qPrintable(message));

    QStringList paths = archivePaths(archive);
    QVERIFY(paths.contains(QStringLiteral("keep.txt")));
    QVERIFY(!paths.contains(QStringLiteral("new.txt")));
    QVERIFY(paths.contains(QStringLiteral("gone.txt")));

    QTemporaryDir out1;
    QVERIFY(out1.isValid());
    QCOMPARE(readArchiveEntry(archive, QStringLiteral("keep.txt"), out1.path()),
             QByteArray("new\n"));

    // --- synchronize: add new.txt and delete gone.txt -------------------
    // Sync works on the wildcard, so the files of the folder are offered
    // as "*" from inside that folder (exactly like adding a whole folder).
    ArchiveJob::Request sync;
    sync.type = ArchiveJob::Type::Compress;
    sync.archive = archive;
    sync.workingDir = newDir;
    sync.items = {QStringLiteral("*")};
    sync.updateMode = QStringLiteral("sync");
    QVERIFY2(runJob(sync, &message), qPrintable(message));

    paths = archivePaths(archive);
    QVERIFY(paths.contains(QStringLiteral("new.txt")));
    QVERIFY(!paths.contains(QStringLiteral("gone.txt")));

    // --- update and add: like add, but only newer files are replaced ----
    ArchiveJob::Request update = base;
    update.items = {newDir + QStringLiteral("/new.txt")};
    update.updateMode = QStringLiteral("u");
    QVERIFY2(runJob(update, &message), qPrintable(message));
    QVERIFY(archivePaths(archive).contains(QStringLiteral("new.txt")));
}

// -mm and its parameters reach the engine.  This is also a regression test
// for methods that reject "-md" (7-Zip answers E_INVALIDARG there).
void TestArchiveJob::compressionMethodSelection()
{
    QTemporaryDir workDir;
    QVERIFY(workDir.isValid());
    const QString source = workDir.filePath(QStringLiteral("doc.txt"));
    writeFile(source, "some compressible text some compressible text\n");

    const auto methodOf = [&](const QString &archive) {
        QVector<ArchiveEntry> entries;
        if (!SevenZ::list(archive, &entries) || entries.isEmpty())
            return QString();
        return entries.first().method;
    };

    // PPMd keeps its parameters inline: -mm=PPMd:mem=16m:o=4
    {
        ArchiveJob::Request request;
        request.type = ArchiveJob::Type::Compress;
        request.archive = workDir.filePath(QStringLiteral("ppmd.7z"));
        request.items = {source};
        request.level = 5;
        request.method = QStringLiteral("PPMd");
        request.dictionarySize = QStringLiteral("16m");
        request.wordSize = QStringLiteral("4");

        QString message;
        QVERIFY2(runJob(request, &message), qPrintable(message));
        QVERIFY(methodOf(request.archive)
                    .contains(QStringLiteral("PPMD"), Qt::CaseInsensitive));
    }

    // Deflate has no dictionary: passing -md would fail the whole command.
    {
        ArchiveJob::Request request;
        request.type = ArchiveJob::Type::Compress;
        request.archive = workDir.filePath(QStringLiteral("deflate.zip"));
        request.items = {source};
        request.format = QStringLiteral("zip");
        request.method = QStringLiteral("Deflate");
        request.dictionarySize = QStringLiteral("16m");

        QString message;
        QVERIFY2(runJob(request, &message), qPrintable(message));
    }

    // The default method of a format may use a dictionary (7z = LZMA2).
    {
        ArchiveJob::Request request;
        request.type = ArchiveJob::Type::Compress;
        request.archive = workDir.filePath(QStringLiteral("plain.7z"));
        request.items = {source};
        request.dictionarySize = QStringLiteral("8m");

        QString message;
        QVERIFY2(runJob(request, &message), qPrintable(message));
    }
}

// -mmemuse, -spf, -spe and the free-form "Parameters" field must reach the
// engine and change the result, not just the command line.
void TestArchiveJob::extraSwitchesReachTheEngine()
{
    QTemporaryDir workDir;
    QVERIFY(workDir.isValid());

    // Source tree: root/ with root/file.txt
    const QString root = workDir.filePath(QStringLiteral("root"));
    QVERIFY(QDir().mkpath(root));
    writeFile(root + QStringLiteral("/file.txt"), "payload\n");

    // 1) memory limit + free parameters must not break archive creation
    {
        ArchiveJob::Request request;
        request.type = ArchiveJob::Type::Compress;
        request.archive = workDir.filePath(QStringLiteral("limited.7z"));
        request.items = {root};
        request.level = 0;
        request.memoryLimit = QStringLiteral("1g");
        request.extraParams = QStringLiteral("-mmt=1");

        QString message;
        QVERIFY2(runJob(request, &message), qPrintable(message));
    }

    // 2) absolute paths (-spf) keep the full path in the archive
    {
        ArchiveJob::Request request;
        request.type = ArchiveJob::Type::Compress;
        request.archive = workDir.filePath(QStringLiteral("abs.7z"));
        request.items = {root + QStringLiteral("/file.txt")};
        request.level = 0;
        request.pathMode = QStringLiteral("absolute");

        QString message;
        QVERIFY2(runJob(request, &message), qPrintable(message));

        const QStringList paths = archivePaths(request.archive);
        bool absolute = false;
        for (const QString &path : paths)
            if (path.contains(QStringLiteral("root/file.txt")))
                absolute = true;
        QVERIFY2(absolute, qPrintable(paths.join(QLatin1Char(' '))));
    }

    // 3) -spe drops the duplicated root folder when the names match
    {
        // Archive holds root/file.txt; extract into a folder called "root".
        const QString archive = workDir.filePath(QStringLiteral("spe.7z"));
        ArchiveJob::Request compress;
        compress.type = ArchiveJob::Type::Compress;
        compress.archive = archive;
        compress.items = {root};
        compress.level = 0;

        QString message;
        QVERIFY2(runJob(compress, &message), qPrintable(message));

        const QString out = workDir.filePath(QStringLiteral("out"));
        QVERIFY(QDir().mkpath(out));

        ArchiveJob::Request plain;
        plain.type = ArchiveJob::Type::Extract;
        plain.archive = archive;
        plain.outputDir = out;
        QVERIFY2(runJob(plain, &message), qPrintable(message));
        QVERIFY(QFileInfo::exists(out + QStringLiteral("/root/file.txt")));

        const QString out2 = workDir.filePath(QStringLiteral("root"));
        ArchiveJob::Request spe;
        spe.type = ArchiveJob::Type::Extract;
        spe.archive = archive;
        spe.outputDir = out2;
        spe.eliminateRootDuplication = true;
        QVERIFY2(runJob(spe, &message), qPrintable(message));
        // -spe removes the duplicated root: the file lands one level up.
        QVERIFY(QFileInfo::exists(out2 + QStringLiteral("/file.txt")));
    }
}

// -sdel deletes the source files once they have been stored.
void TestArchiveJob::deleteSourceAfterCompression()
{
    QTemporaryDir workDir;
    QVERIFY(workDir.isValid());
    const QString archive = workDir.filePath(QStringLiteral("sdel.7z"));
    const QString source = workDir.filePath(QStringLiteral("remove-me.txt"));
    writeFile(source, "bye\n");
    QVERIFY(QFileInfo::exists(source));

    ArchiveJob::Request request;
    request.type = ArchiveJob::Type::Compress;
    request.archive = archive;
    request.items = {source};
    request.level = 0;
    request.deleteAfterCompress = true;

    QString message;
    QVERIFY2(runJob(request, &message), qPrintable(message));
    QVERIFY(!QFileInfo::exists(source));
    QVERIFY(archivePaths(archive).contains(QStringLiteral("remove-me.txt")));
}

QTEST_GUILESS_MAIN(TestArchiveJob)
#include "test_archive_job.moc"
