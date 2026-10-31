#include "engine/FileSplitter.h"

#include <QFile>
#include <QTemporaryDir>
#include <QTest>

class TestFileSplitter : public QObject
{
    Q_OBJECT

private slots:
    void parseSize();
    void baseNameFor();
    void splitAndCombineRoundTrip();
    void missingVolumeIsDetected();
};

void TestFileSplitter::parseSize()
{
    QCOMPARE(FileSplitter::parseSize(QStringLiteral("100")), qint64(100));
    QCOMPARE(FileSplitter::parseSize(QStringLiteral("100m")), qint64(100 * 1024 * 1024));
    QCOMPARE(FileSplitter::parseSize(QStringLiteral("1.5g")),
             qint64(1.5 * 1024 * 1024 * 1024));
    QCOMPARE(FileSplitter::parseSize(QStringLiteral(" 650 MB ")),
             qint64(650 * 1024 * 1024));
    QCOMPARE(FileSplitter::parseSize(QString()), qint64(0));
    QCOMPARE(FileSplitter::parseSize(QStringLiteral("abc")), qint64(0));
    QCOMPARE(FileSplitter::parseSize(QStringLiteral("0")), qint64(0));
}

void TestFileSplitter::baseNameFor()
{
    QCOMPARE(FileSplitter::baseNameFor(QStringLiteral("/tmp/photo.raw.001")),
             QStringLiteral("/tmp/photo.raw"));
    QCOMPARE(FileSplitter::baseNameFor(QStringLiteral("/tmp/photo.raw")),
             QString());
}

void TestFileSplitter::splitAndCombineRoundTrip()
{
    QTemporaryDir dir;
    QVERIFY(dir.isValid());

    QByteArray payload;
    payload.reserve(2500);
    for (int i = 0; i < 2500; ++i)
        payload.append(char(i % 251));

    const QString source = dir.filePath(QStringLiteral("data.bin"));
    QFile file(source);
    QVERIFY(file.open(QIODevice::WriteOnly));
    QCOMPARE(file.write(payload), qint64(payload.size()));
    file.close();

    qint64 seen = 0;
    const QStringList volumes = FileSplitter::split(
        source, 1000, nullptr, [&seen](qint64 done, qint64) {
            seen = done;
            return true;
        });
    QCOMPARE(volumes.size(), 3);
    QCOMPARE(QFileInfo(volumes.at(0)).size(), qint64(1000));
    QCOMPARE(QFileInfo(volumes.at(1)).size(), qint64(1000));
    QCOMPARE(QFileInfo(volumes.at(2)).size(), qint64(500));
    QCOMPARE(seen, qint64(2500));

    const QString merged = dir.filePath(QStringLiteral("merged.bin"));
    QVERIFY(FileSplitter::combine(volumes.first(), merged));
    QFile result(merged);
    QVERIFY(result.open(QIODevice::ReadOnly));
    QCOMPARE(result.readAll(), payload);
}

void TestFileSplitter::missingVolumeIsDetected()
{
    QTemporaryDir dir;
    QVERIFY(dir.isValid());
    const QString base = dir.filePath(QStringLiteral("broken"));

    for (const QString &suffix : {QStringLiteral(".001"), QStringLiteral(".003")}) {
        QFile part(base + suffix);
        QVERIFY(part.open(QIODevice::WriteOnly));
        part.write("xx");
    }

    QString error;
    QVERIFY(!FileSplitter::combine(base + QStringLiteral(".001"),
                                   dir.filePath(QStringLiteral("out.bin")),
                                   &error));
    QVERIFY(error.contains(QStringLiteral("Missing volume")));
    QVERIFY(!QFile::exists(dir.filePath(QStringLiteral("out.bin"))));
}

QTEST_GUILESS_MAIN(TestFileSplitter)
#include "test_file_splitter.moc"
