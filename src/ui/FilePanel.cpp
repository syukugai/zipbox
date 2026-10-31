#include "ui/FilePanel.h"
#include "app/AppSettings.h"
#include "engine/FileScanner.h"
#include "engine/SevenZ.h"
#include "ui/dialogs/PasswordDialog.h"

#include <QApplication>
#include <QComboBox>
#include <QContextMenuEvent>
#include <QDrag>
#include <QDropEvent>
#include <QDragEnterEvent>
#include <QDragMoveEvent>
#include <QDesktopServices>
#include <QDir>
#include <QDirIterator>
#include <QFileDialog>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QItemSelectionModel>
#include <QKeyEvent>
#include <QLabel>
#include <QLineEdit>
#include <QListView>
#include <QMenu>
#include <QMessageBox>
#include <QMimeData>
#include <QProcess>
#include <QTemporaryDir>
#include <QIcon>
#include <QPushButton>
#include <QRegularExpression>
#include <QSet>
#include <QSortFilterProxyModel>
#include <QStyle>
#include <QTableView>
#include <QToolButton>
#include <QVBoxLayout>

#include <algorithm>

#include <QFileSystemWatcher>
#include <QTimer>
#include <QFutureWatcher>
#include <QtConcurrentRun>

namespace {
constexpr int kNavIconSize = 18;
// Flat View walks whole trees; keep the list bounded so a huge folder
// cannot exhaust the memory.
constexpr int kMaxFlatRows = 100000;
constexpr int kNavButtonSize = 28;

// Hooks every file view forwards to the panel.  Both the details table
// and the icon/list view use the same set.
struct ViewHooks {
    std::function<void()> onDrag;
    std::function<bool(const QMimeData *)> accepts;
    std::function<void(const QList<QUrl> &, Qt::DropAction, const QPoint &)>
        onDrop;
    std::function<void()> onActivate;      // Enter: open folder / archive
    std::function<void()> onBack;          // Backspace: one level up
    std::function<void()> onToggleSelect;  // Insert: select current item
    std::function<void()> onTab;           // Tab: switch to the other panel
};

// QTableView::startDrag is protected and the view swallows drop events, so
// the table is a thin subclass that forwards drag and drop to the panel,
// which knows about both local folders and archives.
class FileTableView : public QTableView
{
public:
    ViewHooks hooks;
    explicit FileTableView(QWidget *parent = nullptr)
        : QTableView(parent)
    {
    }

protected:
    void startDrag(Qt::DropActions) override
    {
        if (hooks.onDrag)
                hooks.onDrag();
    }

    // Enter and Backspace belong to the file list only: as global
    // shortcuts they would swallow the keys from the path edit and from
    // dialogs (Backspace would "go up" instead of erasing a character).
    void keyPressEvent(QKeyEvent *event) override
    {
        switch (event->key()) {
        case Qt::Key_Return:
        case Qt::Key_Enter:
            if (hooks.onActivate) {
                hooks.onActivate();
                return;
            }
            break;
        case Qt::Key_Backspace:
            if (hooks.onBack) {
                hooks.onBack();
                return;
            }
            break;
        case Qt::Key_Insert:
            if (hooks.onToggleSelect) {
                hooks.onToggleSelect();
                return;
            }
            break;
        case Qt::Key_Tab:
            if (hooks.onTab) {
                hooks.onTab();
                return;
            }
            break;
        default:
            break;
        }
        QTableView::keyPressEvent(event);
    }

    void dragEnterEvent(QDragEnterEvent *event) override
    {
        if (hooks.accepts && hooks.accepts(event->mimeData()))
            event->acceptProposedAction();
        else
            event->ignore();
    }

    void dragMoveEvent(QDragMoveEvent *event) override
    {
        if (hooks.accepts && hooks.accepts(event->mimeData())) {
            setCurrentIndex(indexAt(event->position().toPoint()));
            event->acceptProposedAction();
        } else {
            event->ignore();
        }
    }

    void dropEvent(QDropEvent *event) override
    {
        if (!hooks.accepts || !hooks.accepts(event->mimeData())) {
            event->ignore();
            return;
        }
        const QPoint pos = event->position().toPoint();
        if (hooks.onDrop) {
                hooks.onDrop(event->mimeData()->urls(), event->dropAction(), pos);
            event->acceptProposedAction();
        }
    }
};

// Same forwarding for the icon and list view modes.  QListView cannot show
// columns, so it only names the files and moves the details into the
// tooltip, which is also what Windows 7-Zip does outside Details mode.
class FileListView : public QListView
{
public:
    ViewHooks hooks;

    explicit FileListView(QWidget *parent = nullptr)
        : QListView(parent)
    {
    }

protected:
    void startDrag(Qt::DropActions) override
    {
        if (hooks.onDrag)
            hooks.onDrag();
    }

    void dragEnterEvent(QDragEnterEvent *event) override
    {
        if (hooks.accepts && hooks.accepts(event->mimeData()))
            event->acceptProposedAction();
        else
            event->ignore();
    }

    void dragMoveEvent(QDragMoveEvent *event) override
    {
        if (hooks.accepts && hooks.accepts(event->mimeData())) {
            setCurrentIndex(indexAt(event->position().toPoint()));
            event->acceptProposedAction();
        } else {
            event->ignore();
        }
    }

    void dropEvent(QDropEvent *event) override
    {
        if (!hooks.accepts || !hooks.accepts(event->mimeData())) {
            event->ignore();
            return;
        }
        const QPoint pos = event->position().toPoint();
        if (hooks.onDrop) {
            hooks.onDrop(event->mimeData()->urls(), event->dropAction(), pos);
            event->acceptProposedAction();
        }
    }

