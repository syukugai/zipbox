#pragma once

#include "engine/ArchiveEntry.h"
#include "engine/FileRow.h"
#include "ui/FileTableModel.h"

#include <QUrl>

#include <memory>
#include <QWidget>

class QAbstractItemView;
class QComboBox;
class QDrag;
class QListView;
class QMimeData;
class QSortFilterProxyModel;
class QTableView;
class QLineEdit;
class QLabel;
class QPushButton;

// One side of the main window: mount combo + path bar + file table.
// Works in two modes:
//   LocalMode   - browses the Linux file system
//   ArchiveMode - browses the inside of an archive (read only)
class FilePanel : public QWidget
{
    Q_OBJECT
public:
    enum class Mode { Local, Archive };

    explicit FilePanel(QWidget *parent = nullptr);

    void navigateTo(const QString &path);
    void refresh();
    void goUp();
    void goBack();
    void goHome();
    void goRoot();

    void openArchive(const QString &archivePath);
    void closeArchive();
    void enterArchiveDir(const QString &innerDir);

    Mode mode() const { return m_mode; }
    bool isArchiveMode() const { return m_mode == Mode::Archive; }
    QString currentPath() const { return m_currentPath; }
    QString archiveFilePath() const { return m_archiveFile; }
    QString archiveInnerDir() const { return m_archiveDir; }
    QString archivePassword() const { return m_archivePassword; }

    // Re-read the archive listing in place, keeping the current folder and
    // the password.  Used after the archive was modified.
    void reloadArchive();

    // Flat View (View > Flat View): show every file below the current
    // folder in one list instead of one directory level.
    void setFlatView(bool on);
    bool isFlatView() const { return m_flatView; }

    // Auto Refresh: reload the listing when the folder changes on disk.
    void setAutoRefresh(bool on);
    bool autoRefreshEnabled() const { return m_autoRefresh; }

    // View mode (View > Large Icons / Small Icons / List / Details).
    enum ViewMode { LargeIcons, SmallIcons, ListMode, Details };
    void setViewMode(ViewMode mode);

    // Re-reads the Options > Settings choices that affect the view.
    void applyViewOptions();
    ViewMode viewMode() const { return m_viewMode; }

    // Folders visited in this panel (View > Folders History).
    QStringList history() const { return m_history; }

    // Selection
    QList<int> selectedModelRows() const;
    QList<FileRow> selectedFileRows() const;
    QList<FileRow> allFileRows() const;
    FileRow currentFileRow() const;

    // Selection commands (7-Zip numeric keypad behaviour)
    void selectAll();
    void deselectAll();
    void invertSelection();
    void selectByMask(const QString &pattern, bool select);
    void selectByExtension(bool select);
    void toggleCurrentSelection();
    QStringList selectedNames() const;
    void restoreSelectionByName(const QStringList &paths);

    // Sorting (View > Sort by ...).  column is a FileTableModel column;
    // -1 restores the order the listing came in.
    void sortBy(int column);
    void setUnsorted();
    void selectFirstRow();

    // Smoke-test helpers: dispatch a real context-menu event over the first
    // row so the whole right-click path (hit test -> selection -> menu) runs.
    void debugSendContextMenu();
    void startRowDrag();
    void debugSelectRowsByName(const QString &needle);

    void setFocusToView();

signals:
    // Files were dropped onto the panel (from another application or from
    // the other panel).  `targetDir` is the directory that received them:
    // the current folder, or the folder row that was under the cursor.
    void urlsDropped(const QList<QUrl> &urls, const QString &targetDir,
                     Qt::DropAction action);

    // Dragging out needs the panel to produce real files (entries inside an
    // archive are extracted to a temporary folder first).
    void dragRequested();

    // Tab was pressed inside the file list (switch to the other panel).
    void tabPressed();
    void statusChanged();
    void pathChanged(const QString &path);
    void openRequested(const FileRow &row);
    void archiveOpenRequested(const QString &archivePath);
    void contextMenuRequested(const QPoint &globalPos);

private:
    void buildUi();
    void loadLocal(const QString &path);
    void loadArchiveDir(const QString &innerDir);
    void loadArchiveFlat(const QString &innerDir);
    void loadLocalFlat(const QString &path);
    void startArchiveListing(const QString &archivePath, const QString &password,
                             bool keepDir = false);
    void rebuildArchiveRows();
    void updatePathBar();
    void updateDriveCombo();
    void updateStatusText();
    void onDoubleClicked(const QModelIndex &index);
    void onSelectionChanged();

    // UI
    QComboBox *m_driveCombo = nullptr;
    QLineEdit *m_pathEdit = nullptr;
    QPushButton *m_clearButton = nullptr;
    QPushButton *m_backButton = nullptr;
    QPushButton *m_upButton = nullptr;
    QPushButton *m_homeButton = nullptr;
    QPushButton *m_rootButton = nullptr;
    QPushButton *m_refreshButton = nullptr;
    QTableView *m_view = nullptr;          // Details
    QListView *m_listView = nullptr;       // icons / list
    QAbstractItemView *m_activeView = nullptr;
    ViewMode m_viewMode = Details;
    std::shared_ptr<void> m_dragTemp;   // keeps the extraction dir alive
    QLabel *m_statusLabel = nullptr;

    FileTableModel *m_model = nullptr;
    QSortFilterProxyModel *m_proxy = nullptr;

    // State
    Mode m_mode = Mode::Local;
    QString m_currentPath;
    QString m_archiveFile;
    QString m_archivePassword;
    bool m_flatView = false;
    bool m_autoRefresh = false;
    bool m_singleClickOpen = false;
    class QFileSystemWatcher *m_watcher = nullptr;
    class QTimer *m_refreshTimer = nullptr;
    bool m_flatLoading = false;
    QString m_archiveDir;                      // current dir inside archive
    QVector<ArchiveEntry> m_archiveEntries;    // full listing
    QSet<QString> m_archiveDirs;               // explicit + implied directories
    QStringList m_history;
    bool m_loading = false;
};
