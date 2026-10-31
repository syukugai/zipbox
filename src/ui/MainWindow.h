#pragma once

#include "engine/ArchiveJob.h"
#include "engine/FileRow.h"

#include <QMainWindow>
#include <QQueue>
#include <QUrl>
#include <memory>

class FilePanel;
class QLabel;
class QMenu;
class QSplitter;

class MainWindow : public QMainWindow
{
    Q_OBJECT
public:
    explicit MainWindow(QWidget *parent = nullptr);
    ~MainWindow() override;

protected:
    void closeEvent(QCloseEvent *event) override;

public slots:
    // Open a directory (navigate) or an archive (browse inside) in the
    // active panel.  Used by CLI args and by the screenshot smoke test.
    void openPath(const QString &path);

    // Carry the two panels over to a rebuilt window (language switch).
    void restorePanelState(const QString &left, const QString &right);

    // Smoke-test helper: pop the context menu of the active panel at a
    // visible position (used by --screenshot with SEVENZIP_GUI_MENU_SHOT).
    void debugShowContextMenu();

    // File-manager integration (Nautilus / Dolphin): run one action on the
    // given paths without showing the main window, then quit.  `argument`
    // is the destination folder, archive name or checksum method.
    void runShellAction(const QString &action, const QStringList &paths,
                        const QString &argument = {});

private slots:
    // File
    void openArchive();
    void closeArchive();
    void openInside();
    void openOutside();
    void openInNewWindow();
    void goUpOneLevel();
    void addToArchive();
    void addToArchiveQuick();
    void addFilesToArchive();
    void extractArchive();
    void testArchive();
    void testSelectedArchives();
    void viewFile();
    void editFile();
    void fileProperties();
    void renameFile();
    void deleteFiles();
    void newFolder();
    void moveFiles();
    void createSelfExtractor();
    void splitFile();
    void combineFile();
    void createFile();
    void createLink();
    void toggleFlatView();
    void showFoldersHistory();
    void addFavorite();
    void removeFavorite();
    void openBookmark(int index);
    void setBookmark(int index);

    // Edit
    void selectAllFiles();
    void deselectAllFiles();
    void invertSelection();
    void selectByMask();
    void deselectByMask();
    void selectByType();
    void deselectByType();
    void switchPanel();
    void sortByColumn(int column);
    void setViewMode(int mode);

    // View
    void toggleDualPanel();
    void toggleHidden();
    void refreshPanels();
    void changeLanguage();
    void changeLanguageTo(const QString &language);

    // Tools
    void showBenchmark();
    void showOptions();

    void onOpenRequested(const FileRow &row);
    void onArchiveOpenRequested(const QString &path);
    void showPanelContextMenu(FilePanel *panel, const QPoint &globalPos);

    // Extraction helpers used by the context menu.  All of them work on the
    // whole selection, so a multi-selection of archives is handled too.
    void extractSelectionHere();
    void extractSelectionToFolder();
    void extractSelectionToOtherPanel();
    void extractSelectionWithDialog();
    void copyPathToClipboard();
    void copyNamesToClipboard();
    void diffFiles();
    void createChecksumFile();
    void testChecksumFile();
    // `method` is passed to "7z h -scrc<method>", `label` is what the user
    // sees (e.g. "SHA-256" for the method "SHA256").
    void computeChecksums(const QString &method, const QString &label = {});
    QList<QPair<QString, QStringList>> extractionTargets(FilePanel *panel) const;
    QString contextDestination(FilePanel *panel) const;

private:
    void buildActions();
    void buildMenus();
    void buildToolbar();
    void updateStatus();
    FilePanel *activePanel() const;
    FilePanel *inactivePanel() const;
    void setActivePanel(FilePanel *panel);

    void runJob(const ArchiveJob::Request &jobRequest);
    void runJobs(const QList<ArchiveJob::Request> &requests);
    bool ensureEngineAvailable();

    // Shell integration helpers.
    void finishShellAction();
    QString shellDefaultArchiveName(const QStringList &paths) const;

    // Files dropped onto a panel (drag & drop).
    void onUrlsDropped(const QList<QUrl> &urls, const QString &targetDir,
                       Qt::DropAction action);

    // Archive editing (only for formats 7-Zip can update).
    // Adds local files to `archive`, under `innerDir`.  `keepAlive` keeps
    // caller-owned temporary files (the extracted tree) alive until the
    // asynchronous job is done - the staged tree points into them.
    void appendToArchive(const QString &archive, const QString &innerDir,
                         const QStringList &localPaths, const QString &password,
                         std::shared_ptr<void> keepAlive = {});
    void deleteArchiveEntries();
    void renameArchiveEntry();
    void createFolderInArchive();
    void copyArchiveEntries(bool move);
    ArchiveJob::Request stageWithoutPaths(ArchiveJob::Request request);
    bool archiveIsWritable(FilePanel *panel);

    void copySelected(bool move);
    QStringList selectedPathsForPanel(FilePanel *panel) const;

    QSplitter *m_splitter = nullptr;
    FilePanel *m_leftPanel = nullptr;
    FilePanel *m_rightPanel = nullptr;
    FilePanel *m_active = nullptr;
    QLabel *m_statusLabel = nullptr;

    // Batches (multi-archive extract / test) run one job at a time.
    QQueue<ArchiveJob::Request> m_jobQueue;

    // Shell integration: quit once the (batch) operation is done.
    bool m_shellMode = false;

    // Actions
    QAction *m_openArchiveAction = nullptr;
    QAction *m_closeArchiveAction = nullptr;
    QAction *m_openInsideAction = nullptr;
    QAction *m_openOutsideAction = nullptr;
    QAction *m_upAction = nullptr;
    QAction *m_addAction = nullptr;
    QAction *m_addFilesAction = nullptr;
    QAction *m_sfxAction = nullptr;
    QAction *m_splitAction = nullptr;
    QAction *m_combineAction = nullptr;
    QAction *m_createFileAction = nullptr;
    QAction *m_linkAction = nullptr;
    QAction *m_selectTypeAction = nullptr;
    QAction *m_deselectTypeAction = nullptr;
    QAction *m_flatViewAction = nullptr;
    QAction *m_autoRefreshAction = nullptr;
    QAction *m_viewModeActions[4] = {nullptr, nullptr, nullptr, nullptr};
    QAction *m_historyAction = nullptr;
    QMenu *m_favoritesMenu = nullptr;
    QAction *m_copyToAction = nullptr;
    QAction *m_moveToAction = nullptr;
    QAction *m_extractAction = nullptr;
    QAction *m_testAction = nullptr;
    QAction *m_viewAction = nullptr;
    QAction *m_editAction = nullptr;
    QAction *m_propertiesAction = nullptr;
    QAction *m_copyNameAction = nullptr;
    QAction *m_diffAction = nullptr;
    QAction *m_createChecksumAction = nullptr;
    QAction *m_testChecksumAction = nullptr;
    QAction *m_renameAction = nullptr;
    QAction *m_deleteAction = nullptr;
    QAction *m_newFolderAction = nullptr;
    QAction *m_dualPanelAction = nullptr;
    QAction *m_hiddenAction = nullptr;
    QAction *m_benchmarkAction = nullptr;
    QAction *m_optionsAction = nullptr;
    QAction *m_selectAllAction = nullptr;
    QAction *m_deselectAction = nullptr;
    QAction *m_invertAction = nullptr;
    QAction *m_selectMaskAction = nullptr;
    QAction *m_deselectMaskAction = nullptr;
    QAction *m_refreshAction = nullptr;
    QAction *m_moveAction = nullptr;
};