    void keyPressEvent(QKeyEvent *event) override
    {
        switch (event->key()) {
        case Qt::Key_Return:
        case Qt::Key_Enter:
            if (hooks.onActivate) {
                hooks.onActivate();
                return;
            }
            break;
        case Qt::Key_Backspace:
            if (hooks.onBack) {
                hooks.onBack();
                return;
            }
            break;
        case Qt::Key_Insert:
            if (hooks.onToggleSelect) {
                hooks.onToggleSelect();
                return;
            }
            break;
        case Qt::Key_Tab:
            if (hooks.onTab) {
                hooks.onTab();
                return;
            }
            break;
        default:
            break;
        }
        QListView::keyPressEvent(event);
    }
};


// Sorts directories first, then by the selected column.
class FileSortProxy : public QSortFilterProxyModel
{
public:
    using QSortFilterProxyModel::QSortFilterProxyModel;

protected:
    bool lessThan(const QModelIndex &left, const QModelIndex &right) const override
    {
        const int ldir = left.data(Qt::UserRole + 1).toInt();
        const int rdir = right.data(Qt::UserRole + 1).toInt();
        if (ldir != rdir)
            return ldir < rdir;

        switch (left.column()) {
        case FileTableModel::ColSize:
        case FileTableModel::ColPacked:
            return left.data(Qt::UserRole).toULongLong()
                   < right.data(Qt::UserRole).toULongLong();
        case FileTableModel::ColModified:
            return left.data(Qt::UserRole).toDateTime()
                   < right.data(Qt::UserRole).toDateTime();
        default:
            break;
        }
        return QString::localeAwareCompare(left.data(Qt::UserRole).toString(),
                                           right.data(Qt::UserRole).toString())
               < 0;
    }
};

QString innerPathFor(const QString &innerDir, const QString &name)
{
    return innerDir.isEmpty() ? name : innerDir + QLatin1Char('/') + name;
}

} // namespace

FilePanel::FilePanel(QWidget *parent)
    : QWidget(parent)
{
    buildUi();
}

