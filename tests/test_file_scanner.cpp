#include "engine/FileScanner.h"

#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QTest>

class TestFileScanner : public QObject
{
    Q_OBJECT

private slots:
    void flatListingShowsRelativePaths();
    void circularSymlinksDoNotRecurseForEver();
    void rowLimitIsRespected();
};

void TestFileScanner::flatListingShowsRelativePaths()
{
    QTemporaryDir dir;
    QVERIFY(dir.isValid());
    QVERIFY(QDir(dir.path()).mkpath(QStringLiteral("sub")));
    for (const QString &rel : {QStringLiteral("top.txt"),
                               QStringLiteral("sub/inner.txt")}) {
        QFile f(dir.filePath(rel));
        QVERIFY(f.open(QIODevice::WriteOnly));
        f.write("x");
    }

    const QList<FileRow> rows =
        FileScanner::scanFlat(dir.path(), false, 1000);
    QCOMPARE(rows.size(), 2);
    QCOMPARE(rows.at(0).name, QStringLiteral("sub/inner.txt"));
    QCOMPARE(rows.at(1).name, QStringLiteral("top.txt"));
}

// A folder that links back to its own ancestor: QDirIterator would follow
// it endlessly and the process would be killed for using all the memory.
void TestFileScanner::circularSymlinksDoNotRecurseForEver()
{
    QTemporaryDir dir;
    QVERIFY(dir.isValid());
    QVERIFY(QDir(dir.path()).mkpath(QStringLiteral("a")));
    QFile f(dir.filePath(QStringLiteral("a/file.txt")));
    QVERIFY(f.open(QIODevice::WriteOnly));
    f.write("x");
    f.close();
    QVERIFY(QFile::link(dir.path(), dir.filePath(QStringLiteral("a/back"))));

    const QList<FileRow> rows =
        FileScanner::scanFlat(dir.path(), true, 100000);

    // Only the real file, and the walk terminates.
    QCOMPARE(rows.size(), 1);
    QCOMPARE(rows.at(0).name, QStringLiteral("a/file.txt"));
}

void TestFileScanner::rowLimitIsRespected()
{
    QTemporaryDir dir;
    QVERIFY(dir.isValid());
    for (int i = 0; i < 50; ++i) {
        QFile f(dir.filePath(QStringLiteral("f%1.txt").arg(i)));
        QVERIFY(f.open(QIODevice::WriteOnly));
        f.write("x");
    }

    QCOMPARE(FileScanner::scanFlat(dir.path(), true, 10).size(), 10);
    QCOMPARE(FileScanner::scanFlat(dir.path(), true, 100).size(), 50);
}

QTEST_GUILESS_MAIN(TestFileScanner)
#include "test_file_scanner.moc"
