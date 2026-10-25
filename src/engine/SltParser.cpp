#include "engine/SltParser.h"

#include <QDateTime>
#include <QHash>

namespace {

QByteArray trim(const QByteArray &in)
{
    return in.trimmed();
}

quint64 toSize(const QString &value, bool *ok = nullptr)
{
    bool success = false;
    const quint64 result = value.trimmed().toULongLong(&success);
    if (ok)
        *ok = success;
    return success ? result : 0;
}

QDateTime parseTime(const QString &value)
{
    const QString v = value.trimmed();
    if (v.isEmpty())
        return {};

    // "2026-10-21 23:34:20.7828175" (7z), "2026-10-21 23:34:20" (tar),
    // "2026-10-21 23:34:20Z" and ISO variants.
    QDateTime dt = QDateTime::fromString(v, Qt::ISODateWithMs);
    if (!dt.isValid())
        dt = QDateTime::fromString(v, Qt::ISODate);
    if (!dt.isValid())
        dt = QDateTime::fromString(v, QStringLiteral("yyyy-MM-dd hh:mm:ss"));
    if (!dt.isValid())
        dt = QDateTime::fromString(v, QStringLiteral("yyyy-MM-dd hh:mm:ss.zzz"));
    if (!dt.isValid() && v.size() > 19) {
        // Sub-second precision beyond milliseconds, e.g. ".7828175".
        dt = QDateTime::fromString(v.left(23), QStringLiteral("yyyy-MM-dd hh:mm:ss.zzz"));
    }
    return dt;
}

// Attributes / Mode look like one of:
//   "D drwxrwxr-x"      (7z on unix)
//   "A_ -rw-r--r--"     (7z, win style prefix)
//   "D"                 (zip on windows)
//   "-rw-rw-r--"        (tar Mode)
// A directory is: prefix contains 'D', or posix mode starts with 'd'.
bool looksLikeDir(const QString &attributes, const QString &mode, const QString &path)
{
    if (path.endsWith(QLatin1Char('/')))
        return true;
    const QString attrs = attributes.trimmed();
    if (!attrs.isEmpty()) {
        // Flag letters appear before the first whitespace, e.g. "D", "DR_", "A".
        const qsizetype space = attrs.indexOf(QLatin1Char(' '));
        const QString flags = space < 0 ? attrs : attrs.left(space);
        if (flags.contains(QLatin1Char('D')))
            return true;
        if (attrs.startsWith(QLatin1Char('d')))   // posix "drwxr-xr-x"
            return true;
    }
    const QString m = mode.trimmed();
    if (m.startsWith(QLatin1Char('d')))
        return true;
    return false;
}

bool looksLikeSymLink(const QString &attributes, const QString &mode)
{
    const QString m = mode.trimmed();
    if (m.startsWith(QLatin1Char('l')))
        return true;
    const QString attrs = attributes.trimmed();
    const qsizetype space = attrs.indexOf(QLatin1Char(' '));
    const QString flags = space < 0 ? attrs : attrs.left(space);
    return flags.contains(QLatin1Char('L')) || flags.startsWith(QLatin1Char('l'));
}

} // namespace

void SltParser::feed(const QByteArray &chunk)
{
    qsizetype start = 0;
    for (qsizetype i = 0; i < chunk.size(); ++i) {
        if (chunk.at(i) != '\n')
            continue;
        QByteArray line = chunk.mid(start, i - start);
        if (line.endsWith('\r'))
            line.chop(1);
        feedLine(line);
        start = i + 1;
    }
    if (start < chunk.size())
        m_buffer.append(chunk.mid(start));
}

void SltParser::finish()
{
    if (!m_buffer.trimmed().isEmpty())
        closeBlock();               // flush the trailing unterminated block
}

QVector<ArchiveEntry> SltParser::takeEntries()
{
    QVector<ArchiveEntry> out;
    out.swap(m_entries);
    return out;
}

QVector<ArchiveEntry> SltParser::parse(const QByteArray &data)
{
    SltParser parser;
    parser.feed(data);
    parser.finish();
    return parser.takeEntries();
}

void SltParser::feedLine(const QByteArray &line)
{
    if (trim(line).isEmpty()) {
        closeBlock();
        return;
    }
    m_buffer.append(line);
    m_buffer.append('\n');
}