void FilePanel::buildUi()
{
    auto *layout = new QVBoxLayout(this);
    layout->setContentsMargins(2, 2, 2, 2);
    layout->setSpacing(2);

    // ---- top row: drive combo + path edit + nav buttons -----------------
    auto *topRow = new QHBoxLayout;
    topRow->setSpacing(2);

    m_driveCombo = new QComboBox(this);
    m_driveCombo->setMinimumWidth(140);
    m_driveCombo->setToolTip(tr("Drive / Mount point"));
    topRow->addWidget(m_driveCombo);

    m_pathEdit = new QLineEdit(this);
    m_pathEdit->setToolTip(tr("Path (Enter to open)"));
    topRow->addWidget(m_pathEdit, 1);

    // The navigation buttons share one icon set and one icon size so that
    // they line up visually: unicode glyphs render at very different sizes
    // and weights depending on the font.
    auto makeButton = [this](const QString &icon, const QString &tip) {
        auto *button = new QPushButton(this);
        button->setIcon(QIcon(icon));
        button->setIconSize(QSize(kNavIconSize, kNavIconSize));
        button->setFixedSize(kNavButtonSize, kNavButtonSize);
        button->setToolTip(tip);
        button->setFocusPolicy(Qt::NoFocus);
        button->setFlat(true);
        return button;
    };

    m_clearButton = makeButton(QStringLiteral(":/icons/nav-clear.svg"),
                               tr("Clear the path"));
    connect(m_clearButton, &QPushButton::clicked, m_pathEdit, &QLineEdit::clear);
    m_backButton = makeButton(QStringLiteral(":/icons/nav-back.svg"),
                              tr("Back (Alt+Left)"));
    m_upButton = makeButton(QStringLiteral(":/icons/nav-up.svg"),
                            tr("Up (Backspace)"));
    m_homeButton = makeButton(QStringLiteral(":/icons/nav-home.svg"), tr("Home"));
    m_rootButton = makeButton(QStringLiteral(":/icons/nav-root.svg"), tr("Root"));
    m_refreshButton = makeButton(QStringLiteral(":/icons/nav-refresh.svg"),
                                 tr("Refresh (Ctrl+R)"));
    topRow->addWidget(m_clearButton);
    topRow->addWidget(m_backButton);
    topRow->addWidget(m_upButton);
    topRow->addWidget(m_homeButton);
    topRow->addWidget(m_rootButton);
    topRow->addWidget(m_refreshButton);

    layout->addLayout(topRow);

    // ---- file table ----------------------------------------------------
    m_model = new FileTableModel(this);
    m_proxy = new FileSortProxy(this);
    m_proxy->setSourceModel(m_model);
    m_proxy->setSortCaseSensitivity(Qt::CaseInsensitive);

    // Two views share the model: the details table and a list view that
    // covers the icon / list modes of the View menu.
    auto *table = new FileTableView(this);
    m_view = table;
    auto *list = new FileListView(this);
    m_listView = list;

    ViewHooks hooks;
    hooks.onDrag = [this]() { startRowDrag(); };
    hooks.onActivate = [this]() { emit openRequested(currentFileRow()); };
    hooks.onBack = [this]() { goUp(); };
    hooks.onToggleSelect = [this]() { toggleCurrentSelection(); };
    hooks.onTab = [this]() { emit tabPressed(); };
    hooks.accepts = [this](const QMimeData *mime) {
        return mime && mime->hasUrls();
    };
    hooks.onDrop = [this](const QList<QUrl> &urls, Qt::DropAction action,
                          const QPoint &pos) {
        const QModelIndex index = m_activeView->indexAt(pos);
        QString target = m_mode == Mode::Archive ? m_archiveDir : m_currentPath;
        if (index.isValid()) {
            const FileRow row =
                m_model->rowAt(m_proxy->mapToSource(index).row());
            if (row.isDir && !row.isDotDot)
                target = row.fullPath;
        }
        emit urlsDropped(urls, target, action);
    };
    table->hooks = hooks;
    list->hooks = hooks;

    for (QAbstractItemView *view : {static_cast<QAbstractItemView *>(table),
                                    static_cast<QAbstractItemView *>(list)}) {
        view->setModel(m_proxy);
        view->setSelectionBehavior(AppSettings::fullRowSelect()
                                       ? QAbstractItemView::SelectRows
                                       : QAbstractItemView::SelectItems);
        view->setSelectionMode(QAbstractItemView::ExtendedSelection);
        view->setEditTriggers(QAbstractItemView::NoEditTriggers);
        view->setContextMenuPolicy(Qt::CustomContextMenu);
        view->setDragEnabled(true);
        view->setAcceptDrops(true);
        view->setDropIndicatorShown(true);
        view->setDragDropMode(QAbstractItemView::DragDrop);
        view->setDefaultDropAction(Qt::CopyAction);
        view->setMouseTracking(true);
    }

    m_view->setSortingEnabled(true);
    m_view->sortByColumn(FileTableModel::ColName, Qt::AscendingOrder);
    m_view->verticalHeader()->setVisible(false);
    m_view->verticalHeader()->setDefaultSectionSize(22);
    m_view->horizontalHeader()->setStretchLastSection(false);
    m_view->setAlternatingRowColors(AppSettings::alternateRowColors());
    m_view->setShowGrid(AppSettings::showGrid());
    m_view->setWordWrap(false);
    m_view->setHorizontalScrollMode(QAbstractItemView::ScrollPerPixel);
    m_view->setColumnWidth(FileTableModel::ColName, 260);
    m_view->setColumnWidth(FileTableModel::ColSize, 90);
    m_view->setColumnWidth(FileTableModel::ColPacked, 90);
    m_view->setColumnWidth(FileTableModel::ColType, 160);
    m_view->setColumnWidth(FileTableModel::ColModified, 150);
    m_view->setColumnWidth(FileTableModel::ColAttributes, 130);
    m_view->setColumnWidth(FileTableModel::ColCRC, 110);

    // Icon / list modes: only the name is shown, the rest is in the tooltip
    // (that is what Windows 7-Zip does outside Details mode).
    list->setViewMode(QListView::IconMode);
    list->setResizeMode(QListView::Adjust);
    list->setWrapping(true);
    list->setUniformItemSizes(true);
    list->setIconSize(QSize(48, 48));
    list->setGridSize(QSize(110, 84));
    list->setMovement(QListView::Static);

    m_activeView = m_view;
    list->hide();

    // Options > Settings: single click opens the item under the cursor.
    m_singleClickOpen = AppSettings::singleClickOpen();
    const auto openAt = [this](const QModelIndex &index) {
        if (!m_singleClickOpen)
            return;
        emit openRequested(m_model->rowAt(m_proxy->mapToSource(index).row()));
    };
    connect(table, &QAbstractItemView::clicked, this, openAt);
    connect(list, &QAbstractItemView::clicked, this, openAt);

    // Context menu events are handled by the scroll area (proven to work);
    // the viewport coordinate conversion happens in the slot below.
    QHeaderView *header = m_view->horizontalHeader();
    header->setStretchLastSection(false);
    header->setSectionsClickable(true);
    header->setSectionResizeMode(FileTableModel::ColName, QHeaderView::Stretch);
    header->setSectionResizeMode(FileTableModel::ColSize, QHeaderView::Interactive);
    header->setSectionResizeMode(FileTableModel::ColPacked, QHeaderView::Interactive);
    header->setSectionResizeMode(FileTableModel::ColType, QHeaderView::Interactive);
    header->setSectionResizeMode(FileTableModel::ColModified, QHeaderView::Interactive);
    header->setSectionResizeMode(FileTableModel::ColAttributes, QHeaderView::Interactive);
    header->setSectionResizeMode(FileTableModel::ColCRC, QHeaderView::Interactive);
    m_view->setColumnWidth(FileTableModel::ColSize, 90);
    m_view->setColumnWidth(FileTableModel::ColPacked, 90);
    m_view->setColumnWidth(FileTableModel::ColType, 150);
    m_view->setColumnWidth(FileTableModel::ColModified, 140);
    m_view->setColumnWidth(FileTableModel::ColAttributes, 110);
    m_view->setColumnWidth(FileTableModel::ColCRC, 90);

    layout->addWidget(m_view, 1);
    layout->addWidget(m_listView, 1);

    // ---- status line ---------------------------------------------------
    m_statusLabel = new QLabel(this);
    m_statusLabel->setTextInteractionFlags(Qt::TextSelectableByMouse);
    layout->addWidget(m_statusLabel);

    // ---- connections ---------------------------------------------------
    connect(m_view, &QTableView::doubleClicked, this, &FilePanel::onDoubleClicked);
    connect(m_view, &QTableView::activated, this, &FilePanel::onDoubleClicked);
    // Right click: select the row under the cursor first (standard desktop
    // behaviour), then let the main window build the context menu.
    connect(m_view, &QWidget::customContextMenuRequested, this,
            [this](const QPoint &pos) {
                // pos is relative to the viewport (context menu events are
                // delivered to the viewport child widget and forwarded as is).
                const QModelIndex index = m_activeView->indexAt(pos);
                if (index.isValid()) {
                    const FileRow row =
                        m_model->rowAt(m_proxy->mapToSource(index).row());
                    if (row.isDotDot) {
                        // "..": no multi-selection, the menu only offers Up.
                        m_activeView->clearSelection();
                        m_activeView->setCurrentIndex(index);
                    } else if (!m_activeView->selectionModel()->isSelected(index)) {
                        // Right-click outside the selection selects just that
                        // row; right-click inside keeps the multi-selection.
                        m_activeView->setCurrentIndex(index);
                        m_activeView->selectionModel()->select(
                            index, QItemSelectionModel::ClearAndSelect
                                       | QItemSelectionModel::Rows);
                    }
                } else {
                    // Empty area: drop the selection so the folder menu shows.
                    m_activeView->clearSelection();
                }
                emit contextMenuRequested(m_activeView->viewport()->mapToGlobal(pos));
            });
    connect(m_activeView->selectionModel(), &QItemSelectionModel::selectionChanged,
            this, &FilePanel::onSelectionChanged);
    connect(m_model, &QAbstractTableModel::rowsInserted, this,
            [this](const QModelIndex &, int, int) { updateStatusText(); });
    connect(m_driveCombo, &QComboBox::activated, this,
            [this](int index) {
                const QString path = m_driveCombo->itemData(index).toString();
                if (!path.isEmpty()) {
                    closeArchive();
                    navigateTo(path);
                }
            });
    connect(m_pathEdit, &QLineEdit::returnPressed, this, [this]() {
        const QString target = m_pathEdit->text().trimmed();
        if (target.isEmpty())
            return;
        if (QFileInfo(target).isDir()) {
            closeArchive();
            navigateTo(target);
        } else if (QFileInfo::exists(target)) {
            emit archiveOpenRequested(target);
        }
    });
    connect(m_backButton, &QPushButton::clicked, this, &FilePanel::goBack);
    connect(m_upButton, &QPushButton::clicked, this, &FilePanel::goUp);
    connect(m_homeButton, &QPushButton::clicked, this, &FilePanel::goHome);
    connect(m_rootButton, &QPushButton::clicked, this, &FilePanel::goRoot);
    connect(m_refreshButton, &QPushButton::clicked, this, &FilePanel::refresh);

    updateDriveCombo();
}

