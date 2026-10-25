#pragma once

#include "engine/ArchiveEntry.h"

#include <QByteArray>
#include <QVector>

// Parser for the machine readable listing produced by
//   7z l -slt -ba -- <archive>
//
// Output is a sequence of "Key = Value" blocks separated by blank lines.
// Keys may contain spaces ("Packed Size"), values may contain '=' and any
// unicode text, so splitting happens on the first '=' of a line only.
//
// The parser is incremental: feed it chunks of stdout and it hands out
// complete entries as soon as a block terminator is seen.  This keeps huge
// listings (100k+ items) from stalling the GUI.
class SltParser
{
public:
    // Feed raw bytes (any chunking).  May be called from a worker thread.
    void feed(const QByteArray &chunk);

    // Finish the stream; flushes a trailing block that is not terminated by
    // a blank line (7-Zip ends listings that way).
    void finish();

    // Entries parsed so far.  Pass true to drain the internal buffer.
    QVector<ArchiveEntry> takeEntries();

    int entryCount() const { return m_parsedCount; }
    bool hadError() const { return m_hadError; }

    // One-shot convenience.
    static QVector<ArchiveEntry> parse(const QByteArray &data);

    // Parse a single "Key = Value" block (no trailing blank line needed).
    static ArchiveEntry parseBlock(const QByteArray &block);

private:
    void feedLine(const QByteArray &line);
    void closeBlock();

    QByteArray m_buffer;              // current, possibly incomplete block
    QVector<ArchiveEntry> m_entries;
    int m_parsedCount = 0;
    bool m_hadError = false;
};
