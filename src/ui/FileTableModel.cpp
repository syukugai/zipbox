#include "app/AppSettings.h"
#include "ui/FileTableModel.h"
#include <QFileIconProvider>
#include <QFileInfo>
#include "engine/FileScanner.h"

#include <QApplication>
#include <QStyle>

FileTableModel::FileTableModel(QObject *parent)
    : QAbstractTableModel(parent)
{
}

int FileTableModel::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : m_rows.size();
}

int FileTableModel::columnCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : ColCount;
}

QVariant FileTableModel::headerData(int section, Qt::Orientation orientation,
                                    int role) const
{
    if (role != Qt::DisplayRole || orientation != Qt::Horizontal)
        return {};
    switch (section) {
    case ColName:
        return tr("Name");
    case ColSize:
        return tr("Size");
    case ColPacked:
        return tr("Compressed");
    case ColType:
        return tr("Type");
    case ColModified:
        return tr("Modified");
    case ColAttributes:
        return tr("Attributes");
    case ColCRC:
        return tr("CRC");
    }
    return {};
}

Qt::DropActions FileTableModel::supportedDragActions() const
{
    return Qt::CopyAction | Qt::MoveAction | Qt::LinkAction;
}

Qt::ItemFlags FileTableModel::flags(const QModelIndex &index) const
{
    if (!index.isValid())
        return Qt::NoItemFlags;
    // Items are draggable (the panel turns them into real file URLs) and
    // directories accept drops; without these flags Qt never starts a drag.
    Qt::ItemFlags flags = Qt::ItemIsEnabled | Qt::ItemIsSelectable
                          | Qt::ItemIsDragEnabled;
    if (index.isValid() && rowAt(index.row()).isDir)
        flags |= Qt::ItemIsDropEnabled;
    return flags;
}

FileRow FileTableModel::rowAt(int row) const
{
    if (!hasRow(row))
        return {};
    return m_rows.at(row);
}

void FileTableModel::setRows(const QList<FileRow> &rows)
{
    beginResetModel();
    m_rows = rows;
    endResetModel();
}

void FileTableModel::clear()
{
    beginResetModel();
    m_rows.clear();
    endResetModel();
}

QIcon FileTableModel::iconForRow(const FileRow &row) const
{
    const QString key = row.isDir ? QStringLiteral("#dir")
                        : row.isSymLink ? QStringLiteral("#link")
                                        : QLatin1Char('#') + row.type;
    const auto it = m_iconCache.constFind(key);
    if (it != m_iconCache.constEnd())
        return it.value();

    QStyle *style = QApplication::style();
    QIcon icon;
    if (row.isDir)
        icon = style->standardIcon(QStyle::SP_DirIcon);
    else if (row.isSymLink)
        icon = style->standardIcon(QStyle::SP_FileLinkIcon);
    else
        icon = style->standardIcon(QStyle::SP_FileIcon);
    m_iconCache.insert(key, icon);
    return icon;
}

void FileTableModel::ensureMetadata(int row) const
{
    if (row < 0 || row >= m_rows.size())
        return;
    FileRow &entry = m_rows[row];
    if (entry.fullPath.isEmpty() || entry.isDotDot || entry.isVirtualDir)
        return;
    const QFileInfo info(entry.fullPath);
    entry.modified = info.lastModified();
    entry.attributes = FileScanner::permissionString(info);
}

QVariant FileTableModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_rows.size())
        return {};
    const FileRow &row = m_rows.at(index.row());

    switch (role) {
    case Qt::DisplayRole:
        switch (index.column()) {
        case ColName:
            return row.isDotDot ? QStringLiteral("[..]") : row.name;
        case ColSize:
            return row.isDir ? QVariant() : QVariant(row.size);
        case ColPacked:
            return row.packedKnown ? QVariant(row.packedSize) : QVariant();
        case ColType:
            return row.type;
        case ColModified:
            if (!row.modified.isValid())
                ensureMetadata(index.row());
            return row.modified.isValid()
                       ? row.modified.toString(QStringLiteral("yyyy-MM-dd hh:mm:ss"))
                       : QVariant();
        case ColAttributes:
            if (row.attributes.isEmpty())
                ensureMetadata(index.row());
            return row.attributes;
        case ColCRC:
            return row.crc;
        }
        break;

    case Qt::TextAlignmentRole:
        if (index.column() == ColSize || index.column() == ColPacked)
            return int(Qt::AlignRight | Qt::AlignVCenter);
        return int(Qt::AlignLeft | Qt::AlignVCenter);

    case Qt::DecorationRole:
        if (index.column() == ColName) {
            // Options > Settings: use the icons the desktop provides for
            // the file type instead of the generic file / folder glyph.
            if (AppSettings::showRealIcons() && !row.fullPath.isEmpty()) {
                if (!m_iconProvider)
                    m_iconProvider = new QFileIconProvider();
                return m_iconProvider->icon(QFileInfo(row.fullPath));
            }
            return iconForRow(row);
        }
        break;

    case Qt::ToolTipRole: {
        QStringList tip;
        tip << row.fullPath;
        if (!row.isDir && row.packedKnown)
            tip << tr("Compressed: %1").arg(FileScanner::formatSize(row.packedSize));
        if (!row.method.isEmpty())
            tip << tr("Method: %1").arg(row.method);
        if (row.encrypted)
            tip << tr("Encrypted");
        if (row.isSymLink && !row.linkTarget.isEmpty())
            tip << tr("Link target: %1").arg(row.linkTarget);
        return tip.join(QLatin1Char('\n'));
    }

    case Qt::UserRole:          // raw value for sorting proxies
        switch (index.column()) {
        case ColName:
            return row.name.toLower();
        case ColSize:
            return row.size;
        case ColPacked:
            return row.packedSize;
        case ColType:
            return row.type;
        case ColModified:
            return row.modified;
        case ColAttributes:
            return row.attributes;
        case ColCRC:
            return row.crc;
        }
        break;

    case Qt::UserRole + 1:      // directory-first flag for sorting
        return row.isDir ? 0 : 1;

    case Qt::UserRole + 2:      // the FileRow itself
        return QVariant::fromValue(index.row());
    }
    return {};
}

FileTableModel::Totals FileTableModel::totalsFor(const QList<int> &rows) const
{
    Totals totals;
    auto accumulate = [&totals](const FileRow &row) {
        if (row.isDir || row.isDotDot) {
            ++totals.folders;
        } else {
            ++totals.files;
            totals.size += row.size;
            totals.packedSize += row.packedSize;
        }
    };

    if (rows.isEmpty()) {
        for (const FileRow &row : std::as_const(m_rows))
            accumulate(row);
    } else {
        for (int r : rows) {
            if (hasRow(r))
                accumulate(m_rows.at(r));
        }
    }
    return totals;
}