// ---------------------------------------------------------------------------
// Navigation
// ---------------------------------------------------------------------------

void FilePanel::navigateTo(const QString &path)
{
    const QDir dir(path);
    if (!dir.exists()) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Directory does not exist:\n%1").arg(path));
        return;
    }
    const QString absolute = QDir::cleanPath(dir.absolutePath());
    if (!m_currentPath.isEmpty() && m_currentPath != absolute)
        m_history.append(m_currentPath);

    m_mode = Mode::Local;
    m_archiveFile.clear();
    m_archivePassword.clear();
    m_archiveDir.clear();
    m_archiveEntries.clear();
    m_archiveDirs.clear();
    m_currentPath = absolute;

    loadLocal(absolute);
    updatePathBar();
    updateDriveCombo();
    emit pathChanged(absolute);
    emit statusChanged();
}

// Flat View: one row per file below `innerDir`, name shown as the full
// path inside the archive (no folder rows, no "..").
// Flat View scans whole trees (a home directory can hold millions of
// files), so the walk runs on a worker thread and the table is filled when
// it is done.  Doing it here froze the whole application.
void FilePanel::loadLocalFlat(const QString &path)
{
    if (m_flatLoading)
        return;
    m_flatLoading = true;
    QApplication::setOverrideCursor(Qt::WaitCursor);
    m_statusLabel->setText(tr("Scanning %1 ...").arg(path));

    auto *watcher = new QFutureWatcher<QList<FileRow>>(this);
    const bool showHidden = AppSettings::showHidden();
    connect(watcher, &QFutureWatcherBase::finished, this,
            [this, watcher, path]() {
                const QList<FileRow> rows = watcher->result();
                watcher->deleteLater();
                m_flatLoading = false;
                QApplication::restoreOverrideCursor();
                // The panel may have moved elsewhere while scanning.
                if (m_mode == Mode::Local && m_currentPath == path) {
                    m_model->setRows(rows);
                    updateStatusText();
                    if (rows.size() >= kMaxFlatRows)
                        m_statusLabel->setText(
                            tr("Flat view is limited to %1 files.")
                                .arg(kMaxFlatRows));
                }
                emit statusChanged();
            });
    watcher->setFuture(QtConcurrent::run([path, showHidden]() {
        return FileScanner::scanFlat(path, showHidden, kMaxFlatRows);
    }));
}

void FilePanel::loadArchiveFlat(const QString &innerDir)
{
    QList<FileRow> rows;
    const QString prefix =
        innerDir.isEmpty() ? QString() : innerDir + QLatin1Char('/');

    for (const ArchiveEntry &entry : std::as_const(m_archiveEntries)) {
        if (entry.isDir)
            continue;
        if (!prefix.isEmpty() && !entry.path.startsWith(prefix))
            continue;

        FileRow row;
        row.name = entry.path;
        row.fullPath = entry.path;
        row.size = entry.size;
        row.packedSize = entry.packedSize;
        row.packedKnown = entry.packedKnown;
        row.modified = entry.modified;
        row.attributes = entry.attributes.isEmpty() ? entry.mode
                                                    : entry.attributes;
        row.crc = entry.crc;
        row.method = entry.method;
        row.encrypted = entry.encrypted;
        row.isSymLink = entry.isSymLink;
        row.isHardLink = entry.isHardLink;
        row.linkTarget = entry.symLinkTarget;
        row.isVirtualDir = false;
        row.type = FileScanner::typeNameForEntry(row);
        rows.append(row);
    }

    m_model->setRows(rows);
    updateStatusText();
    emit statusChanged();
}

void FilePanel::loadLocal(const QString &path)
{
    QList<FileRow> rows;

    if (m_flatView) {
        loadLocalFlat(path);
        return;
    }

    rows = FileScanner::scanDirectory(path, AppSettings::showHidden());

    QDir dir(path);
    if (dir.cdUp() && AppSettings::showDotDot()) {
        FileRow dotdot;
        dotdot.name = QStringLiteral("..");
        dotdot.fullPath = dir.absolutePath();
        dotdot.isDir = true;
        dotdot.isDotDot = true;
        dotdot.type = tr("File Folder");
        rows.prepend(dotdot);
    }
    m_model->setRows(rows);
    updateStatusText();
}

