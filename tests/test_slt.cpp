#include "engine/SltParser.h"
#include "engine/SevenZ.h"

#include <QTest>

class TestSltParser : public QObject
{
    Q_OBJECT

private slots:
    void parseSevenZStyleBlock();
    void parseDirectoryFlags();
    void parseTarStyleBlock();
    void parseSymLink();
    void parseEncryptedEntry();
    void parseUnicodeAndEqualsInPath();
    void parseIncrementalFeed();
    void parseTrailingSlashDirectory();
    void packedSizeMissing();
    void firstVolumeDetection();
};

void TestSltParser::parseSevenZStyleBlock()
{
    const QByteArray block =
        "Path = sample/a.txt\n"
        "Size = 6\n"
        "Packed Size = 34\n"
        "Modified = 2026-10-21 23:34:20.7811104\n"
        "Attributes = A -rw-rw-r--\n"
        "CRC = 363A3020\n"
        "Encrypted = -\n"
        "Method = LZMA2:12\n"
        "Block = 0\n";

    const ArchiveEntry entry = SltParser::parseBlock(block);
    QCOMPARE(entry.path, QStringLiteral("sample/a.txt"));
    QCOMPARE(entry.name, QStringLiteral("a.txt"));
    QCOMPARE(entry.parentPath, QStringLiteral("sample"));
    QCOMPARE(entry.size, quint64(6));
    QCOMPARE(entry.packedSize, quint64(34));
    QVERIFY(entry.packedKnown);
    QVERIFY(!entry.isDir);
    QVERIFY(!entry.encrypted);
    QCOMPARE(entry.crc, QStringLiteral("363A3020"));
    QCOMPARE(entry.method, QStringLiteral("LZMA2:12"));
    QCOMPARE(entry.block, 0);
    QVERIFY(entry.modified.isValid());
}

void TestSltParser::parseDirectoryFlags()
{
    const QByteArray block =
        "Path = sample\n"
        "Size = 0\n"
        "Packed Size = 0\n"
        "Attributes = D drwxrwxr-x\n";

    const ArchiveEntry entry = SltParser::parseBlock(block);
    QVERIFY(entry.isDir);
    QCOMPARE(entry.name, QStringLiteral("sample"));
}

void TestSltParser::parseTarStyleBlock()
{
    const QByteArray block =
        "Path = sample/sub\n"
        "Folder = +\n"
        "Size = 0\n"
        "Packed Size = 0\n"
        "Modified = 2026-10-21 23:34:20\n"
        "Mode = drwxrwxr-x\n"
        "User ID = 0\n";

    const ArchiveEntry entry = SltParser::parseBlock(block);
    QVERIFY(entry.isDir);
    QCOMPARE(entry.name, QStringLiteral("sub"));
    QCOMPARE(entry.parentPath, QStringLiteral("sample"));
    QCOMPARE(entry.mode, QStringLiteral("drwxrwxr-x"));
}

void TestSltParser::parseSymLink()
{
    const QByteArray block =
        "Path = sample/link.txt\n"
        "Folder = -\n"
        "Size = 6\n"
        "Packed Size = 512\n"
        "Mode = lrwxrwxrwx\n"
        "Symbolic Link = a.txt\n";

    const ArchiveEntry entry = SltParser::parseBlock(block);
    QVERIFY(entry.isSymLink);
    QVERIFY(!entry.isDir);
    QCOMPARE(entry.symLinkTarget, QStringLiteral("a.txt"));
}

void TestSltParser::parseEncryptedEntry()
{
    const QByteArray block =
        "Path = secret.txt\n"
        "Size = 10\n"
        "Packed Size = 20\n"
        "Encrypted = +\n"
        "Method = LZMA2:12 7zAES:19\n";

    const ArchiveEntry entry = SltParser::parseBlock(block);
    QVERIFY(entry.encrypted);
}

void TestSltParser::parseUnicodeAndEqualsInPath()
{
    const QByteArray block =
        "Path = 文档/名称 = 测试.txt\n"
        "Size = 1\n"
        "Packed Size = 2\n";

    const ArchiveEntry entry = SltParser::parseBlock(block);
    QCOMPARE(entry.path, QStringLiteral("文档/名称 = 测试.txt"));
    QCOMPARE(entry.name, QStringLiteral("名称 = 测试.txt"));
    QCOMPARE(entry.parentPath, QStringLiteral("文档"));
}

void TestSltParser::parseIncrementalFeed()
{
    const QByteArray data =
        "Path = one.txt\n"
        "Size = 1\n"
        "\n"
        "Path = two.txt\n"
        "Size = 2\n"
        "\n";

    // Feed in awkward chunks: one byte at a time.
    SltParser parser;
    for (int i = 0; i < data.size(); ++i)
        parser.feed(data.mid(i, 1));
    parser.finish();

    const QVector<ArchiveEntry> entries = parser.takeEntries();
    QCOMPARE(entries.size(), 2);
    QCOMPARE(entries.at(0).name, QStringLiteral("one.txt"));
    QCOMPARE(entries.at(1).name, QStringLiteral("two.txt"));
}

void TestSltParser::parseTrailingSlashDirectory()
{
    const QByteArray block =
        "Path = sample/\n"
        "Size = 0\n"
        "Attributes = D\n";

    const ArchiveEntry entry = SltParser::parseBlock(block);
    QVERIFY(entry.isDir);
    QCOMPARE(entry.path, QStringLiteral("sample"));
    QCOMPARE(entry.name, QStringLiteral("sample"));
    QVERIFY(entry.parentPath.isEmpty());
}

void TestSltParser::packedSizeMissing()
{
    const QByteArray block =
        "Path = sparse.bin\n"
        "Size = 5\n"
        "Block = 0\n";

    const ArchiveEntry entry = SltParser::parseBlock(block);
    QVERIFY(!entry.packedKnown);
    QCOMPARE(entry.packedSize, quint64(0));
}

void TestSltParser::firstVolumeDetection()
{
    // Without real files on disk the input path is returned unchanged.
    QCOMPARE(SevenZ::firstVolume(QStringLiteral("/tmp/nope.7z.002")),
             QStringLiteral("/tmp/nope.7z.002"));
    QCOMPARE(SevenZ::firstVolume(QStringLiteral("/tmp/plain.7z")),
             QStringLiteral("/tmp/plain.7z"));
}

QTEST_GUILESS_MAIN(TestSltParser)
#include "test_slt.moc"
