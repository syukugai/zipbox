#include "engine/ArchiveJob.h"
#include "engine/SevenZ.h"
#include "engine/SltParser.h"

#include <QDir>
#include <QFile>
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

QTEST_GUILESS_MAIN(TestArchiveJob)
#include "test_archive_job.moc"