void FilePanel::refresh()
{
    if (m_mode == Mode::Local) {
        if (!m_currentPath.isEmpty())
            loadLocal(m_currentPath);
    } else {
        reloadArchive();
    }
    emit statusChanged();
}

// Watches the folder that is on screen and reloads it when something
// changes on disk.  Changes arrive in bursts, so the reload is debounced,
// and the selection is restored by name.
void FilePanel::setAutoRefresh(bool on)
{
    if (m_autoRefresh == on)
        return;
    m_autoRefresh = on;

    if (!m_watcher) {
        m_watcher = new QFileSystemWatcher(this);
        connect(m_watcher, &QFileSystemWatcher::directoryChanged, this,
                [this](const QString &) {
                    // One reload even when a tool touches many files.
                    m_refreshTimer->start(400);
                });
    }
    if (!m_refreshTimer) {
        m_refreshTimer = new QTimer(this);
        m_refreshTimer->setSingleShot(true);
        connect(m_refreshTimer, &QTimer::timeout, this, [this]() {
            if (m_mode != Mode::Local || m_currentPath.isEmpty())
                return;
            const QStringList selected = selectedNames();
            loadLocal(m_currentPath);
            restoreSelectionByName(selected);
        });
    }

    const QStringList watched = m_watcher->directories();
    if (!watched.isEmpty())
        m_watcher->removePaths(watched);
    if (m_autoRefresh && m_mode == Mode::Local && !m_currentPath.isEmpty())
        m_watcher->addPath(m_currentPath);
}

QStringList FilePanel::selectedNames() const
{
    QStringList names;
    for (const FileRow &row : selectedFileRows())
        names.append(row.fullPath);
    return names;
}

void FilePanel::restoreSelectionByName(const QStringList &paths)
{
    if (paths.isEmpty())
        return;
    const QSet<QString> wanted(paths.begin(), paths.end());
    QItemSelection selection;
    for (int row = 0; row < m_proxy->rowCount(); ++row) {
        const QModelIndex index = m_proxy->index(row, 0);
        const FileRow file = m_model->rowAt(m_proxy->mapToSource(index).row());
        if (wanted.contains(file.fullPath))
            selection.select(index, index);
    }
    if (!selection.isEmpty())
        m_activeView->selectionModel()->select(selection,
                                         QItemSelectionModel::Select
                                             | QItemSelectionModel::Rows);
}

// Switch between the four view modes of the Windows 7-Zip View menu.  The
// selection and the current row are carried over so the switch is not
// destructive.
// Options > Settings: show/hide the ".." item, real file icons, full row
// select and single-click to open.
void FilePanel::applyViewOptions()
{
    for (QAbstractItemView *view : {static_cast<QAbstractItemView *>(m_view),
                                    static_cast<QAbstractItemView *>(m_listView)}) {
        view->setSelectionBehavior(AppSettings::fullRowSelect()
                                       ? QAbstractItemView::SelectRows
                                       : QAbstractItemView::SelectItems);
    }
    // Single click to open is wired once when the view is built; the flag
    // is checked in the handler so it can be switched without a rebuild.
    m_singleClickOpen = AppSettings::singleClickOpen();
}

void FilePanel::setViewMode(ViewMode mode)
{
    if (m_viewMode == mode)
        return;

    const QStringList selected = selectedNames();
    QString current = currentFileRow().fullPath;
    m_viewMode = mode;

    if (mode == Details) {
        m_listView->hide();
        m_view->show();
        m_activeView = m_view;
    } else {
        m_view->hide();
        m_listView->show();
        m_activeView = m_listView;

        switch (mode) {
        case LargeIcons:
            m_listView->setViewMode(QListView::IconMode);
            m_listView->setIconSize(QSize(48, 48));
            m_listView->setGridSize(QSize(112, 86));
            break;
        case SmallIcons:
            m_listView->setViewMode(QListView::IconMode);
            m_listView->setIconSize(QSize(18, 18));
            m_listView->setGridSize(QSize(74, 34));
            break;
        case ListMode:
            m_listView->setViewMode(QListView::ListMode);
            m_listView->setIconSize(QSize(18, 18));
            m_listView->setGridSize(QSize(170, 24));
            break;
        case Details:
            break;
        }
    }

    restoreSelectionByName(selected);
    if (!current.isEmpty()) {
        for (int row = 0; row < m_proxy->rowCount(); ++row) {
            const QModelIndex index = m_proxy->index(row, 0);
            if (m_model->rowAt(m_proxy->mapToSource(index).row()).fullPath
                == current) {
                m_activeView->setCurrentIndex(index);
                break;
            }
        }
    }
    m_activeView->setFocus();
    emit statusChanged();
}

void FilePanel::setFlatView(bool on)
{
    if (m_flatView == on)
        return;
    m_flatView = on;
    if (m_mode == Mode::Archive)
        loadArchiveDir(m_archiveDir);
    else if (!m_currentPath.isEmpty())
        loadLocal(m_currentPath);
    emit statusChanged();
}

void FilePanel::reloadArchive()
{
    if (m_archiveFile.isEmpty() || m_loading)
        return;
    m_loading = true;
    startArchiveListing(m_archiveFile, m_archivePassword, true);
}