void SltParser::closeBlock()
{
    if (!m_buffer.trimmed().isEmpty()) {
        ArchiveEntry entry = parseBlock(m_buffer);
        if (!entry.path.isEmpty()) {
            m_entries.append(entry);
            ++m_parsedCount;
        } else {
            // Header/summary noise (e.g. "----------" or totals) is not fatal.
            m_hadError = false;
        }
    }
    m_buffer.clear();
}

ArchiveEntry SltParser::parseBlock(const QByteArray &block)
{
    QHash<QString, QString> fields;
    qsizetype pos = 0;
    while (pos < block.size()) {
        qsizetype eol = block.indexOf('\n', pos);
        if (eol < 0)
            eol = block.size();
        QByteArray line = block.mid(pos, eol - pos);
        if (line.endsWith('\r'))
            line.chop(1);
        pos = eol + 1;

        if (line.trimmed().isEmpty())
            continue;
        const qsizetype eq = line.indexOf('=');
        if (eq <= 0)
            continue;
        const QString key = QString::fromUtf8(trim(line.left(eq)));
        const QString value = QString::fromUtf8(trim(line.mid(eq + 1)));
        fields.insert(key, value);
    }

    ArchiveEntry entry;
    entry.path = fields.value(QStringLiteral("Path"));
    if (entry.path.isEmpty())
        return entry;

    const QString attributes = fields.value(QStringLiteral("Attributes"));
    const QString mode = fields.value(QStringLiteral("Mode"));

    entry.attributes = attributes;
    entry.mode = mode;
    entry.type = fields.value(QStringLiteral("Type"));
    entry.crc = fields.value(QStringLiteral("CRC"));
    entry.method = fields.value(QStringLiteral("Method"));
    entry.comment = fields.value(QStringLiteral("Comment"));
    entry.symLinkTarget = fields.value(QStringLiteral("Symbolic Link"));
    entry.hardLinkTarget = fields.value(QStringLiteral("Hard Link"));

    bool ok = false;
    entry.size = toSize(fields.value(QStringLiteral("Size")), &ok);
    entry.packedKnown = fields.contains(QStringLiteral("Packed Size"));
    entry.packedSize = toSize(fields.value(QStringLiteral("Packed Size")));

    entry.modified = parseTime(fields.value(QStringLiteral("Modified")));
    entry.created = parseTime(fields.value(QStringLiteral("Created")));
    entry.accessed = parseTime(fields.value(QStringLiteral("Accessed")));

    const QString folder = fields.value(QStringLiteral("Folder")).trimmed();
    entry.isDir = (folder == QLatin1Char('+'))
                  || looksLikeDir(attributes, mode, entry.path);
    entry.isSymLink = !entry.symLinkTarget.isEmpty()
                      || looksLikeSymLink(attributes, mode);
    entry.isHardLink = !entry.hardLinkTarget.isEmpty();

    const QString encryptedFlag = fields.value(QStringLiteral("Encrypted")).trimmed();
    entry.encrypted = encryptedFlag == QLatin1Char('+')
                      || entry.method.contains(QLatin1String("AES"), Qt::CaseInsensitive)
                      || entry.method.contains(QLatin1String("ZipCrypto"), Qt::CaseInsensitive);

    const QString blockField = fields.value(QStringLiteral("Block")).trimmed();
    if (!blockField.isEmpty())
        entry.block = blockField.toInt();

    // Split into name / parent for the table model.
    const qsizetype slash = entry.path.lastIndexOf(QLatin1Char('/'));
    entry.name = slash < 0 ? entry.path : entry.path.mid(slash + 1);
    entry.parentPath = slash < 0 ? QString() : entry.path.left(slash);
    if (entry.name.isEmpty()) {                 // trailing slash directories
        QString p = entry.path;
        while (p.endsWith(QLatin1Char('/')))
            p.chop(1);
        const qsizetype s = p.lastIndexOf(QLatin1Char('/'));
        entry.name = s < 0 ? p : p.mid(s + 1);
        entry.path = p;
        entry.parentPath = s < 0 ? QString() : p.left(s);
    }
    return entry;
}
