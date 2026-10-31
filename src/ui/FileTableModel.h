#pragma once

#include "engine/FileRow.h"

#include <QAbstractTableModel>
#include <QIcon>
#include <QList>

class QFileIconProvider;

// Table model for one file panel.  Renders both local directories and
// archive contents; columns follow 7-Zip File Manager:
//   Name | Size | Compressed | Type | Modified | Attributes | CRC
class FileTableModel : public QAbstractTableModel
{
    Q_OBJECT
public:
    enum Column {
        ColName = 0,
        ColSize,
        ColPacked,
        ColType,
        ColModified,
        ColAttributes,
        ColCRC,
        ColCount
    };

    explicit FileTableModel(QObject *parent = nullptr);

    int rowCount(const QModelIndex &parent = QModelIndex()) const override;
    int columnCount(const QModelIndex &parent = QModelIndex()) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QVariant headerData(int section, Qt::Orientation orientation,
                        int role) const override;
    Qt::ItemFlags flags(const QModelIndex &index) const override;
    Qt::DropActions supportedDragActions() const override;

    void setRows(const QList<FileRow> &rows);
    void clear();
    const QList<FileRow> &rows() const { return m_rows; }
    FileRow rowAt(int row) const;
    bool hasRow(int row) const { return row >= 0 && row < m_rows.size(); }

    // Totals used by the status bar.
    struct Totals {
        quint64 files = 0;
        quint64 folders = 0;
        quint64 size = 0;
        quint64 packedSize = 0;
    };
    Totals totalsFor(const QList<int> &rows) const;   // empty = all rows

private:
    // Flat View rows arrive without the fields that need a stat() per
    // file; they are computed when a visible row asks for them.
    void ensureMetadata(int row) const;
    QIcon iconForRow(const FileRow &row) const;

    mutable QList<FileRow> m_rows;
    mutable QFileIconProvider *m_iconProvider = nullptr;
    mutable QHash<QString, QIcon> m_iconCache;
};