void FilePanel::toggleCurrentSelection()
{
    const QModelIndex index = m_activeView->currentIndex();
    if (!index.isValid())
        return;

    const QModelIndex source = m_proxy->mapToSource(index);
    const QItemSelectionModel::SelectionFlags flags =
        m_activeView->selectionModel()->isSelected(index)
            ? QItemSelectionModel::Deselect
            : QItemSelectionModel::Select;
    m_activeView->selectionModel()->select(
        index, flags | QItemSelectionModel::Rows);

    // Move on to the next row so several items can be picked in a row.
    const QModelIndex next = m_proxy->index(index.row() + 1, index.column());
    if (next.isValid())
        m_activeView->setCurrentIndex(next);
    (void)source;
}

void FilePanel::sortBy(int column)
{
    if (column < 0 || column >= FileTableModel::ColCount)
        return;
    // Sort through the proxy so the table and the icon/list view agree.
    m_proxy->sort(column, Qt::AscendingOrder);
    m_view->setSortingEnabled(true);
    m_view->sortByColumn(column, Qt::AscendingOrder);
}

void FilePanel::setUnsorted()
{
    // Sorting off: the proxy keeps the order the listing came in.
    m_view->setSortingEnabled(false);
    m_proxy->sort(-1);
}

void FilePanel::goUp()
{
    if (m_mode == Mode::Archive) {
        if (!m_archiveDir.isEmpty()) {
            const qsizetype slash = m_archiveDir.lastIndexOf(QLatin1Char('/'));
            loadArchiveDir(slash < 0 ? QString() : m_archiveDir.left(slash));
        }
        return;
    }
    QDir dir(m_currentPath);
    if (dir.cdUp())
        navigateTo(dir.absolutePath());
}

void FilePanel::goBack()
{
    if (m_history.isEmpty())
        return;
    const QString previous = m_history.takeLast();
    if (QFileInfo(previous).isDir()) {
        const QString keep = m_currentPath;
        navigateTo(previous);
        // navigateTo pushed "keep" onto the history; drop it again so Back
        // behaves like a browser history entry.
        if (!m_history.isEmpty() && m_history.last() == keep)
            m_history.removeLast();
    } else {
        openArchive(previous);
    }
}

void FilePanel::goHome()
{
    closeArchive();
    navigateTo(QDir::homePath());
}

void FilePanel::goRoot()
{
    closeArchive();
    navigateTo(QStringLiteral("/"));
}

void FilePanel::updatePathBar()
{
    if (m_mode == Mode::Archive) {
        const QString shown = m_archiveDir.isEmpty()
                                  ? m_archiveFile
                                  : m_archiveFile + QStringLiteral("/") + m_archiveDir;
        m_pathEdit->setText(shown);
    } else {
        m_pathEdit->setText(m_currentPath);
    }
}

void FilePanel::updateDriveCombo()
{
    m_driveCombo->clear();
    for (const FileScanner::Mount &mount : FileScanner::mountPoints()) {
        m_driveCombo->addItem(
            QStringLiteral("%1 (%2)").arg(mount.label, mount.path), mount.path);
        if (mount.path == m_currentPath)
            m_driveCombo->setCurrentIndex(m_driveCombo->count() - 1);
    }
}

// ---------------------------------------------------------------------------
// Archive browsing
// ---------------------------------------------------------------------------

void FilePanel::openArchive(const QString &archivePath)
{
    const QString first = SevenZ::firstVolume(archivePath);
    if (m_loading)
        return;
    m_loading = true;

    startArchiveListing(first, QString());
}

void FilePanel::startArchiveListing(const QString &archivePath,
                                    const QString &password, bool keepDir)
{
    auto *watcher = new QFutureWatcher<QVector<ArchiveEntry>>(this);
    auto *errorStore = new QString;

    connect(watcher, &QFutureWatcherBase::finished, this,
            [this, watcher, archivePath, password, keepDir, errorStore]() {
                const QVector<ArchiveEntry> entries = watcher->result();
                watcher->deleteLater();
                m_loading = false;

                if (entries.isEmpty()) {
                    const QString error = *errorStore;
                    delete errorStore;

                    // Encrypted header: ask for a password and retry once.
                    if (password.isEmpty()) {
                        PasswordDialog dialog(PasswordDialog::Prompt, this);
                        dialog.setWindowTitle(tr("Password required"));
                        if (dialog.exec() == QDialog::Accepted
                            && !dialog.password().isEmpty()) {
                            m_loading = true;
                            startArchiveListing(archivePath, dialog.password());
                            return;
                        }
                    }
                    QMessageBox::warning(
                        this, tr("7zipShell"),
                        error.isEmpty()
                            ? tr("Cannot open archive:\n%1").arg(archivePath)
                            : tr("Cannot open archive:\n%1\n\n%2")
                                  .arg(archivePath, error));
                    return;
                }
                delete errorStore;

                if (!m_currentPath.isEmpty() && m_mode == Mode::Local)
                    m_history.append(m_currentPath);
                m_mode = Mode::Archive;
                m_archiveFile = archivePath;
                m_archivePassword = password;
                m_archiveEntries = entries;
                rebuildArchiveRows();
                loadArchiveDir(keepDir ? m_archiveDir : QString());
                updatePathBar();
                emit statusChanged();
            });

    watcher->setFuture(QtConcurrent::run([archivePath, password, errorStore]() {
        QVector<ArchiveEntry> entries;
        SevenZ::list(archivePath, &entries, errorStore, password);
        return entries;
    }));
}

void FilePanel::enterArchiveDir(const QString &innerDir)
{
    if (m_mode != Mode::Archive)
        return;
    loadArchiveDir(innerDir);
    updatePathBar();
}

void FilePanel::closeArchive()
{
    if (m_mode != Mode::Archive)
        return;
    m_mode = Mode::Local;
    m_archiveFile.clear();
    m_archivePassword.clear();
    m_archiveDir.clear();
    m_archiveEntries.clear();
    m_archiveDirs.clear();
}

void FilePanel::rebuildArchiveRows()
{
    m_archiveDirs.clear();
    for (const ArchiveEntry &entry : std::as_const(m_archiveEntries)) {
        QString path = entry.path;
        while (path.endsWith(QLatin1Char('/')))
            path.chop(1);
        if (entry.isDir)
            m_archiveDirs.insert(path);

        // Implied intermediate directories.
        qsizetype slash = path.indexOf(QLatin1Char('/'));
        while (slash > 0) {
            m_archiveDirs.insert(path.left(slash));
            slash = path.indexOf(QLatin1Char('/'), slash + 1);
        }
    }
}

void FilePanel::loadArchiveDir(const QString &innerDir)
{
    m_archiveDir = innerDir;

    if (m_flatView) {
        loadArchiveFlat(innerDir);
        return;
    }

    QList<FileRow> rows;

    // ".." row (except at the archive root); Options > Settings can hide it.
    if (!innerDir.isEmpty() && AppSettings::showDotDot()) {
        FileRow dotdot;
        dotdot.name = QStringLiteral("..");
        dotdot.isDir = true;
        dotdot.isDotDot = true;
        dotdot.isVirtualDir = true;
        dotdot.type = tr("File Folder");
        rows.append(dotdot);
    }

    // Directories (explicit and implied)
    const QString prefix = innerDir.isEmpty()
                               ? QString()
                               : innerDir + QLatin1Char('/');
    QSet<QString> emitted;
    for (const QString &dirPath : std::as_const(m_archiveDirs)) {
        if (dirPath == innerDir)
            continue;
        if (!prefix.isEmpty() && !dirPath.startsWith(prefix))
            continue;
        const QString rest = prefix.isEmpty() ? dirPath : dirPath.mid(prefix.size());
        if (rest.isEmpty() || rest.contains(QLatin1Char('/')))
            continue;
        if (emitted.contains(rest))
            continue;
        emitted.insert(rest);

        FileRow row;
        row.name = rest;
        row.fullPath = dirPath;
        row.isDir = true;
        row.type = tr("File Folder");
        row.isVirtualDir = true;
        rows.append(row);
    }

    // Files
    for (const ArchiveEntry &entry : std::as_const(m_archiveEntries)) {
        if (entry.isDir)
            continue;
        if (!entry.isDirectChildOf(innerDir))
            continue;

        FileRow row;
        row.name = entry.name;
        row.fullPath = entry.path;
        row.size = entry.size;
        row.packedSize = entry.packedSize;
        row.packedKnown = entry.packedKnown;
        row.modified = entry.modified;
        row.attributes = entry.attributes.isEmpty() ? entry.mode : entry.attributes;
        row.crc = entry.crc;
        row.method = entry.method;
        row.encrypted = entry.encrypted;
        row.isSymLink = entry.isSymLink;
        row.isHardLink = entry.isHardLink;
        row.linkTarget = entry.symLinkTarget;
        row.isVirtualDir = false;
        row.type = FileScanner::typeNameForEntry(row);
        rows.append(row);
    }

    m_model->setRows(rows);
    updateStatusText();
    emit statusChanged();
}

// ---------------------------------------------------------------------------
// Selection helpers
// ---------------------------------------------------------------------------

QList<int> FilePanel::selectedModelRows() const
{
    QList<int> result;
    const QModelIndexList indexes = m_activeView->selectionModel()->selectedRows();
    result.reserve(indexes.size());
    for (const QModelIndex &index : indexes)
        result.append(m_proxy->mapToSource(index).row());
    std::sort(result.begin(), result.end());
    return result;
}

QList<FileRow> FilePanel::selectedFileRows() const
{
    QList<FileRow> result;
    for (int row : selectedModelRows()) {
        const FileRow fileRow = m_model->rowAt(row);
        if (!fileRow.isDotDot)
            result.append(fileRow);
    }
    return result;
}

QList<FileRow> FilePanel::allFileRows() const
{
    QList<FileRow> result;
    const QList<FileRow> &rows = m_model->rows();
    for (const FileRow &row : rows) {
        if (!row.isDotDot)
            result.append(row);
    }
    return result;
}

FileRow FilePanel::currentFileRow() const
{
    const QModelIndex current = m_activeView->currentIndex();
    if (!current.isValid())
        return {};
    return m_model->rowAt(m_proxy->mapToSource(current).row());
}

void FilePanel::selectAll()
{
    m_activeView->selectAll();
}

void FilePanel::deselectAll()
{
    m_activeView->clearSelection();
}

void FilePanel::invertSelection()
{
    QItemSelection selection;
    const int rows = m_proxy->rowCount();
    for (int i = 0; i < rows; ++i) {
        const QModelIndex index = m_proxy->index(i, 0);
        if (!m_activeView->selectionModel()->isSelected(index))
            selection.select(index, index);
    }
    m_activeView->selectionModel()->select(selection,
                                     QItemSelectionModel::Toggle | QItemSelectionModel::Rows);
}

void FilePanel::selectByMask(const QString &pattern, bool select)
{
    const QRegularExpression regex(
        QRegularExpression::wildcardToRegularExpression(pattern),
        QRegularExpression::CaseInsensitiveOption);

    QItemSelection selection;
    const int rows = m_proxy->rowCount();
    for (int i = 0; i < rows; ++i) {
        const QModelIndex index = m_proxy->index(i, 0);
        const FileRow row = m_model->rowAt(m_proxy->mapToSource(index).row());
        if (row.isDotDot)
            continue;
        if (regex.match(row.name).hasMatch())
            selection.select(index, index);
    }
    m_activeView->selectionModel()->select(
        selection, select ? QItemSelectionModel::Select
                          : QItemSelectionModel::Deselect | QItemSelectionModel::Rows);
}

void FilePanel::selectByExtension(bool select)
{
    const FileRow current = currentFileRow();
    if (current.name.isEmpty())
        return;
    const QString suffix = QFileInfo(current.name).suffix();
    if (suffix.isEmpty())
        return;
    selectByMask(QStringLiteral("*.%1").arg(suffix), select);
}

void FilePanel::selectFirstRow()
{
    const int rows = m_proxy->rowCount();
    for (int i = 0; i < rows; ++i) {
        const QModelIndex index = m_proxy->index(i, 0);
        const FileRow row = m_model->rowAt(m_proxy->mapToSource(index).row());
        if (row.isDotDot)
            continue;
        m_activeView->setCurrentIndex(index);
        m_activeView->selectionModel()->select(
            index, QItemSelectionModel::ClearAndSelect | QItemSelectionModel::Rows);
        return;
    }
}

// Drag the selected rows out of the panel.  Local files are dragged as
// their real URLs; entries inside an archive are extracted to a temporary
// folder first so the drop target receives real files (that is what Windows
// 7-Zip does as well).  The temporary folder lives until the next drag.
void FilePanel::startRowDrag()
{
    QList<FileRow> rows;
    for (const FileRow &row : selectedFileRows()) {
        if (!row.isDotDot && !row.name.isEmpty())
            rows.append(row);
    }
    if (rows.isEmpty())
        return;

    QMimeData *mime = new QMimeData;
    QList<QUrl> urls;

    if (m_mode == Mode::Local) {
        for (const FileRow &row : rows) {
            if (row.isDotDot)
                continue;
            urls.append(QUrl::fromLocalFile(row.fullPath));
        }
    } else {
        auto temp = std::make_shared<QTemporaryDir>();
        if (!temp->isValid()) {
            delete mime;
            return;
        }

        QStringList args{QStringLiteral("x"), QStringLiteral("-y"),
                         QStringLiteral("-o") + temp->path()};
        if (!m_archivePassword.isEmpty())
            args << QStringLiteral("-p%1").arg(m_archivePassword);
        args << QStringLiteral("--") << m_archiveFile;
        QStringList items;
        for (const FileRow &row : rows) {
            if (row.isDotDot)
                continue;
            items.append(row.fullPath);
        }
        if (items.isEmpty()) {
            delete mime;
            return;
        }
        args << items;

        QProcess proc;
        proc.start(SevenZ::executable(), args);
        if (!proc.waitForFinished(-1) || proc.exitCode() != 0) {
            delete mime;
            return;
        }

        // Keep the extracted files around for the whole drag & drop.
        m_dragTemp = temp;
        for (const QString &item : items) {
            const QString path = QDir(temp->path()).filePath(item);
            if (QFileInfo::exists(path))
                urls.append(QUrl::fromLocalFile(path));
        }
    }

    if (urls.isEmpty()) {
        delete mime;
        return;
    }

    mime->setUrls(urls);
    auto *drag = new QDrag(m_view);
    drag->setMimeData(mime);
    drag->setPixmap(style()->standardIcon(QStyle::SP_FileIcon).pixmap(24, 24));
    drag->exec(Qt::CopyAction | Qt::MoveAction | Qt::LinkAction);
    m_dragTemp.reset();
}

void FilePanel::debugSendContextMenu()
{
    const QModelIndex index = m_activeView->currentIndex();
    if (!index.isValid())
        selectFirstRow();
    const QPoint pos = m_activeView->visualRect(m_activeView->currentIndex()).center();
    QContextMenuEvent event(QContextMenuEvent::Mouse, pos,
                            m_activeView->viewport()->mapToGlobal(pos));
    QApplication::sendEvent(m_activeView->viewport(), &event);
}

void FilePanel::debugSelectRowsByName(const QString &needle)
{
    m_activeView->clearSelection();
    QItemSelection selection;
    QModelIndex first;
    for (int row = 0; row < m_proxy->rowCount(); ++row) {
        const QModelIndex index = m_proxy->index(row, 0);
        const FileRow fileRow =
            m_model->rowAt(m_proxy->mapToSource(index).row());
        if (fileRow.name.contains(needle, Qt::CaseInsensitive)) {
            selection.select(index, index);
            if (!first.isValid())
                first = index;
        }
    }
    if (first.isValid()) {
        m_activeView->setCurrentIndex(first);
        m_activeView->selectionModel()->select(
            selection,
            QItemSelectionModel::ClearAndSelect | QItemSelectionModel::Rows);
    }
}

void FilePanel::setFocusToView()
{
    m_activeView->setFocus();
}

// ---------------------------------------------------------------------------
// Slots
// ---------------------------------------------------------------------------

void FilePanel::onDoubleClicked(const QModelIndex &index)
{
    const FileRow row = m_model->rowAt(m_proxy->mapToSource(index).row());
    if (row.name.isEmpty())
        return;

    if (row.isDotDot) {
        goUp();
        return;
    }
    emit openRequested(row);
}

void FilePanel::onSelectionChanged()
{
    updateStatusText();
    emit statusChanged();
}

void FilePanel::updateStatusText()
{
    const QList<int> selected = selectedModelRows();
    const FileTableModel::Totals selectedTotals = m_model->totalsFor(selected);
    const FileTableModel::Totals allTotals = m_model->totalsFor({});

    if (selected.isEmpty()) {
        m_statusLabel->setText(
            tr("Files: %1  Folders: %2  Size: %3")
                .arg(allTotals.files)
                .arg(allTotals.folders)
                .arg(FileScanner::formatSize(allTotals.size)));
    } else {
        m_statusLabel->setText(
            tr("%1 selected  Size: %2  Compressed: %3")
                .arg(selected.size())
                .arg(FileScanner::formatSize(selectedTotals.size))
                .arg(FileScanner::formatSize(selectedTotals.packedSize)));
    }
}
