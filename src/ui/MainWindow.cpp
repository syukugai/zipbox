#include "ui/MainWindow.h"
#include "app/AppSettings.h"
#include "app/Theme.h"
#include "app/Translation.h"
#include "engine/FileScanner.h"
#include "engine/FileSplitter.h"
#include "engine/FileSfx.h"
#include "engine/SevenZ.h"
#include "ui/FilePanel.h"
#include "ui/dialogs/AddArchiveDialog.h"
#include "ui/dialogs/BenchmarkDialog.h"
#include "ui/dialogs/ChecksumDialog.h"
#include "ui/dialogs/ExtractDialog.h"
#include "ui/dialogs/OptionsDialog.h"
#include "ui/dialogs/PasswordDialog.h"
#include "ui/dialogs/ProgressDialog.h"
#include "ui/dialogs/PropertiesDialog.h"
#include "ui/viewers/FileViewer.h"

#include <QAction>
#include <QApplication>
#include <QCloseEvent>
#include <QClipboard>
#include <QComboBox>
#include <QDesktopServices>
#include <QDir>
#include <QDialogButtonBox>
#include <QDirIterator>
#include <QFile>
#include <QFileDialog>
#include <QFormLayout>
#include <QFileInfo>
#include <QIcon>
#include <QInputDialog>
#include <QLabel>
#include <QListWidget>
#include <QPushButton>
#include <QMenu>
#include <QMenuBar>
#include <QMessageBox>
#include <QProcess>
#include <QProgressDialog>
#include <QSplitter>
#include <QStatusBar>
#include <QStorageInfo>
#include <QStyle>
#include <QTemporaryDir>
#include <QTimer>
#include <QToolBar>
#include <QUrl>
#include <QVBoxLayout>

#include <cerrno>
#include <cstring>
#include <memory>

namespace {

// Extract the given archive entries into a fresh temporary folder, keeping
// their paths.  Used to copy/move entries inside an archive: 7-Zip has no
// "copy within archive" command, so the entries are unpacked and added
// again at the new place.
bool extractEntriesToTemp(const QString &archive, const QStringList &items,
                          const QString &password,
                          std::shared_ptr<QTemporaryDir> *out)
{
    auto temp = std::make_shared<QTemporaryDir>();
    if (!temp->isValid())
        return false;

    QStringList args{QStringLiteral("x"), QStringLiteral("-y"),
                     QStringLiteral("-o") + temp->path()};
    if (!password.isEmpty())
        args << QStringLiteral("-p%1").arg(password);
    args << QStringLiteral("--") << archive << items;

    QProcess proc;
    proc.start(SevenZ::executable(), args);
    if (!proc.waitForFinished(-1) || proc.exitCode() != 0)
        return false;

    *out = temp;
    return true;
}

QString defaultArchiveName(const QList<FileRow> &rows, const QString &dir,
                           const QString &format)
{
    QString base = QStringLiteral("archive");
    if (rows.size() == 1 && !rows.first().isDir) {
        base = QFileInfo(rows.first().name).completeBaseName();
    } else if (rows.size() == 1 && rows.first().isDir) {
        base = rows.first().name;
    } else if (rows.size() > 1) {
        base = QFileInfo(dir).fileName();
    }
    if (base.isEmpty())
        base = QStringLiteral("archive");
    const QString ext = format.isEmpty() ? QStringLiteral("7z") : format;
    return QDir(dir).filePath(base + QLatin1Char('.') + ext);
}

bool isArchiveFile(const QString &path)
{
    static const QStringList exts{
        QStringLiteral("7z"),  QStringLiteral("zip"), QStringLiteral("rar"),
        QStringLiteral("tar"), QStringLiteral("gz"),  QStringLiteral("tgz"),
        QStringLiteral("bz2"), QStringLiteral("xz"),  QStringLiteral("lzma"),
        QStringLiteral("cab"), QStringLiteral("iso"), QStringLiteral("wim"),
        QStringLiteral("001"), QStringLiteral("7z.001"),
    };
    const QFileInfo info(path);
    return exts.contains(info.suffix().toLower())
           || exts.contains(info.completeSuffix().toLower());
}

bool copyRecursively(const QString &src, const QString &dst, QString *error)
{
    QFileInfo info(src);
    if (info.isDir()) {
        QDir dstDir(dst);
        if (!dstDir.exists() && !QDir().mkpath(dst)) {
            if (error)
                *error = QObject::tr("Cannot create directory: %1").arg(dst);
            return false;
        }
        const QFileInfoList entries =
            QDir(src).entryInfoList(QDir::AllEntries | QDir::NoDotAndDotDot
                                    | QDir::Hidden | QDir::System);
        for (const QFileInfo &child : entries) {
            if (!copyRecursively(child.absoluteFilePath(),
                                 QDir(dst).filePath(child.fileName()), error))
                return false;
        }
        return true;
    }
    QFile::remove(dst);
    if (!QFile::copy(src, dst)) {
        if (error)
            *error = QObject::tr("Cannot copy %1 to %2").arg(src, dst);
        return false;
    }
    return true;
}

} // namespace

MainWindow::MainWindow(QWidget *parent)
    : QMainWindow(parent)
{
    setWindowTitle(tr("7zipShell File Manager"));
    setMinimumSize(900, 560);
    resize(1200, 760);

    m_splitter = new QSplitter(Qt::Horizontal, this);
    m_leftPanel = new FilePanel(m_splitter);
    m_rightPanel = new FilePanel(m_splitter);
    m_splitter->addWidget(m_leftPanel);
    m_splitter->addWidget(m_rightPanel);
    m_splitter->setStretchFactor(0, 1);
    m_splitter->setStretchFactor(1, 1);
    setCentralWidget(m_splitter);

    if (!AppSettings::splitterState().isEmpty())
        m_splitter->restoreState(AppSettings::splitterState());

    buildActions();
    buildMenus();
    buildToolbar();

    m_statusLabel = new QLabel(this);
    statusBar()->addWidget(m_statusLabel, 1);

    // Panel wiring -------------------------------------------------------
    for (FilePanel *panel : {m_leftPanel, m_rightPanel}) {
        panel->setAutoRefresh(AppSettings::autoRefresh());
        connect(panel, &FilePanel::statusChanged, this, &MainWindow::updateStatus);
        connect(panel, &FilePanel::openRequested, this,
                &MainWindow::onOpenRequested);
        connect(panel, &FilePanel::archiveOpenRequested, this,
                &MainWindow::onArchiveOpenRequested);
        connect(panel, &FilePanel::pathChanged, this,
                [this](const QString &path) {
                    AppSettings::setLastDirectory(path);
                    updateStatus();
                });
        connect(panel, &FilePanel::contextMenuRequested, this,
                [this, panel](const QPoint &globalPos) {
                    showPanelContextMenu(panel, globalPos);
                });
        connect(panel, &FilePanel::urlsDropped, this,
                &MainWindow::onUrlsDropped);
        connect(panel, &FilePanel::tabPressed, this,
                &MainWindow::switchPanel);
    }

    // The panel whose child widget owns the keyboard focus is "active",
    // exactly like 7-Zip's focused file panel.
    connect(qApp, &QApplication::focusChanged, this,
            [this](QWidget *, QWidget *now) {
                if (!now)
                    return;
                if (m_leftPanel->isAncestorOf(now))
                    setActivePanel(m_leftPanel);
                else if (m_rightPanel->isAncestorOf(now))
                    setActivePanel(m_rightPanel);
            });

    m_active = m_leftPanel;
    m_leftPanel->navigateTo(AppSettings::lastDirectory());
    m_rightPanel->navigateTo(QDir::homePath());

    m_dualPanelAction->setChecked(AppSettings::dualPanel());
    m_rightPanel->setVisible(AppSettings::dualPanel());

    if (!AppSettings::windowGeometry().isEmpty())
        restoreGeometry(AppSettings::windowGeometry());
    if (!AppSettings::windowState().isEmpty())
        restoreState(AppSettings::windowState());

    updateStatus();
}

MainWindow::~MainWindow() = default;

void MainWindow::closeEvent(QCloseEvent *event)
{
    AppSettings::setWindowGeometry(saveGeometry());
    AppSettings::setWindowState(saveState());
    AppSettings::setSplitterState(m_splitter->saveState());
    event->accept();
}

// ---------------------------------------------------------------------------
// Actions / menus / toolbar
// ---------------------------------------------------------------------------

void MainWindow::buildActions()
{
    m_openArchiveAction = new QAction(tr("Open Archive..."), this);
    m_openArchiveAction->setShortcut(QKeySequence(QStringLiteral("Ctrl+O")));
    connect(m_openArchiveAction, &QAction::triggered, this,
            &MainWindow::openArchive);

    m_closeArchiveAction = new QAction(tr("Close Archive"), this);
    m_closeArchiveAction->setShortcut(QKeySequence(QStringLiteral("Ctrl+W")));
    connect(m_closeArchiveAction, &QAction::triggered, this,
            &MainWindow::closeArchive);

    // Windows 7-Zip: Enter opens the selected folder / archive, Backspace
    // leaves it (Ctrl+PgDn / Ctrl+PgUp are the equivalents).
    m_openInsideAction = new QAction(tr("Open Inside"), this);
    // Enter is handled by the file table itself so that it does not steal
    // the key from the path edit and from dialogs.
    m_openInsideAction->setShortcut(QKeySequence(Qt::CTRL | Qt::Key_PageDown));
    connect(m_openInsideAction, &QAction::triggered, this,
            &MainWindow::openInside);

    // Windows 7-Zip: "Open Outside" opens the item in a NEW window.
    m_openOutsideAction = new QAction(tr("Open Outside"), this);
    m_openOutsideAction->setShortcut(
        QKeySequence(QStringLiteral("Shift+Return")));
    connect(m_openOutsideAction, &QAction::triggered, this,
            &MainWindow::openInNewWindow);

    // Leaving a folder / the open archive is "Up One Level".  Backspace is
    // handled by the file table itself: a global shortcut would take the
    // key away from the path edit and from dialogs.
    m_upAction = new QAction(tr("Up One Level"), this);
    connect(m_upAction, &QAction::triggered, this,
            &MainWindow::goUpOneLevel);

    m_addAction = new QAction(tr("Add to Archive..."), this);
    m_addAction->setShortcut(QKeySequence(QStringLiteral("Alt+F5")));
    m_addAction->setIcon(QIcon(QStringLiteral(":/icons/add.svg")));
    connect(m_addAction, &QAction::triggered, this, &MainWindow::addToArchive);

    m_addFilesAction = new QAction(tr("Add Files to Archive..."), this);
    connect(m_addFilesAction, &QAction::triggered, this,
            &MainWindow::addFilesToArchive);

    m_createFileAction = new QAction(tr("Create File"), this);
    m_createFileAction->setShortcut(QKeySequence(QStringLiteral("Shift+F4")));
    connect(m_createFileAction, &QAction::triggered, this,
            &MainWindow::createFile);

    m_linkAction = new QAction(tr("Link..."), this);
    connect(m_linkAction, &QAction::triggered, this, &MainWindow::createLink);

    // Windows 7-Zip's View menu extras.
    m_flatViewAction = new QAction(tr("Flat View"), this);
    m_flatViewAction->setCheckable(true);
    connect(m_flatViewAction, &QAction::toggled, this,
            &MainWindow::toggleFlatView);

    // Windows 7-Zip: Ctrl+1..4 pick how the file list is displayed.
    const struct {
        const char *label;
        FilePanel::ViewMode mode;
        const char *shortcut;
    } modes[] = {
        {QT_TR_NOOP("Large Icons"), FilePanel::LargeIcons, "Ctrl+1"},
        {QT_TR_NOOP("Small Icons"), FilePanel::SmallIcons, "Ctrl+2"},
        {QT_TR_NOOP("List"), FilePanel::ListMode, "Ctrl+3"},
        {QT_TR_NOOP("Details"), FilePanel::Details, "Ctrl+4"},
    };
    for (int i = 0; i < 4; ++i) {
        auto *action = new QAction(tr(modes[i].label), this);
        action->setCheckable(true);
        action->setChecked(i == 3);
        action->setShortcut(QKeySequence(
            QString::fromLatin1(modes[i].shortcut)));
        const int mode = int(modes[i].mode);
        connect(action, &QAction::triggered, this,
                [this, mode]() { setViewMode(mode); });
        addAction(action);          // registers the shortcut
        m_viewModeActions[i] = action;
    }

    m_autoRefreshAction = new QAction(tr("Auto Refresh"), this);
    m_autoRefreshAction->setCheckable(true);
    m_autoRefreshAction->setChecked(AppSettings::autoRefresh());
    connect(m_autoRefreshAction, &QAction::toggled, this,
            [this](bool on) {
                AppSettings::setAutoRefresh(on);
                for (FilePanel *panel : {m_leftPanel, m_rightPanel})
                    panel->setAutoRefresh(on);
            });

    m_historyAction = new QAction(tr("Folders History..."), this);
    m_historyAction->setShortcut(QKeySequence(QStringLiteral("Alt+F12")));
    connect(m_historyAction, &QAction::triggered, this,
            &MainWindow::showFoldersHistory);

    // Folder bookmarks: Alt+0..9 opens a slot, Shift+Alt+0..9 stores one.
    for (int i = 0; i < 10; ++i) {
        const int slot = i;
        auto *open = new QAction(tr("Open folder bookmark %1").arg(i), this);
        open->setShortcut(QKeySequence(
            QStringLiteral("Alt+%1").arg(i)));
        connect(open, &QAction::triggered, this,
                [this, slot]() { openBookmark(slot); });
        addAction(open);

        auto *store = new QAction(tr("Create folder bookmark %1").arg(i), this);
        store->setShortcut(QKeySequence(
            QStringLiteral("Shift+Alt+%1").arg(i)));
        connect(store, &QAction::triggered, this,
                [this, slot]() { setBookmark(slot); });
        addAction(store);
    }

    m_sfxAction = new QAction(tr("Create Self-Extracting Package..."), this);
    connect(m_sfxAction, &QAction::triggered, this,
            &MainWindow::createSelfExtractor);

    m_splitAction = new QAction(tr("Split File..."), this);
    connect(m_splitAction, &QAction::triggered, this, &MainWindow::splitFile);

    m_combineAction = new QAction(tr("Combine Files..."), this);
    connect(m_combineAction, &QAction::triggered, this,
            &MainWindow::combineFile);

    m_extractAction = new QAction(tr("Extract / Copy..."), this);
    m_extractAction->setShortcut(QKeySequence(Qt::Key_F5));
    m_extractAction->setIcon(QIcon(QStringLiteral(":/icons/extract.svg")));
    connect(m_extractAction, &QAction::triggered, this,
            &MainWindow::extractArchive);

    m_testAction = new QAction(tr("Test Archive"), this);
    m_testAction->setShortcut(QKeySequence(QStringLiteral("Ctrl+T")));
    m_testAction->setIcon(QIcon(QStringLiteral(":/icons/test.svg")));
    connect(m_testAction, &QAction::triggered, this, &MainWindow::testArchive);

    m_viewAction = new QAction(tr("View"), this);
    m_viewAction->setShortcut(QKeySequence(Qt::Key_F3));
    m_viewAction->setIcon(QIcon(QStringLiteral(":/icons/view.svg")));
    connect(m_viewAction, &QAction::triggered, this, &MainWindow::viewFile);

    m_editAction = new QAction(tr("Edit"), this);
    m_editAction->setShortcut(QKeySequence(Qt::Key_F4));
    m_editAction->setIcon(QIcon(QStringLiteral(":/icons/edit.svg")));
    connect(m_editAction, &QAction::triggered, this, &MainWindow::editFile);

    m_diffAction = new QAction(tr("Diff"), this);
    connect(m_diffAction, &QAction::triggered, this,
            &MainWindow::diffFiles);

    m_createChecksumAction = new QAction(tr("Create checksum file..."), this);
    connect(m_createChecksumAction, &QAction::triggered, this,
            &MainWindow::createChecksumFile);

    m_testChecksumAction = new QAction(tr("Test checksum file"), this);
    connect(m_testChecksumAction, &QAction::triggered, this,
            &MainWindow::testChecksumFile);

    m_copyNameAction = new QAction(tr("Copy Name"), this);
    m_copyNameAction->setShortcut(QKeySequence(QStringLiteral("Ctrl+C")));
    connect(m_copyNameAction, &QAction::triggered, this,
            &MainWindow::copyNamesToClipboard);

    m_propertiesAction = new QAction(tr("Properties"), this);
    m_propertiesAction->setShortcut(QKeySequence(Qt::ALT | Qt::Key_Return));
    m_propertiesAction->setIcon(QIcon(QStringLiteral(":/icons/properties.svg")));
    connect(m_propertiesAction, &QAction::triggered, this,
            &MainWindow::fileProperties);

    m_renameAction = new QAction(tr("Rename"), this);
    m_renameAction->setShortcut(QKeySequence(Qt::Key_F2));
    m_renameAction->setIcon(QIcon(QStringLiteral(":/icons/rename.svg")));
    connect(m_renameAction, &QAction::triggered, this, &MainWindow::renameFile);

    m_deleteAction = new QAction(tr("Delete"), this);
    m_deleteAction->setShortcuts({QKeySequence(Qt::Key_Delete),
                                  QKeySequence(Qt::Key_F8)});
    m_deleteAction->setIcon(QIcon(QStringLiteral(":/icons/delete.svg")));
    connect(m_deleteAction, &QAction::triggered, this, &MainWindow::deleteFiles);

    m_newFolderAction = new QAction(tr("Create Folder"), this);
    m_newFolderAction->setShortcut(QKeySequence(Qt::Key_F7));
    m_newFolderAction->setIcon(QIcon(QStringLiteral(":/icons/newfolder.svg")));
    connect(m_newFolderAction, &QAction::triggered, this, &MainWindow::newFolder);

    m_copyToAction = new QAction(tr("Copy To..."), this);
    connect(m_copyToAction, &QAction::triggered, this,
            [this]() { copyArchiveEntries(false); });

    m_moveToAction = new QAction(tr("Move To..."), this);
    connect(m_moveToAction, &QAction::triggered, this,
            [this]() { copyArchiveEntries(true); });

    m_moveAction = new QAction(tr("Move..."), this);
    m_moveAction->setShortcut(QKeySequence(Qt::Key_F6));
    m_moveAction->setIcon(QIcon(QStringLiteral(":/icons/move.svg")));
    connect(m_moveAction, &QAction::triggered, this, &MainWindow::moveFiles);

    auto *selectAction = new QAction(tr("Select All"), this);
    selectAction->setShortcut(QKeySequence(QStringLiteral("Ctrl+A")));
    connect(selectAction, &QAction::triggered, this,
            &MainWindow::selectAllFiles);

    auto *deselectAction = new QAction(tr("Deselect All"), this);
    deselectAction->setShortcut(QKeySequence(QStringLiteral("Ctrl+D")));
    connect(deselectAction, &QAction::triggered, this,
            &MainWindow::deselectAllFiles);

    auto *invertAction = new QAction(tr("Invert Selection"), this);
    invertAction->setShortcut(QKeySequence(QStringLiteral("Ctrl+I")));
    connect(invertAction, &QAction::triggered, this,
            &MainWindow::invertSelection);

    auto *selectMaskAction = new QAction(tr("Select by Mask..."), this);
    selectMaskAction->setShortcut(QKeySequence(Qt::Key_Plus | Qt::KeypadModifier));
    connect(selectMaskAction, &QAction::triggered, this,
            &MainWindow::selectByMask);

    auto *deselectMaskAction = new QAction(tr("Deselect by Mask..."), this);
    deselectMaskAction->setShortcut(QKeySequence(Qt::Key_Minus | Qt::KeypadModifier));

    // Windows 7-Zip: Alt+Num+/Alt+Num- work on the extension of the
    // current item.
    auto *selectTypeAction = new QAction(tr("Select by Type"), this);
    selectTypeAction->setShortcut(
        QKeySequence(Qt::ALT | Qt::Key_Plus));
    connect(selectTypeAction, &QAction::triggered, this,
            &MainWindow::selectByType);

    auto *deselectTypeAction = new QAction(tr("Deselect by Type"), this);
    deselectTypeAction->setShortcut(
        QKeySequence(Qt::ALT | Qt::Key_Minus));
    connect(deselectTypeAction, &QAction::triggered, this,
            &MainWindow::deselectByType);
    connect(deselectMaskAction, &QAction::triggered, this,
            &MainWindow::deselectByMask);

    m_dualPanelAction = new QAction(tr("Dual Panel"), this);
    m_dualPanelAction->setShortcut(QKeySequence(Qt::Key_F9));
    m_dualPanelAction->setCheckable(true);
    m_dualPanelAction->setIcon(QIcon(QStringLiteral(":/icons/dualpanel.svg")));
    connect(m_dualPanelAction, &QAction::triggered, this,
            &MainWindow::toggleDualPanel);

    m_hiddenAction = new QAction(tr("Show Hidden Files"), this);
    m_hiddenAction->setShortcut(QKeySequence(QStringLiteral("Ctrl+H")));
    m_hiddenAction->setCheckable(true);
    m_hiddenAction->setChecked(AppSettings::showHidden());
    connect(m_hiddenAction, &QAction::triggered, this,
            &MainWindow::toggleHidden);

    auto *refreshAction = new QAction(tr("Refresh"), this);
    refreshAction->setShortcut(QKeySequence(QStringLiteral("Ctrl+R")));
    refreshAction->setIcon(QIcon(QStringLiteral(":/icons/refresh.svg")));
    connect(refreshAction, &QAction::triggered, this,
            &MainWindow::refreshPanels);

    m_benchmarkAction = new QAction(tr("Benchmark..."), this);
    connect(m_benchmarkAction, &QAction::triggered, this,
            &MainWindow::showBenchmark);

    m_optionsAction = new QAction(tr("Options..."), this);
    m_optionsAction->setIcon(QIcon(QStringLiteral(":/icons/options.svg")));
    connect(m_optionsAction, &QAction::triggered, this, &MainWindow::showOptions);

    addAction(selectAction);
    addAction(deselectAction);
    addAction(invertAction);
    addAction(selectMaskAction);
    addAction(deselectMaskAction);
    addAction(selectTypeAction);
    addAction(deselectTypeAction);
    addAction(refreshAction);

    // Keep a reference so the Edit menu can be built in buildMenus().
    m_selectAllAction = selectAction;
    m_deselectAction = deselectAction;
    m_invertAction = invertAction;
    m_selectMaskAction = selectMaskAction;
    m_deselectMaskAction = deselectMaskAction;
    m_selectTypeAction = selectTypeAction;
    m_deselectTypeAction = deselectTypeAction;
    m_refreshAction = refreshAction;
}

void MainWindow::buildMenus()
{
    QMenu *fileMenu = menuBar()->addMenu(tr("&File"));
    fileMenu->addAction(m_openArchiveAction);
    fileMenu->addAction(m_openInsideAction);
    fileMenu->addAction(m_openOutsideAction);
    fileMenu->addAction(m_upAction);
    fileMenu->addAction(m_closeArchiveAction);
    fileMenu->addSeparator();
    fileMenu->addAction(m_addAction);
    fileMenu->addAction(m_addFilesAction);
    fileMenu->addAction(m_extractAction);
    fileMenu->addAction(m_testAction);
    fileMenu->addSeparator();
    fileMenu->addAction(m_viewAction);
    fileMenu->addAction(m_editAction);
    fileMenu->addAction(m_propertiesAction);
    fileMenu->addAction(m_copyNameAction);
    fileMenu->addAction(m_diffAction);
    fileMenu->addAction(m_createChecksumAction);
    fileMenu->addAction(m_testChecksumAction);
    fileMenu->addSeparator();
    fileMenu->addAction(m_renameAction);
    fileMenu->addAction(m_deleteAction);
    fileMenu->addAction(m_newFolderAction);
    fileMenu->addAction(m_createFileAction);
    fileMenu->addAction(m_linkAction);
    fileMenu->addSeparator();
    fileMenu->addAction(m_copyToAction);
    fileMenu->addAction(m_moveToAction);
    fileMenu->addAction(m_moveAction);
    fileMenu->addSeparator();
    fileMenu->addAction(m_splitAction);
    fileMenu->addAction(m_combineAction);
    fileMenu->addAction(m_sfxAction);
    fileMenu->addSeparator();
    fileMenu->addAction(tr("&Exit"), this, &QWidget::close,
                        QKeySequence(QStringLiteral("Ctrl+Q")));

    QMenu *editMenu = menuBar()->addMenu(tr("&Edit"));
    editMenu->addAction(m_selectAllAction);
    editMenu->addAction(m_deselectAction);
    editMenu->addAction(m_invertAction);
    editMenu->addSeparator();
    editMenu->addAction(m_selectMaskAction);
    editMenu->addAction(m_deselectMaskAction);
    editMenu->addSeparator();
    editMenu->addAction(m_selectTypeAction);
    editMenu->addAction(m_deselectTypeAction);

    QMenu *viewMenu = menuBar()->addMenu(tr("&View"));
    viewMenu->addAction(m_refreshAction);
    viewMenu->addAction(m_dualPanelAction);
    viewMenu->addAction(m_hiddenAction);
    viewMenu->addSeparator();
    // Windows 7-Zip: Ctrl+1..4 pick how the list is displayed.
    for (QAction *action : m_viewModeActions) {
        if (action)
            viewMenu->addAction(action);
    }
    viewMenu->addSeparator();

    // Windows 7-Zip: Ctrl+F3..F7 pick the sort column.
    const struct {
        const char *label;
        int column;
        const char *shortcut;
    } sorts[] = {
        {QT_TR_NOOP("Sort by Name"), FileTableModel::ColName, "Ctrl+F3"},
        {QT_TR_NOOP("Sort by Type"), FileTableModel::ColType, "Ctrl+F4"},
        {QT_TR_NOOP("Sort by Date"), FileTableModel::ColModified, "Ctrl+F5"},
        {QT_TR_NOOP("Sort by Size"), FileTableModel::ColSize, "Ctrl+F6"},
        {QT_TR_NOOP("Unsorted"), -1, "Ctrl+F7"},
    };
    for (const auto &sort : sorts) {
        auto *action = new QAction(tr(sort.label), this);
        action->setShortcut(QKeySequence(
            QString::fromLatin1(sort.shortcut)));
        const int column = sort.column;
        connect(action, &QAction::triggered, this,
                [this, column]() { sortByColumn(column); });
        viewMenu->addAction(action);
    }
    viewMenu->addSeparator();

    viewMenu->addAction(m_flatViewAction);
    viewMenu->addAction(m_autoRefreshAction);
    viewMenu->addSeparator();
    viewMenu->addAction(m_historyAction);
    m_favoritesMenu = viewMenu->addMenu(tr("Favorites"));
    connect(m_favoritesMenu, &QMenu::aboutToShow, this, [this]() {
        m_favoritesMenu->clear();
        m_favoritesMenu->addAction(tr("Add folder to Favorites"), this,
                                   &MainWindow::addFavorite);
        const QStringList paths = AppSettings::favorites();
        if (!paths.isEmpty()) {
            m_favoritesMenu->addSeparator();
            for (const QString &path : paths) {
                m_favoritesMenu->addAction(path, this, [this, path]() {
                    activePanel()->navigateTo(path);
                });
            }
            m_favoritesMenu->addSeparator();
            m_favoritesMenu->addAction(tr("Remove current folder"), this,
                                       &MainWindow::removeFavorite);
        }
    });
    viewMenu->addSeparator();

    QMenu *languageMenu = viewMenu->addMenu(tr("Language"));
    languageMenu->addAction(QStringLiteral("English"), this,
                            [this]() { changeLanguageTo(QStringLiteral("en")); });
    languageMenu->addAction(QStringLiteral("中文 (简体)"), this,
                            [this]() { changeLanguageTo(QStringLiteral("zh_CN")); });

    QMenu *toolsMenu = menuBar()->addMenu(tr("&Tools"));
    toolsMenu->addAction(m_benchmarkAction);
    toolsMenu->addAction(m_optionsAction);

    QMenu *helpMenu = menuBar()->addMenu(tr("&Help"));
    helpMenu->addAction(tr("About 7zipShell"), this, [this]() {
        QMessageBox::about(
            this, tr("About 7zipShell"),
            tr("<b>7zipShell</b> %1<br><br>"
               "A Linux clone of the 7-Zip File Manager.<br>"
               "Engine: %2<br><br>"
               "7-Zip is created by Igor Pavlov.")
                .arg(QApplication::applicationVersion(),
                     SevenZ::versionBanner()));
    });
}

void MainWindow::buildToolbar()
{
    QToolBar *toolbar = addToolBar(tr("Main"));
    toolbar->setObjectName(QStringLiteral("mainToolbar"));
    toolbar->setMovable(false);
    toolbar->addAction(m_addAction);
    toolbar->addAction(m_extractAction);
    toolbar->addAction(m_testAction);
    toolbar->addSeparator();
    toolbar->addAction(m_viewAction);
    toolbar->addAction(m_propertiesAction);
    toolbar->addSeparator();
    toolbar->addAction(m_renameAction);
    toolbar->addAction(m_deleteAction);
    toolbar->addAction(m_newFolderAction);
    toolbar->addAction(m_moveAction);
    toolbar->addSeparator();
    toolbar->addAction(m_refreshAction);
    toolbar->addAction(m_dualPanelAction);
    toolbar->addSeparator();
    toolbar->addAction(m_optionsAction);
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

FilePanel *MainWindow::activePanel() const
{
    return m_active ? m_active : m_leftPanel;
}

FilePanel *MainWindow::inactivePanel() const
{
    return activePanel() == m_leftPanel ? m_rightPanel : m_leftPanel;
}

void MainWindow::setActivePanel(FilePanel *panel)
{
    m_active = panel;
    updateStatus();
}

void MainWindow::updateStatus()
{
    FilePanel *panel = activePanel();
    QString text;
    if (panel->isArchiveMode()) {
        text = tr("Archive: %1   Folder: /%2   Engine: 7-Zip %3")
                   .arg(panel->archiveFilePath(), panel->archiveInnerDir(),
                        SevenZ::version());
    } else {
        text = tr("Folder: %1   Engine: 7-Zip %2")
                   .arg(panel->currentPath(), SevenZ::version());
    }
    m_statusLabel->setText(text);

    // Menu items that only make sense in one of the two modes.
    const bool archiveMode = panel->isArchiveMode();
    const bool archiveWritable =
        archiveMode && SevenZ::isModifiable(panel->archiveFilePath());
    if (m_addAction)
        m_addAction->setEnabled(!archiveMode);
    if (m_addFilesAction)
        m_addFilesAction->setVisible(archiveMode);
    if (m_closeArchiveAction)
        m_closeArchiveAction->setEnabled(archiveMode);
    if (m_splitAction)
        m_splitAction->setVisible(!archiveMode);
    if (m_combineAction)
        m_combineAction->setVisible(!archiveMode);
    if (m_moveAction)
        m_moveAction->setEnabled(!archiveMode);
    if (m_linkAction)
        m_linkAction->setVisible(!archiveMode);
    if (m_copyToAction)
        m_copyToAction->setVisible(archiveMode && archiveWritable);
    if (m_moveToAction)
        m_moveToAction->setVisible(archiveMode && archiveWritable);
}

bool MainWindow::ensureEngineAvailable()
{
    if (SevenZ::isAvailable())
        return true;
    QMessageBox::critical(
        this, tr("7zipShell"),
        tr("The 7-Zip engine was not found.\n\n"
           "Install it (e.g. `sudo apt install 7zip`) or set the path in "
           "Tools > Options > Engine."));
    return false;
}

QStringList MainWindow::selectedPathsForPanel(FilePanel *panel) const
{
    QStringList paths;
    const QList<FileRow> rows = panel->selectedFileRows();
    for (const FileRow &row : rows)
        paths.append(row.fullPath);
    return paths;
}

// ---------------------------------------------------------------------------
// Jobs
// ---------------------------------------------------------------------------

void MainWindow::runJob(const ArchiveJob::Request &jobRequest)
{
    if (!ensureEngineAvailable())
        return;

    // Options > Folders: where 7-Zip keeps the temporary files of an
    // update operation.
    ArchiveJob::Request request = jobRequest;
    const QString workMode = AppSettings::workingFolderMode();
    if (workMode == QLatin1String("temp"))
        request.workDir = QStringLiteral(" ");   // -w with an empty path
    else if (workMode == QLatin1String("specified")
             && !AppSettings::workingFolder().isEmpty())
        request.workDir = AppSettings::workingFolder();
    // "current" (next to the archive) is the engine default: no -w switch.

    QString title;
    switch (request.type) {
    case ArchiveJob::Type::Compress:
        title = tr("Compressing...");
        break;
    case ArchiveJob::Type::Extract:
        title = tr("Extracting...");
        break;
    case ArchiveJob::Type::Test:
        title = tr("Testing archive...");
        break;
    case ArchiveJob::Type::Delete:
        title = tr("Deleting from archive...");
        break;
    case ArchiveJob::Type::Rename:
        title = tr("Renaming in archive...");
        break;
    }

    auto *job = new ArchiveJob(this);
    auto *dialog = new ProgressDialog(title, this);
    dialog->setAttribute(Qt::WA_DeleteOnClose, false);
    dialog->setDescription(title);

    connect(job, &ArchiveJob::progress, dialog,
            &ProgressDialog::setProgress);
    connect(job, &ArchiveJob::logLine, dialog, &ProgressDialog::appendLog);
    connect(dialog, &ProgressDialog::cancelRequested, job, &ArchiveJob::cancel);

    connect(job, &ArchiveJob::finished, this,
            [this, job, dialog, request](bool ok, int exitCode,
                                         const QString &message) {
                if (!ok && !job->wasCancelled()
                    && (!(request.type == ArchiveJob::Type::Compress
                          && !request.append))
                    && request.password.isEmpty()) {
                    // Most likely the archive is encrypted: explain, then
                    // offer one retry with a password.
                    const bool looksPasswordRelated =
                        message.contains(QLatin1String("password"),
                                         Qt::CaseInsensitive)
                        || message.contains(QLatin1String("encrypted"),
                                            Qt::CaseInsensitive);
                    dialog->setDescription(
                        looksPasswordRelated
                            ? tr("This archive is encrypted. Enter the password "
                                 "to continue.")
                            : message);

                    PasswordDialog passwordDialog(PasswordDialog::Prompt, this);
                    passwordDialog.setWindowTitle(tr("Password required"));
                    if (passwordDialog.exec() == QDialog::Accepted
                        && !passwordDialog.password().isEmpty()) {
                        ArchiveJob::Request retry = request;
                        retry.password = passwordDialog.password();
                        dialog->close();
                        dialog->deleteLater();
                        job->deleteLater();
                        runJob(retry);
                        return;
                    }
                    dialog->setFinished(
                        false, tr("Cancelled: this archive needs a password."));
                    m_jobQueue.clear();
                    if (m_shellMode) {
                        connect(dialog, &QDialog::finished, qApp,
                                [](int) { QCoreApplication::quit(); });
                    }
                    job->deleteLater();
                    return;
                }

                if (ok) {
                    // Success (also warnings, exit code 1): close the dialog
                    // automatically and report in the status bar, like 7-Zip.
                    dialog->close();
                    dialog->deleteLater();
                    QString target;
                    switch (request.type) {
                    case ArchiveJob::Type::Compress:
                        target = request.archive;
                        statusBar()->showMessage(
                            tr("Archive created: %1").arg(target), 8000);
                        break;
                    case ArchiveJob::Type::Extract:
                        target = request.outputDir;
                        statusBar()->showMessage(
                            tr("Extracted to: %1").arg(target), 8000);
                        break;
                    case ArchiveJob::Type::Test:
                        statusBar()->showMessage(
                            tr("Archive is OK: %1").arg(request.archive), 8000);
                        break;
                    case ArchiveJob::Type::Delete:
                        statusBar()->showMessage(
                            tr("Deleted %1 item(s) from: %2")
                                .arg(request.items.size())
                                .arg(request.archive), 8000);
                        break;
                    case ArchiveJob::Type::Rename:
                        statusBar()->showMessage(
                            tr("Renamed in archive: %1").arg(request.archive),
                            8000);
                        break;
                    }
                } else {
                    // Keep the dialog open so the log stays readable.
                    dialog->setFinished(ok, message);
                }

                if (ok && request.type == ArchiveJob::Type::Compress
                    && !request.append) {
                    const QFileInfo info(request.archive);
                    m_active->navigateTo(info.absolutePath());
                }
                refreshPanels();
                job->deleteLater();

                // Multi-archive batches: continue with the next job, but stop
                // the batch as soon as one of them failed.
                bool batchContinues = false;
                if (!ok) {
                    m_jobQueue.clear();
                } else if (!m_jobQueue.isEmpty()) {
                    batchContinues = true;
                    const ArchiveJob::Request next = m_jobQueue.dequeue();
                    QTimer::singleShot(0, this, [this, next]() {
                        runJob(next);
                    });
                }

                // File-manager mode: quit as soon as the batch is over.
                if (m_shellMode) {
                    if (!ok) {
                        // Keep the log readable; quit when the user closes it.
                        connect(dialog, &QDialog::finished, qApp,
                                [](int) { QCoreApplication::quit(); });
                    } else if (!batchContinues) {
                        finishShellAction();
                    }
                }
            });

    dialog->show();
    dialog->raise();
    job->start(request);
}

void MainWindow::runJobs(const QList<ArchiveJob::Request> &requests)
{
    if (requests.isEmpty())
        return;
    m_jobQueue.clear();
    for (int i = 1; i < requests.size(); ++i)
        m_jobQueue.enqueue(requests.at(i));
    runJob(requests.first());
}

void MainWindow::finishShellAction()
{
    m_shellMode = false;
    QTimer::singleShot(0, qApp, &QCoreApplication::quit);
}

QString MainWindow::shellDefaultArchiveName(const QStringList &paths) const
{
    if (paths.isEmpty())
        return {};
    const QFileInfo first(paths.first());
    const QString dir = first.absolutePath();
    QString base;
    if (paths.size() == 1)
        base = first.isDir() ? first.fileName() : first.completeBaseName();
    else
        base = QFileInfo(dir).fileName();
    if (base.isEmpty())
        base = QStringLiteral("archive");
    const QString format = AppSettings::defaultArchiveFormat();
    return QDir(dir).filePath(
        base + QLatin1Char('.') + (format.isEmpty() ? QStringLiteral("7z") : format));
}

// File-manager integration: the file manager passes the selected paths and
// one action name; we run it headless (only dialogs, no main window) and
// quit when the operation is over.
void MainWindow::runShellAction(const QString &action, const QStringList &paths,
                                const QString &argument)
{
    m_shellMode = true;

    if (action == QLatin1String("open")) {
        m_shellMode = false;
        show();
        raise();
        activateWindow();
        if (!paths.isEmpty())
            openPath(paths.first());
        return;
    }

    // Only the operation dialogs are shown from here on; keep the event loop
    // alive between batch jobs even when no window is visible.
    qApp->setQuitOnLastWindowClosed(false);

    if (action == QLatin1String("crc")) {
        const QString method = argument.isEmpty() ? QStringLiteral("SHA256")
                                                  : argument;
        auto *dialog = new ChecksumDialog(method, paths, nullptr);
        dialog->setAttribute(Qt::WA_DeleteOnClose);
        connect(dialog, &QDialog::finished, qApp,
                [](int) { QCoreApplication::quit(); });
        dialog->show();
        return;
    }

    if (action == QLatin1String("add-dialog")) {
        AddArchiveDialog dialog(shellDefaultArchiveName(paths), paths, nullptr);
        if (dialog.exec() != QDialog::Accepted) {
            finishShellAction();
            return;
        }
        runJob(dialog.request());
        return;
    }

    if (action == QLatin1String("add-quick")
        || action == QLatin1String("add-to")) {
        if (paths.isEmpty()) {
            finishShellAction();
            return;
        }
        ArchiveJob::Request request;
        request.type = ArchiveJob::Type::Compress;
        request.items = paths;
        request.format = AppSettings::defaultArchiveFormat();
        request.level = AppSettings::defaultCompressionLevel();
        request.archive = action == QLatin1String("add-to")
                              ? argument
                              : shellDefaultArchiveName(paths);
        if (request.archive.isEmpty()) {
            finishShellAction();
            return;
        }
        runJob(request);
        return;
    }

    QList<ArchiveJob::Request> requests;
    if (action == QLatin1String("extract-here")) {
        for (const QString &path : paths) {
            ArchiveJob::Request request;
            request.type = ArchiveJob::Type::Extract;
            request.archive = path;
            request.outputDir = QFileInfo(path).absolutePath();
            requests.append(request);
        }
    } else if (action == QLatin1String("extract-to")) {
        for (const QString &path : paths) {
            ArchiveJob::Request request;
            request.type = ArchiveJob::Type::Extract;
            request.archive = path;
            request.outputDir = argument;
            requests.append(request);
        }
    } else if (action == QLatin1String("extract-dialog")) {
        if (paths.isEmpty()) {
            finishShellAction();
            return;
        }
        ExtractDialog dialog(paths.first(), AppSettings::defaultExtractDir(),
                             {}, nullptr);
        if (dialog.exec() != QDialog::Accepted) {
            finishShellAction();
            return;
        }
        const ArchiveJob::Request base = dialog.request();
        for (const QString &path : paths) {
            ArchiveJob::Request request = base;
            request.archive = path;
            request.items.clear();
            requests.append(request);
        }
    } else if (action == QLatin1String("test")) {
        for (const QString &path : paths) {
            ArchiveJob::Request request;
            request.type = ArchiveJob::Type::Test;
            request.archive = path;
            requests.append(request);
        }
    }

    if (requests.isEmpty()) {
        finishShellAction();
        return;
    }
    runJobs(requests);
}

// ---------------------------------------------------------------------------
// File menu
// ---------------------------------------------------------------------------

void MainWindow::openArchive()
{
    if (!ensureEngineAvailable())
        return;
    const QString filter =
        tr("Archives (*.7z *.zip *.rar *.tar *.gz *.tgz *.bz2 *.xz *.cab *.iso *.wim *.001);;"
           "All files (*)");
    const QString path = QFileDialog::getOpenFileName(
        this, tr("Open Archive"), activePanel()->currentPath(), filter);
    if (path.isEmpty())
        return;
    activePanel()->openArchive(path);
}

void MainWindow::closeArchive()
{
    openOutside();
}

void MainWindow::openInside()
{
    FilePanel *panel = activePanel();
    const FileRow row = panel->currentFileRow();
    if (row.name.isEmpty() || row.isDotDot)
        return;

    if (row.isDir) {
        if (panel->isArchiveMode())
            panel->enterArchiveDir(row.fullPath);
        else
            panel->navigateTo(row.fullPath);
        return;
    }
    if (panel->isArchiveMode()) {
        viewFile();
        return;
    }
    if (isArchiveFile(row.fullPath))
        panel->openArchive(row.fullPath);
}

// Windows 7-Zip "Open Outside" (Shift+Enter): open the current item in a
// new 7zipShell window instead of navigating this one.
void MainWindow::openInNewWindow()
{
    FilePanel *panel = activePanel();
    const FileRow row = panel->currentFileRow();
    QString target;
    if (row.name.isEmpty() || row.isDotDot)
        target = panel->isArchiveMode() ? panel->archiveFilePath()
                                        : panel->currentPath();
    else
        target = row.fullPath;

    auto *window = new MainWindow;
    window->setAttribute(Qt::WA_DeleteOnClose);
    window->resize(size());
    window->move(pos() + QPoint(24, 24));
    window->show();
    window->openPath(target);
    window->raise();
    window->activateWindow();
}

// "Up One Level" (Backspace): leave the folder or the open archive.
void MainWindow::goUpOneLevel()
{
    openOutside();
}

void MainWindow::openOutside()
{
    FilePanel *panel = activePanel();
    if (panel->isArchiveMode() && panel->archiveInnerDir().isEmpty()) {
        const QString folder =
            QFileInfo(panel->archiveFilePath()).absolutePath();
        panel->closeArchive();
        panel->navigateTo(folder);
        return;
    }
    panel->goUp();
}

// Drag & drop target.  Dropping onto an archive adds the files to it (at
// the folder under the cursor); dropping onto a local folder copies them,
// or moves them when the source is on the same file system - Shift forces
// a move, Ctrl forces a copy, like Windows Explorer and 7-Zip.
void MainWindow::onUrlsDropped(const QList<QUrl> &urls, const QString &targetDir,
                               Qt::DropAction action)
{
    FilePanel *panel = activePanel();
    if (!ensureEngineAvailable())
        return;

    QStringList paths;
    for (const QUrl &url : urls) {
        if (url.isLocalFile()) {
            const QString path = url.toLocalFile();
            if (!path.isEmpty())
                paths.append(path);
        }
    }
    if (paths.isEmpty())
        return;

    if (panel->isArchiveMode()) {
        if (!archiveIsWritable(panel))
            return;
        appendToArchive(panel->archiveFilePath(), targetDir, paths,
                        panel->archivePassword());
        return;
    }

    // Local folder: the destination is the current folder or the folder
    // that was under the cursor.
    QString destination = targetDir;
    if (destination.isEmpty())
        destination = panel->currentPath();

    // Right-button drag: Windows shows a menu with what to do here.
    Qt::DropAction chosen = action;
    if (QApplication::mouseButtons() & Qt::RightButton) {
        QMenu menu(this);
        QAction *copy = menu.addAction(tr("Copy here"));
        QAction *move = menu.addAction(tr("Move here"));
        QAction *link = menu.addAction(tr("Link here"));
        menu.addSeparator();
        menu.addAction(tr("Cancel"));
        QAction *picked = menu.exec(QCursor::pos());
        if (picked == copy)
            chosen = Qt::CopyAction;
        else if (picked == move)
            chosen = Qt::MoveAction;
        else if (picked == link) {
            int made = 0;
            for (const QString &path : paths) {
                const QFileInfo info(path);
                const QString target =
                    QDir(destination).filePath(info.fileName());
                if (!QFileInfo::exists(target) && QFile::link(path, target))
                    ++made;
            }
            statusBar()->showMessage(tr("Created %1 link(s).").arg(made),
                                     6000);
            refreshPanels();
            return;
        }
        else
            return;
    }

    bool move;
    if (chosen == Qt::MoveAction)
        move = true;
    else if (chosen == Qt::CopyAction)
        move = false;
    else if (QApplication::keyboardModifiers() & Qt::ControlModifier)
        move = false;
    else if (QApplication::keyboardModifiers() & Qt::ShiftModifier)
        move = true;
    else {
        // Same file system -> move, like Windows Explorer.
        move = true;
        const QFileInfo destInfo(destination);
        for (const QString &path : paths) {
            const QFileInfo src(path);
            if (src.absolutePath() == destInfo.absoluteFilePath()
                || destination.startsWith(src.absoluteFilePath()
                                          + QLatin1Char('/'))) {
                move = false;      // would delete its own source
                break;
            }
            if (src.absolutePath() != destInfo.absoluteFilePath()
                && QStorageInfo(src.absolutePath()).device()
                       != QStorageInfo(destination).device())
                move = false;
        }
    }

    QStringList failures;
    int done = 0;
    for (const QString &path : paths) {
        const QFileInfo info(path);
        if (!info.exists())
            continue;
        // Never drop something into its own subtree.
        const QString target = QDir(destination).filePath(info.fileName());
        if (destination == info.absoluteFilePath()
            || destination.startsWith(info.absoluteFilePath()
                                      + QLatin1Char('/'))) {
            failures.append(tr("Cannot move %1 into itself.").arg(path));
            continue;
        }
        if (QFileInfo::exists(target)) {
            const auto answer = QMessageBox::question(
                this, tr("7zipShell"),
                tr("%1 already exists. Overwrite it?").arg(info.fileName()),
                QMessageBox::Yes | QMessageBox::No | QMessageBox::Cancel);
            if (answer == QMessageBox::Cancel)
                return;
            if (answer == QMessageBox::No)
                continue;
            if (QFileInfo(target).isDir())
                QDir(target).removeRecursively();
            else
                QFile::remove(target);
        }

        QString error;
        if (!copyRecursively(path, target, &error)) {
            failures.append(error);
            continue;
        }
        ++done;
        if (move) {
            if (info.isDir()) {
                if (!QDir(path).removeRecursively())
                    failures.append(tr("Cannot remove %1").arg(path));
            } else if (!QFile::remove(path)) {
                failures.append(tr("Cannot remove %1").arg(path));
            }
        }
    }

    if (!failures.isEmpty()) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Some items could not be processed:\n%1")
                                 .arg(failures.join(QLatin1Char('\n'))));
    }
    statusBar()->showMessage(
        move ? tr("Moved %1 item(s).").arg(done)
             : tr("Copied %1 item(s).").arg(done),
        6000);
    refreshPanels();
}

void MainWindow::addToArchive()
{
    if (!ensureEngineAvailable())
        return;
    FilePanel *panel = activePanel();
    if (panel->isArchiveMode())
        return;                       // use "Add Files to Archive..." there
    const QList<FileRow> rows = panel->selectedFileRows();
    if (rows.isEmpty()) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Select the files to compress first."));
        return;
    }

    const QString defaultPath = defaultArchiveName(
        rows, panel->currentPath(), AppSettings::defaultArchiveFormat());
    AddArchiveDialog dialog(defaultPath, selectedPathsForPanel(panel), this);
    if (dialog.exec() != QDialog::Accepted)
        return;
    if (dialog.archivePath().isEmpty()) {
        QMessageBox::warning(this, tr("7zipShell"), tr("Please enter an archive name."));
        return;
    }

    ArchiveJob::Request request = dialog.request();
    if (request.pathMode == QLatin1String("none"))
        request = stageWithoutPaths(request);
    runJob(request);
}

// "Path mode: No paths" - stage every file flat in a temporary folder so
// that the archive stores plain file names without any directories.
ArchiveJob::Request MainWindow::stageWithoutPaths(ArchiveJob::Request request)
{
    auto temp = std::make_shared<QTemporaryDir>();
    if (!temp->isValid()) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot create a temporary folder."));
        return request;
    }

    QStringList names;
    QSet<QString> used;
    const QStringList paths = request.items;
    for (const QString &path : paths) {
        const QFileInfo info(path);
        QList<QFileInfo> files;
        if (info.isDir()) {
            QDirIterator it(path, QDir::Files | QDir::Hidden | QDir::System,
                            QDirIterator::Subdirectories);
            while (it.hasNext()) {
                it.next();
                files.append(it.fileInfo());
            }
        } else {
            files.append(info);
        }

        for (const QFileInfo &file : std::as_const(files)) {
            QString name = file.fileName();
            // Keep names unique inside the flat tree.
            const QString stem = QFileInfo(name).completeBaseName();
            const QString suffix = QFileInfo(name).suffix();
            for (int i = 2; used.contains(name); ++i)
                name = suffix.isEmpty()
                           ? QStringLiteral("%1_%2").arg(stem).arg(i)
                           : QStringLiteral("%1_%2.%3").arg(stem).arg(i).arg(suffix);
            used.insert(name);

            const QString target = QDir(temp->path()).filePath(name);
            if (!QFile::link(file.absoluteFilePath(), target))
                continue;
            names.append(name);
        }
    }

    if (names.isEmpty())
        return request;

    request.workingDir = temp->path();
    request.items = names;
    request.keepAlive = temp;
    request.pathMode.clear();
    return request;
}

void MainWindow::addToArchiveQuick()
{
    if (!ensureEngineAvailable())
        return;
    FilePanel *panel = activePanel();
    if (panel->isArchiveMode())
        return;
    const QList<FileRow> rows = panel->selectedFileRows();
    if (rows.isEmpty())
        return;

    // Windows 7-Zip's "Add to <name>.7z": no dialog, last used settings.
    ArchiveJob::Request request;
    request.type = ArchiveJob::Type::Compress;
    request.archive = defaultArchiveName(
        rows, panel->currentPath(), AppSettings::defaultArchiveFormat());
    request.items = selectedPathsForPanel(panel);
    request.format = AppSettings::defaultArchiveFormat();
    request.level = AppSettings::defaultCompressionLevel();
    request.threads = 0;
    request.solid = true;
    runJob(request);
}

// ---------------------------------------------------------------------------
// Archive editing (Add / Delete / Rename / Create Folder inside an archive)
// ---------------------------------------------------------------------------

bool MainWindow::archiveIsWritable(FilePanel *panel)
{
    if (!panel->isArchiveMode())
        return false;
    if (SevenZ::isModifiable(panel->archiveFilePath()))
        return true;
    QMessageBox::information(
        this, tr("7zipShell"),
        tr("The archive format of\n%1\ncannot be modified by 7-Zip.\n\n"
           "Extract the files, change them and create a new archive instead.")
            .arg(panel->archiveFilePath()));
    return false;
}

void MainWindow::addFilesToArchive()
{
    FilePanel *panel = activePanel();
    if (!ensureEngineAvailable() || !archiveIsWritable(panel))
        return;

    const QStringList files = QFileDialog::getOpenFileNames(
        this, tr("Add Files to Archive"), panel->currentPath());
    if (files.isEmpty())
        return;
    appendToArchive(panel->archiveFilePath(), panel->archiveInnerDir(), files,
                    panel->archivePassword());
}

// Holds two keep-alive handles: the caller's extracted tree and the
// staging tree this function builds on top of it.
struct KeepAlivePair {
    std::shared_ptr<void> first;
    std::shared_ptr<void> second;
};

void MainWindow::appendToArchive(const QString &archive, const QString &innerDir,
                                 const QStringList &localPaths,
                                 const QString &password,
                                 std::shared_ptr<void> keepAlive)
{
    ArchiveJob::Request request;
    request.type = ArchiveJob::Type::Compress;
    request.append = true;
    request.archive = archive;
    request.password = password;
    request.level = AppSettings::defaultCompressionLevel();
    request.format = QFileInfo(archive).suffix().toLower();

    if (innerDir.isEmpty()) {
        request.items = localPaths;
        request.keepAlive = keepAlive;
        runJob(request);
        return;
    }

    // 7-Zip stores the path as it is given on the command line, so files
    // added to a subfolder are staged in a temporary tree (as symlinks,
    // which 7-Zip follows) and added with relative names.
    auto temp = std::make_shared<QTemporaryDir>();
    if (!temp->isValid()) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot create a temporary folder."));
        return;
    }

    QStringList relativeItems;
    for (const QString &path : localPaths) {
        const QFileInfo info(path);
        const QString relative = innerDir + QLatin1Char('/') + info.fileName();
        const QString target = QDir(temp->path()).filePath(relative);
        QDir().mkpath(QFileInfo(target).absolutePath());
        if (!QFile::link(path, target)) {
            QMessageBox::warning(
                this, tr("7zipShell"),
                tr("Cannot prepare %1 for adding.").arg(info.fileName()));
            return;
        }
        relativeItems.append(relative);
    }

    request.workingDir = temp->path();
    request.items = relativeItems;
    // Both trees must survive until the job finished: the staging tree
    // holds symlinks that point into the caller's extracted tree.
    request.keepAlive =
        std::make_shared<KeepAlivePair>(KeepAlivePair{keepAlive, temp});
    runJob(request);
}

void MainWindow::deleteArchiveEntries()
{
    FilePanel *panel = activePanel();
    if (!ensureEngineAvailable() || !archiveIsWritable(panel))
        return;
    const QList<FileRow> rows = panel->selectedFileRows();
    if (rows.isEmpty())
        return;

    if (AppSettings::confirmDelete()) {
        const auto answer = QMessageBox::question(
            this, tr("7zipShell"),
            tr("Delete %1 item(s) from the archive?").arg(rows.size()),
            QMessageBox::Yes | QMessageBox::No);
        if (answer != QMessageBox::Yes)
            return;
    }

    ArchiveJob::Request request;
    request.type = ArchiveJob::Type::Delete;
    request.archive = panel->archiveFilePath();
    request.password = panel->archivePassword();
    for (const FileRow &row : rows)
        request.items.append(row.fullPath);
    runJob(request);
}

void MainWindow::renameArchiveEntry()
{
    FilePanel *panel = activePanel();
    if (!ensureEngineAvailable() || !archiveIsWritable(panel))
        return;
    const FileRow row = panel->currentFileRow();
    if (row.name.isEmpty() || row.isDotDot)
        return;

    bool ok = false;
    const QString newName = QInputDialog::getText(
        this, tr("Rename"), tr("New name:"), QLineEdit::Normal, row.name, &ok);
    if (!ok || newName.isEmpty() || newName == row.name)
        return;
    if (newName.contains(QLatin1Char('/'))) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("The name must not contain '/'."));
        return;
    }

    const QString parent =
        row.fullPath.contains(QLatin1Char('/'))
            ? row.fullPath.left(row.fullPath.lastIndexOf(QLatin1Char('/')))
            : QString();
    const QString newPath = parent.isEmpty()
                                ? newName
                                : parent + QLatin1Char('/') + newName;

    ArchiveJob::Request request;
    request.type = ArchiveJob::Type::Rename;
    request.archive = panel->archiveFilePath();
    request.password = panel->archivePassword();
    request.renames.append(qMakePair(row.fullPath, newPath));
    runJob(request);
}

void MainWindow::createFolderInArchive()
{
    FilePanel *panel = activePanel();
    if (!ensureEngineAvailable() || !archiveIsWritable(panel))
        return;

    bool ok = false;
    const QString name = QInputDialog::getText(
        this, tr("Create Folder"), tr("Folder name:"), QLineEdit::Normal,
        tr("New Folder"), &ok);
    if (!ok || name.trimmed().isEmpty())
        return;
    if (name.contains(QLatin1Char('/'))) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("The name must not contain '/'."));
        return;
    }

    auto temp = std::make_shared<QTemporaryDir>();
    if (!temp->isValid()) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot create a temporary folder."));
        return;
    }
    const QString innerDir = panel->archiveInnerDir();
    const QString relative = innerDir.isEmpty()
                                 ? name
                                 : innerDir + QLatin1Char('/') + name;
    if (!QDir(temp->path()).mkpath(relative)) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot create folder %1").arg(name));
        return;
    }

    // 7-Zip adds empty directories, which is how a folder gets stored.
    ArchiveJob::Request request;
    request.type = ArchiveJob::Type::Compress;
    request.append = true;
    request.archive = panel->archiveFilePath();
    request.password = panel->archivePassword();
    request.level = 0;
    request.workingDir = temp->path();
    request.items.append(relative);
    request.keepAlive = temp;
    runJob(request);
}

void MainWindow::extractArchive()
{
    if (!ensureEngineAvailable())
        return;

    FilePanel *panel = activePanel();
    ArchiveJob::Request request;
    request.type = ArchiveJob::Type::Extract;

    if (panel->isArchiveMode()) {
        QStringList items;
        for (const FileRow &row : panel->selectedFileRows())
            items.append(row.fullPath);

        const QString destination =
            AppSettings::defaultExtractDir().isEmpty()
                ? QDir::homePath()
                : AppSettings::defaultExtractDir();
        ExtractDialog dialog(panel->archiveFilePath(), destination, items, this);
        if (dialog.exec() != QDialog::Accepted)
            return;
        runJob(dialog.request());
        return;
    }

    // Local mode: F5 behaves like a copy / move of the selected files.
    const QList<FileRow> rows = panel->selectedFileRows();
    if (rows.isEmpty()) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Select the files to copy first."));
        return;
    }

    // Only a selection consisting solely of archives means "extract";
    // anything else falls back to the F5 copy behaviour.
    int archiveCount = 0;
    for (const FileRow &row : rows) {
        if (!row.isDir && isArchiveFile(row.fullPath))
            ++archiveCount;
    }
    if (archiveCount != rows.size()) {
        copySelected(false);
        return;
    }

    const QList<QPair<QString, QStringList>> targets =
        extractionTargets(panel);
    if (targets.size() == 1) {
        ExtractDialog dialog(targets.first().first,
                             AppSettings::defaultExtractDir(), {}, this);
        if (dialog.exec() != QDialog::Accepted)
            return;
        runJob(dialog.request());
        return;
    }
    if (targets.size() > 1) {
        // Several archives: ask once for the destination, then unpack them
        // all there (Windows 7-Zip uses the same "Extract files..." flow).
        QString startDir = AppSettings::defaultExtractDir();
        if (startDir.isEmpty())
            startDir = panel->currentPath();
        const QString destination = QFileDialog::getExistingDirectory(
            this, tr("Extract to Folder"), startDir);
        if (destination.isEmpty())
            return;

        QList<ArchiveJob::Request> requests;
        for (const auto &target : targets) {
            ArchiveJob::Request request;
            request.type = ArchiveJob::Type::Extract;
            request.archive = target.first;
            request.outputDir = destination;
            request.items = target.second;
            requests.append(request);
        }
        runJobs(requests);
        return;
    }

    copySelected(false);
}

void MainWindow::testArchive()
{
    if (!ensureEngineAvailable())
        return;
    FilePanel *panel = activePanel();
    // A multi-selection of archives is tested as a batch.
    if (!panel->isArchiveMode() && extractionTargets(panel).size() > 1) {
        testSelectedArchives();
        return;
    }
    QString archivePath;
    if (panel->isArchiveMode()) {
        archivePath = panel->archiveFilePath();
    } else {
        const FileRow row = panel->currentFileRow();
        if (!row.isDir && isArchiveFile(row.fullPath))
            archivePath = row.fullPath;
    }
    if (archivePath.isEmpty()) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Select an archive to test."));
        return;
    }

    ArchiveJob::Request request;
    request.type = ArchiveJob::Type::Test;
    request.archive = archivePath;
    runJob(request);
}

void MainWindow::viewFile()
{
    FilePanel *panel = activePanel();
    const FileRow row = panel->currentFileRow();
    if (row.name.isEmpty() || row.isDir) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Select a file to view."));
        return;
    }
    FileViewer::view(this, row,
                     panel->isArchiveMode() ? panel->archiveFilePath()
                                            : QString());
}

void MainWindow::editFile()
{
    FilePanel *panel = activePanel();
    const FileRow row = panel->currentFileRow();
    if (row.name.isEmpty() || row.isDir)
        return;

    if (panel->isArchiveMode()) {
        QMessageBox::information(
            this, tr("7zipShell"),
            tr("Editing files inside an archive is not supported yet.\n"
               "Extract the file first."));
        return;
    }

    // Options > Editor can name a specific editor; otherwise the system
    // default application handles the file.
    const QString editor = AppSettings::editorProgram();
    if (!editor.isEmpty()) {
        if (QProcess::startDetached(editor, QStringList{row.fullPath})) {
            statusBar()->showMessage(
                tr("Opened %1 in %2").arg(row.name, editor), 6000);
            return;
        }
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot start %1.").arg(editor));
        return;
    }
    QDesktopServices::openUrl(QUrl::fromLocalFile(row.fullPath));
}

void MainWindow::fileProperties()
{
    FilePanel *panel = activePanel();
    QList<FileRow> rows = panel->selectedFileRows();
    if (rows.isEmpty()) {
        const FileRow current = panel->currentFileRow();
        if (!current.name.isEmpty())
            rows.append(current);
    }
    PropertiesDialog dialog(rows, panel->currentPath(), this);
    dialog.exec();
}

void MainWindow::renameFile()
{
    FilePanel *panel = activePanel();
    if (panel->isArchiveMode()) {
        renameArchiveEntry();
        return;
    }
    const FileRow row = panel->currentFileRow();
    if (row.name.isEmpty() || row.isDotDot)
        return;

    bool ok = false;
    const QString newName = QInputDialog::getText(
        this, tr("Rename"), tr("New name:"), QLineEdit::Normal, row.name, &ok);
    if (!ok || newName.isEmpty() || newName == row.name)
        return;

    const QString newPath = QDir(panel->currentPath()).filePath(newName);
    if (!QFile::rename(row.fullPath, newPath)) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot rename %1 to %2").arg(row.name, newName));
        return;
    }
    panel->refresh();
}

void MainWindow::deleteFiles()
{
    FilePanel *panel = activePanel();
    if (panel->isArchiveMode()) {
        deleteArchiveEntries();
        return;
    }
    const QList<FileRow> rows = panel->selectedFileRows();
    if (rows.isEmpty())
        return;

    if (AppSettings::confirmDelete()) {
        const auto answer = QMessageBox::question(
            this, tr("7zipShell"),
            tr("Delete %1 item(s)?").arg(rows.size()),
            QMessageBox::Yes | QMessageBox::No);
        if (answer != QMessageBox::Yes)
            return;
    }

    QStringList failures;
    for (const FileRow &row : rows) {
        bool success = row.isDir ? QDir(row.fullPath).removeRecursively()
                                 : QFile::remove(row.fullPath);
        if (!success)
            failures.append(row.name);
    }
    if (!failures.isEmpty()) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Could not delete:\n%1").arg(failures.join(QLatin1Char('\n'))));
    }
    panel->refresh();
}

void MainWindow::newFolder()
{
    FilePanel *panel = activePanel();
    if (panel->isArchiveMode()) {
        createFolderInArchive();
        return;
    }
    bool ok = false;
    const QString name = QInputDialog::getText(
        this, tr("Create Folder"), tr("Folder name:"), QLineEdit::Normal,
        tr("New Folder"), &ok);
    if (!ok || name.isEmpty())
        return;
    if (!QDir().mkpath(QDir(panel->currentPath()).filePath(name))) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot create folder %1").arg(name));
        return;
    }
    panel->refresh();
}

// Copy or move entries to another folder inside the archive.  7-Zip cannot
// move items within an archive, so they are unpacked, added at the new
// place and (for a move) deleted from the old one.
void MainWindow::copyArchiveEntries(bool move)
{
    FilePanel *panel = activePanel();
    if (!ensureEngineAvailable() || !archiveIsWritable(panel))
        return;

    QStringList items;
    for (const FileRow &row : panel->selectedFileRows()) {
        if (!row.isDotDot)
            items.append(row.fullPath);
    }
    if (items.isEmpty())
        return;

    // Destination folder inside the archive.
    QStringList folders{QString(), QStringLiteral("/")};
    for (const FileRow &row : panel->allFileRows()) {
        if (row.isDir && !row.isDotDot && !row.isVirtualDir)
            folders.append(row.fullPath);
    }
    folders.removeDuplicates();

    bool ok = false;
    const QString chosen = QInputDialog::getItem(
        this, move ? tr("Move To") : tr("Copy To"),
        tr("Destination folder inside the archive:"), folders, 0, true, &ok);
    if (!ok)
        return;

    QString destination = chosen.trimmed();
    while (destination.startsWith(QLatin1Char('/')))
        destination.remove(0, 1);
    while (destination.endsWith(QLatin1Char('/')))
        destination.chop(1);

    std::shared_ptr<QTemporaryDir> temp;
    if (!extractEntriesToTemp(panel->archiveFilePath(), items,
                              panel->archivePassword(), &temp)) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot extract the files from the archive."));
        return;
    }

    QStringList localPaths;
    for (const QString &item : items) {
        const QString path = QDir(temp->path()).filePath(item);
        if (QFileInfo::exists(path))
            localPaths.append(path);
    }
    if (localPaths.isEmpty())
        return;

    // The extracted tree has to outlive the job: the staging tree inside
    // appendToArchive() points into it with symlinks.
    appendToArchive(panel->archiveFilePath(), destination, localPaths,
                    panel->archivePassword(), temp);

    if (!move)
        return;

    // Delete the originals only after the copy was queued.
    ArchiveJob::Request del;
    del.type = ArchiveJob::Type::Delete;
    del.archive = panel->archiveFilePath();
    del.password = panel->archivePassword();
    del.items = items;
    del.keepAlive = temp;
    runJob(del);
}

// Windows 7-Zip's "Create File" (Shift+F4): create an empty file, in the
// current folder or inside the open archive.
void MainWindow::createFile()
{
    FilePanel *panel = activePanel();
    if (!ensureEngineAvailable())
        return;

    bool ok = false;
    const QString name = QInputDialog::getText(
        this, tr("Create File"), tr("File name:"), QLineEdit::Normal,
        tr("New File.txt"), &ok);
    if (!ok || name.trimmed().isEmpty())
        return;
    if (name.contains(QLatin1Char('/'))) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("The name must not contain '/'."));
        return;
    }

    if (!panel->isArchiveMode()) {
        const QString path = QDir(panel->currentPath()).filePath(name);
        if (QFileInfo::exists(path)) {
            QMessageBox::information(this, tr("7zipShell"),
                                     tr("%1 already exists.").arg(name));
            return;
        }
        QFile file(path);
        if (!file.open(QIODevice::WriteOnly)) {
            QMessageBox::warning(this, tr("7zipShell"),
                                 tr("Cannot create file %1").arg(name));
            return;
        }
        file.close();
        panel->refresh();
        return;
    }

    if (!archiveIsWritable(panel))
        return;

    auto temp = std::make_shared<QTemporaryDir>();
    if (!temp->isValid()) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot create a temporary folder."));
        return;
    }
    QFile file(temp->filePath(name));
    if (!file.open(QIODevice::WriteOnly)) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot create file %1").arg(name));
        return;
    }
    file.close();

    appendToArchive(panel->archiveFilePath(), panel->archiveInnerDir(),
                    QStringList{temp->filePath(name)}, panel->archivePassword(),
                    temp);
}

// Windows 7-Zip's "Link..." dialog: create a symbolic or hard link.
void MainWindow::createLink()
{
    FilePanel *panel = activePanel();
    if (panel->isArchiveMode())
        return;

    const QList<FileRow> rows = panel->selectedFileRows();
    const FileRow current = panel->currentFileRow();
    const QString source = rows.size() == 1 ? rows.first().fullPath
                          : current.isDotDot ? QString()
                                            : current.fullPath;
    if (source.isEmpty()) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Select the file to link first."));
        return;
    }

    QDialog dialog(this);
    dialog.setWindowTitle(tr("Link"));
    auto *form = new QFormLayout(&dialog);
    form->addRow(tr("Target:"), new QLabel(source, &dialog));

    auto *typeCombo = new QComboBox(&dialog);
    typeCombo->addItem(tr("Symbolic link"), QStringLiteral("sym"));
    typeCombo->addItem(tr("Hard link"), QStringLiteral("hard"));
    form->addRow(tr("Link type:"), typeCombo);

    auto *nameEdit = new QLineEdit(
        QFileInfo(source).fileName() + QStringLiteral(".link"), &dialog);
    form->addRow(tr("Link name:"), nameEdit);

    auto *buttons = new QDialogButtonBox(
        QDialogButtonBox::Ok | QDialogButtonBox::Cancel, &dialog);
    buttons->button(QDialogButtonBox::Ok)->setText(tr("OK"));
    buttons->button(QDialogButtonBox::Cancel)->setText(tr("Cancel"));
    connect(buttons, &QDialogButtonBox::accepted, &dialog, &QDialog::accept);
    connect(buttons, &QDialogButtonBox::rejected, &dialog, &QDialog::reject);
    form->addRow(buttons);

    if (dialog.exec() != QDialog::Accepted)
        return;

    const QString name = nameEdit->text().trimmed();
    if (name.isEmpty() || name.contains(QLatin1Char('/'))) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("The name must not contain '/'."));
        return;
    }
    const QString linkPath = QDir(panel->currentPath()).filePath(name);
    if (QFileInfo::exists(linkPath)) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("%1 already exists.").arg(name));
        return;
    }

    QString error;
    const bool symbolic =
        typeCombo->currentData().toString() == QLatin1String("sym");
    if (symbolic) {
        if (!QFile::link(source, linkPath))
            error = tr("Cannot create the symbolic link.");
    } else {
        if (::link(QFile::encodeName(source).constData(),
                   QFile::encodeName(linkPath).constData()) != 0)
            error = QString::fromLocal8Bit(strerror(errno));
    }

    if (!error.isEmpty()) {
        QMessageBox::warning(this, tr("7zipShell"), error);
        return;
    }
    statusBar()->showMessage(tr("Created link: %1").arg(name), 6000);
    panel->refresh();
}

// -----------------------------------------------------------------------
// View extras: Flat View, folder history, favorites, bookmarks
// -----------------------------------------------------------------------

void MainWindow::toggleFlatView()
{
    const bool on = m_flatViewAction->isChecked();
    for (FilePanel *panel : {m_leftPanel, m_rightPanel})
        panel->setFlatView(on);
}

void MainWindow::showFoldersHistory()
{
    FilePanel *panel = activePanel();
    const QStringList paths = panel->history();
    if (paths.isEmpty()) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("No folders have been visited yet."));
        return;
    }

    QDialog dialog(this);
    dialog.setWindowTitle(tr("Folders History"));
    dialog.resize(520, 380);
    auto *layout = new QVBoxLayout(&dialog);
    layout->addWidget(new QLabel(tr("Double-click a folder to open it:"),
                                 &dialog));

    auto *list = new QListWidget(&dialog);
    for (const QString &path : paths)
        list->addItem(path);
    list->setCurrentRow(list->count() - 1);
    layout->addWidget(list, 1);

    auto *buttons = new QDialogButtonBox(QDialogButtonBox::Close, &dialog);
    buttons->button(QDialogButtonBox::Close)->setText(tr("Close"));
    connect(buttons, &QDialogButtonBox::rejected, &dialog, &QDialog::reject);
    connect(buttons, &QDialogButtonBox::accepted, &dialog, &QDialog::accept);
    layout->addWidget(buttons);

    connect(list, &QListWidget::itemDoubleClicked, this,
            [&dialog, panel, list]() {
                const QListWidgetItem *item = list->currentItem();
                if (!item)
                    return;
                panel->navigateTo(item->text());
                dialog.accept();
            });

    dialog.exec();
}

void MainWindow::addFavorite()
{
    const QString path = activePanel()->currentPath();
    if (path.isEmpty())
        return;
    QStringList paths = AppSettings::favorites();
    if (paths.contains(path)) {
        statusBar()->showMessage(tr("Already in Favorites: %1").arg(path),
                                 6000);
        return;
    }
    paths.append(path);
    paths.sort(Qt::CaseInsensitive);
    AppSettings::setFavorites(paths);
    statusBar()->showMessage(tr("Added to Favorites: %1").arg(path), 6000);
}

void MainWindow::removeFavorite()
{
    const QString path = activePanel()->currentPath();
    QStringList paths = AppSettings::favorites();
    if (paths.removeAll(path) == 0) {
        statusBar()->showMessage(tr("Not in Favorites: %1").arg(path), 6000);
        return;
    }
    AppSettings::setFavorites(paths);
    statusBar()->showMessage(tr("Removed from Favorites: %1").arg(path), 6000);
}

void MainWindow::openBookmark(int index)
{
    const QString path = AppSettings::bookmark(index);
    if (path.isEmpty()) {
        statusBar()->showMessage(tr("Bookmark %1 is empty.").arg(index), 6000);
        return;
    }
    if (!QFileInfo::exists(path)) {
        statusBar()->showMessage(
            tr("Bookmark %1 points to a missing folder: %2").arg(index).arg(path),
            6000);
        return;
    }
    activePanel()->navigateTo(path);
}

void MainWindow::setBookmark(int index)
{
    const QString path = activePanel()->currentPath();
    if (path.isEmpty())
        return;
    AppSettings::setBookmark(index, path);
    statusBar()->showMessage(
        tr("Bookmark %1 = %2").arg(index).arg(path), 6000);
}

// Linux counterpart of the Windows 7-Zip SFX module: packs the selection
// into a .run file that extracts itself with /bin/sh and tar.
void MainWindow::createSelfExtractor()
{
    FilePanel *panel = activePanel();
    if (panel->isArchiveMode())
        return;

    const QList<FileRow> rows = panel->selectedFileRows();
    if (rows.isEmpty()) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Select the files to pack first."));
        return;
    }

    QStringList paths;
    QString base;
    for (const FileRow &row : rows) {
        if (row.isDotDot)
            continue;
        paths.append(row.fullPath);
        if (base.isEmpty())
            base = row.isDir ? row.name : QFileInfo(row.name).completeBaseName();
    }
    if (paths.isEmpty())
        return;

    const QString suggested =
        QDir(panel->currentPath()).filePath(base + QStringLiteral(".run"));
    const QString output = QFileDialog::getSaveFileName(
        this, tr("Create Self-Extracting Package"), suggested,
        tr("Self-extracting package (*.run);;All files (*)"));
    if (output.isEmpty())
        return;

    QString error;
    if (!FileSfx::create(paths, output, &error)) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot create the package:\n%1").arg(error));
        return;
    }
    statusBar()->showMessage(tr("Created %1").arg(output), 8000);
    panel->refresh();
}

// ---------------------------------------------------------------------------
// Split / Combine (raw byte volumes, like the 7-Zip File Manager commands)
// ---------------------------------------------------------------------------

void MainWindow::splitFile()
{
    FilePanel *panel = activePanel();
    if (panel->isArchiveMode()) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Close the archive to split a file."));
        return;
    }
    const QList<FileRow> rows = panel->selectedFileRows();
    if (rows.size() != 1 || rows.first().isDir) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Select a single file to split."));
        return;
    }
    const QFileInfo info(rows.first().fullPath);
    if (info.size() <= 0) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("The file is empty."));
        return;
    }

    QInputDialog dialog(this);
    dialog.setWindowTitle(tr("Split File"));
    dialog.setLabelText(tr("Volume size for \"%1\"\n"
                           "(for example 100m, 650m, 1g, 4480m):")
                            .arg(info.fileName()));
    dialog.setComboBoxItems({QStringLiteral("100m"), QStringLiteral("650m"),
                             QStringLiteral("1g"), QStringLiteral("4480m")});
    dialog.setComboBoxEditable(true);
    dialog.setTextValue(QStringLiteral("100m"));
    if (dialog.exec() != QDialog::Accepted)
        return;

    const qint64 volumeBytes = FileSplitter::parseSize(dialog.textValue());
    if (volumeBytes <= 0) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Invalid volume size: %1").arg(dialog.textValue()));
        return;
    }

    QProgressDialog progress(tr("Splitting %1...").arg(info.fileName()),
                             tr("Cancel"), 0, 100, this);
    progress.setWindowModality(Qt::WindowModal);
    progress.setMinimumDuration(0);
    progress.setAutoClose(false);
    progress.show();

    QString error;
    bool cancelled = false;
    const QStringList volumes = FileSplitter::split(
        info.filePath(), volumeBytes, &error,
        [&progress, &cancelled](qint64 done, qint64 total) {
            progress.setValue(static_cast<int>(done * 100 / qMax<qint64>(1, total)));
            QCoreApplication::processEvents();
            cancelled = progress.wasCanceled();
            return !cancelled;
        });
    progress.close();

    if (volumes.isEmpty()) {
        if (!cancelled)
            QMessageBox::warning(this, tr("7zipShell"),
                                 tr("Cannot split the file:\n%1").arg(error));
        return;
    }
    statusBar()->showMessage(
        tr("Split into %1 volume(s): %2").arg(volumes.size()).arg(volumes.first()),
        8000);
    panel->refresh();
}

void MainWindow::combineFile()
{
    FilePanel *panel = activePanel();
    if (panel->isArchiveMode()) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Close the archive to combine files."));
        return;
    }

    QString firstVolume;
    const QList<FileRow> rows = panel->selectedFileRows();
    if (rows.size() == 1 && !rows.first().isDir
        && rows.first().name.endsWith(QLatin1String(".001")))
        firstVolume = rows.first().fullPath;

    if (firstVolume.isEmpty()) {
        firstVolume = QFileDialog::getOpenFileName(
            this, tr("Combine Files"), panel->currentPath(),
            tr("Split volumes (*.001);;All files (*)"));
        if (firstVolume.isEmpty())
            return;
    }

    const QString output = FileSplitter::baseNameFor(firstVolume);
    if (output.isEmpty()) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("The first volume must end with .001"));
        return;
    }
    if (QFileInfo::exists(output)) {
        const auto answer = QMessageBox::question(
            this, tr("Combine Files"),
            tr("%1 already exists. Overwrite it?").arg(QFileInfo(output).fileName()),
            QMessageBox::Yes | QMessageBox::No);
        if (answer != QMessageBox::Yes)
            return;
    }

    QProgressDialog progress(tr("Combining volumes..."), tr("Cancel"), 0, 100,
                             this);
    progress.setWindowModality(Qt::WindowModal);
    progress.setMinimumDuration(0);
    progress.setAutoClose(false);
    progress.show();

    QString error;
    bool cancelled = false;
    const bool ok = FileSplitter::combine(
        firstVolume, output, &error,
        [&progress, &cancelled](qint64 done, qint64 total) {
            progress.setValue(static_cast<int>(done * 100 / qMax<qint64>(1, total)));
            QCoreApplication::processEvents();
            cancelled = progress.wasCanceled();
            return !cancelled;
        });
    progress.close();

    if (!ok) {
        if (!cancelled)
            QMessageBox::warning(this, tr("7zipShell"),
                                 tr("Cannot combine the volumes:\n%1").arg(error));
        return;
    }
    statusBar()->showMessage(tr("Combined into: %1").arg(output), 8000);
    panel->refresh();
}

// ---------------------------------------------------------------------------
// Edit menu
// ---------------------------------------------------------------------------

void MainWindow::moveFiles()
{
    copySelected(true);
}

void MainWindow::selectAllFiles()
{
    activePanel()->selectAll();
}

void MainWindow::deselectAllFiles()
{
    activePanel()->deselectAll();
}

void MainWindow::invertSelection()
{
    activePanel()->invertSelection();
}

void MainWindow::switchPanel()
{
    if (!m_splitter->isVisible() || m_leftPanel->isHidden()
        || m_rightPanel->isHidden()) {
        return;
    }
    setActivePanel(activePanel() == m_leftPanel ? m_rightPanel : m_leftPanel);
    activePanel()->setFocusToView();
}

void MainWindow::setViewMode(int mode)
{
    const auto viewMode = FilePanel::ViewMode(mode);
    for (int i = 0; i < 4; ++i) {
        if (m_viewModeActions[i])
            m_viewModeActions[i]->setChecked(i == mode);
    }
    for (FilePanel *panel : {m_leftPanel, m_rightPanel})
        panel->setViewMode(viewMode);
    activePanel()->setFocusToView();
}

void MainWindow::sortByColumn(int column)
{
    if (column < 0)
        activePanel()->setUnsorted();
    else
        activePanel()->sortBy(column);
}

void MainWindow::selectByType()
{
    activePanel()->selectByExtension(true);
}

void MainWindow::deselectByType()
{
    activePanel()->selectByExtension(false);
}

void MainWindow::selectByMask()
{
    bool ok = false;
    const QString pattern = QInputDialog::getText(
        this, tr("Select by Mask"), tr("File mask:"), QLineEdit::Normal,
        QStringLiteral("*.*"), &ok);
    if (ok && !pattern.isEmpty())
        activePanel()->selectByMask(pattern, true);
}

void MainWindow::deselectByMask()
{
    bool ok = false;
    const QString pattern = QInputDialog::getText(
        this, tr("Deselect by Mask"), tr("File mask:"), QLineEdit::Normal,
        QStringLiteral("*.*"), &ok);
    if (ok && !pattern.isEmpty())
        activePanel()->selectByMask(pattern, false);
}

// ---------------------------------------------------------------------------
// View / Tools
// ---------------------------------------------------------------------------

void MainWindow::toggleDualPanel()
{
    const bool on = m_dualPanelAction->isChecked();
    m_rightPanel->setVisible(on);
    AppSettings::setDualPanel(on);
}

void MainWindow::toggleHidden()
{
    AppSettings::setShowHidden(m_hiddenAction->isChecked());
    refreshPanels();
}

void MainWindow::refreshPanels()
{
    m_leftPanel->refresh();
    if (m_rightPanel->isVisible())
        m_rightPanel->refresh();
    updateStatus();
}

void MainWindow::restorePanelState(const QString &left, const QString &right)
{
    const auto restore = [](FilePanel *panel, const QString &path) {
        if (path.isEmpty())
            return;
        const QFileInfo info(path);
        if (info.isDir())
            panel->navigateTo(info.absoluteFilePath());
        else if (info.exists())
            panel->openArchive(path);
    };
    restore(m_leftPanel, left);
    restore(m_rightPanel, right);
}

// Qt resolves tr() when a widget is created, so texts already on screen
// do not change when a new translator is installed.  Everything here is
// built in the constructor, so the window is rebuilt instead - the switch
// is immediate and needs no restart.
void MainWindow::changeLanguageTo(const QString &language)
{
    if (AppSettings::language() == language)
        return;

    const auto panelPath = [](FilePanel *panel) {
        return panel->isArchiveMode() ? panel->archiveFilePath()
                                      : panel->currentPath();
    };
    const QString left = panelPath(m_leftPanel);
    const QString right = panelPath(m_rightPanel);

    AppSettings::setLanguage(language);
    if (!Translation::apply(language)) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("The translation for %1 could not be loaded.")
                                 .arg(language));
        return;
    }

    auto *window = new MainWindow;
    window->setAttribute(Qt::WA_DeleteOnClose);
    window->restorePanelState(left, right);
    window->resize(size());
    if (isMaximized())
        window->showMaximized();
    else
        window->show();
    window->raise();
    window->activateWindow();

    // Show the new window first so closing this one does not make the
    // application think its last window went away.
    qApp->setQuitOnLastWindowClosed(false);
    close();
    qApp->setQuitOnLastWindowClosed(true);
}

void MainWindow::changeLanguage()
{
    changeLanguageTo(AppSettings::language() == QLatin1String("en")
                         ? QStringLiteral("zh_CN")
                         : QStringLiteral("en"));
}

void MainWindow::showBenchmark()
{
    BenchmarkDialog dialog(this);
    dialog.exec();
}

void MainWindow::showOptions()
{
    OptionsDialog dialog(this);
    if (dialog.exec() == QDialog::Accepted) {
        m_hiddenAction->setChecked(AppSettings::showHidden());
        Theme::apply(AppSettings::theme());

        // The listing and the view options take effect on the next load.
        for (FilePanel *panel : {m_leftPanel, m_rightPanel}) {
            panel->refresh();
            panel->applyViewOptions();
        }
    }
}

// ---------------------------------------------------------------------------
// Panel events
// ---------------------------------------------------------------------------

void MainWindow::openPath(const QString &path)
{
    const QFileInfo info(path);
    if (info.isDir()) {
        activePanel()->navigateTo(info.absoluteFilePath());
    } else if (info.exists()) {
        activePanel()->openArchive(info.absoluteFilePath());
    }
}

void MainWindow::debugShowContextMenu()
{
    FilePanel *panel = activePanel();
    const QString select = qEnvironmentVariable("SEVENZIP_GUI_MENU_SELECT");
    if (select.isEmpty())
        panel->selectFirstRow();
    else
        panel->debugSelectRowsByName(select);
    panel->debugSendContextMenu();
}

void MainWindow::onOpenRequested(const FileRow &row)
{
    FilePanel *panel = activePanel();

    if (row.isDotDot) {
        panel->goUp();
        return;
    }
    if (row.isDir) {
        if (panel->isArchiveMode())
            panel->enterArchiveDir(row.fullPath);
        else
            panel->navigateTo(row.fullPath);
        return;
    }
    if (!panel->isArchiveMode() && isArchiveFile(row.fullPath)) {
        panel->openArchive(row.fullPath);
        return;
    }
    FileViewer::view(this, row,
                     panel->isArchiveMode() ? panel->archiveFilePath()
                                            : QString());
}

void MainWindow::onArchiveOpenRequested(const QString &path)
{
    activePanel()->openArchive(path);
}

// ---------------------------------------------------------------------------
// Context menu (right click) - follows the 7-Zip File Manager layout
// ---------------------------------------------------------------------------

// Everything the context menu's extract actions operate on:
//  - archive mode: one target, the browsed archive, items = selected entries
//    (empty items = the whole archive)
//  - local mode: one target per selected archive file
QList<QPair<QString, QStringList>> MainWindow::extractionTargets(
    FilePanel *panel) const
{
    QList<QPair<QString, QStringList>> targets;
    if (panel->isArchiveMode()) {
        QStringList items;
        for (const FileRow &row : panel->selectedFileRows())
            items.append(row.fullPath);
        targets.append(qMakePair(panel->archiveFilePath(), items));
        return targets;
    }
    for (const FileRow &row : panel->selectedFileRows()) {
        if (!row.isDir && isArchiveFile(row.fullPath))
            targets.append(qMakePair(row.fullPath, QStringList()));
    }
    return targets;
}

QString MainWindow::contextDestination(FilePanel *panel) const
{
    if (panel->isArchiveMode())
        return QFileInfo(panel->archiveFilePath()).absolutePath();
    return panel->currentPath();
}

void MainWindow::extractSelectionHere()
{
    FilePanel *panel = activePanel();
    const QList<QPair<QString, QStringList>> targets =
        extractionTargets(panel);
    if (targets.isEmpty()) {
        // Plain files selected in a folder: same as the F5 copy.
        copySelected(false);
        return;
    }

    const QString destination = contextDestination(panel);
    QList<ArchiveJob::Request> requests;
    for (const auto &target : targets) {
        ArchiveJob::Request request;
        request.type = ArchiveJob::Type::Extract;
        request.archive = target.first;
        request.outputDir = destination;
        request.items = target.second;
        requests.append(request);
    }
    runJobs(requests);
}

void MainWindow::extractSelectionToFolder()
{
    FilePanel *panel = activePanel();
    const QList<QPair<QString, QStringList>> targets =
        extractionTargets(panel);
    if (targets.isEmpty())
        return;

    const QString destination = contextDestination(panel);
    QList<ArchiveJob::Request> requests;
    for (const auto &target : targets) {
        ArchiveJob::Request request;
        request.type = ArchiveJob::Type::Extract;
        request.archive = target.first;
        // "Extract to "name\"" - one folder per archive.
        request.outputDir = QDir(destination).filePath(
            QFileInfo(target.first).completeBaseName());
        request.items = target.second;
        requests.append(request);
    }
    runJobs(requests);
}

void MainWindow::extractSelectionToOtherPanel()
{
    FilePanel *panel = activePanel();
    FilePanel *other = inactivePanel();
    if (other->isArchiveMode() || other->currentPath().isEmpty()) {
        QMessageBox::information(
            this, tr("7zipShell"),
            tr("The other panel is not a local folder.\n"
               "Switch the other panel to a folder first (F9 shows both panels)."));
        return;
    }

    const QList<QPair<QString, QStringList>> targets =
        extractionTargets(panel);
    if (targets.isEmpty())
        return;

    QList<ArchiveJob::Request> requests;
    for (const auto &target : targets) {
        ArchiveJob::Request request;
        request.type = ArchiveJob::Type::Extract;
        request.archive = target.first;
        request.outputDir = other->currentPath();
        request.items = target.second;
        requests.append(request);
    }
    runJobs(requests);
}

void MainWindow::extractSelectionWithDialog()
{
    FilePanel *panel = activePanel();
    const QList<QPair<QString, QStringList>> targets =
        extractionTargets(panel);
    if (targets.isEmpty()) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Select an archive to extract."));
        return;
    }

    if (targets.size() == 1) {
        ExtractDialog dialog(targets.first().first,
                             AppSettings::defaultExtractDir(),
                             targets.first().second, this);
        if (dialog.exec() != QDialog::Accepted)
            return;
        runJob(dialog.request());
        return;
    }

    // Several archives: pick the destination once, then unpack them in order.
    QString startDir = AppSettings::defaultExtractDir();
    if (startDir.isEmpty())
        startDir = contextDestination(panel);
    const QString destination = QFileDialog::getExistingDirectory(
        this, tr("Extract to Folder"), startDir);
    if (destination.isEmpty())
        return;

    QList<ArchiveJob::Request> requests;
    for (const auto &target : targets) {
        ArchiveJob::Request request;
        request.type = ArchiveJob::Type::Extract;
        request.archive = target.first;
        request.outputDir = destination;
        request.items = target.second;
        requests.append(request);
    }
    runJobs(requests);
}

void MainWindow::testSelectedArchives()
{
    FilePanel *panel = activePanel();
    const QList<QPair<QString, QStringList>> targets =
        extractionTargets(panel);
    if (targets.isEmpty()) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Select an archive to test."));
        return;
    }

    QList<ArchiveJob::Request> requests;
    for (const auto &target : targets) {
        ArchiveJob::Request request;
        request.type = ArchiveJob::Type::Test;
        request.archive = target.first;
        requests.append(request);
    }
    runJobs(requests);
}

void MainWindow::computeChecksums(const QString &method, const QString &label)
{
    const QString shown = label.isEmpty() ? method : label;
    FilePanel *panel = activePanel();
    if (!panel->isArchiveMode()) {
        const QStringList paths = selectedPathsForPanel(panel);
        if (paths.isEmpty())
            return;
        auto *dialog = new ChecksumDialog(method, paths, this, shown);
        dialog->setAttribute(Qt::WA_DeleteOnClose);
        dialog->show();
        return;
    }

    // Inside an archive 7-Zip cannot hash entries directly, so the selected
    // items are extracted to a temporary folder first (Windows 7-Zip does
    // the same behind its "CRC SHA" submenu).
    QStringList items;
    for (const FileRow &row : panel->selectedFileRows())
        items.append(row.fullPath);
    if (items.isEmpty())
        return;

    auto temp = std::make_shared<QTemporaryDir>();
    if (!temp->isValid()) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot create a temporary folder."));
        return;
    }

    ArchiveJob::Request request;
    request.type = ArchiveJob::Type::Extract;
    request.archive = panel->archiveFilePath();
    request.password = panel->archivePassword();
    request.outputDir = temp->path();
    request.items = items;
    request.keepAlive = temp;

    auto *job = new ArchiveJob(this);
    auto *dialog = new ProgressDialog(tr("Preparing checksums..."), this);
    dialog->setAttribute(Qt::WA_DeleteOnClose, false);
    dialog->setDescription(tr("Extracting %1 item(s) for the checksum...")
                               .arg(items.size()));

    connect(job, &ArchiveJob::progress, dialog, &ProgressDialog::setProgress);
    connect(job, &ArchiveJob::logLine, dialog, &ProgressDialog::appendLog);
    connect(dialog, &ProgressDialog::cancelRequested, job, &ArchiveJob::cancel);

    connect(job, &ArchiveJob::finished, this,
            [this, job, dialog, temp, method, shown](bool ok, int,
                                                    const QString &message) {
                dialog->close();
                dialog->deleteLater();
                job->deleteLater();

                if (!ok) {
                    if (!job->wasCancelled()) {
                        QMessageBox::warning(this, tr("7zipShell"),
                                             tr("Cannot extract the files:\n%1")
                                                 .arg(message));
                    }
                    return;
                }

                QStringList paths;
                QDirIterator it(temp->path(), QDir::Files,
                                QDirIterator::Subdirectories);
                while (it.hasNext())
                    paths.append(it.next());
                if (paths.isEmpty())
                    return;

                // The temporary folder must survive until the dialog closes.
                auto *sums = new ChecksumDialog(method, paths, nullptr, shown);
                sums->setAttribute(Qt::WA_DeleteOnClose);
                sums->setWindowTitle(
                    tr("%1 Checksums (from archive)").arg(shown));
                connect(sums, &QObject::destroyed, this,
                        [temp]() { (void)temp; });
                sums->show();
            });

    job->start(request);
}

void MainWindow::showPanelContextMenu(FilePanel *panel, const QPoint &globalPos)
{
    setActivePanel(panel);

    const QList<FileRow> rows = panel->selectedFileRows();
    const FileRow current = panel->currentFileRow();
    const bool archiveMode = panel->isArchiveMode();
    const bool single = rows.size() == 1;
    const bool hasSelection = !rows.isEmpty();

    int dirCount = 0;
    int archiveCount = 0;
    for (const FileRow &row : rows) {
        if (row.isDir)
            ++dirCount;
        else if (isArchiveFile(row.fullPath))
            ++archiveCount;
    }
    const bool selectionHasArchive = archiveCount > 0;
    const bool onlyFiles = hasSelection && dirCount == 0;

    QMenu menu(this);
    const auto addSeparator = [&menu]() {
        if (!menu.isEmpty() && !menu.actions().last()->isSeparator())
            menu.addSeparator();
    };
    const auto runMenu = [&menu, &globalPos]() {
        // Smoke-test hook: render the menu to a PNG instead of blocking, and
        // optionally trigger one of its actions (used by the UI smoke runs).
        if (qEnvironmentVariableIsSet("SEVENZIP_GUI_MENU_SHOT")) {
            const QString out = qEnvironmentVariable("SEVENZIP_GUI_MENU_SHOT");
            menu.popup(globalPos);
            for (int i = 0; i < 4; ++i)
                QApplication::processEvents(QEventLoop::AllEvents, 50);
            const QString trigger =
                qEnvironmentVariable("SEVENZIP_GUI_MENU_TRIGGER");
            if (!trigger.isEmpty()) {
                // Search submenus too ("CRC SHA > SHA-256").
                const auto findAction = [&trigger](QMenu *menu,
                                                   auto &&self) -> QAction * {
                    for (QAction *action : menu->actions()) {
                        if (action->text().contains(trigger,
                                                    Qt::CaseInsensitive))
                            return action;
                        if (action->menu()) {
                            if (QAction *found =
                                    self(action->menu(), self))
                                return found;
                        }
                    }
                    return nullptr;
                };
                if (QAction *action = findAction(&menu, findAction)) {
                    fprintf(stderr, "context menu trigger: %s\n",
                            qPrintable(action->text()));
                    menu.close();
                    action->trigger();
                    return;
                }
                fprintf(stderr, "context menu trigger not found: %s\n",
                        qPrintable(trigger));
            }
            const bool saved = menu.grab().save(out);
            fprintf(stderr, "context menu screenshot: %s -> %s\n",
                    saved ? "saved" : "FAILED", qPrintable(out));
            menu.close();
            return;
        }
        menu.exec(globalPos);
    };

    if (current.isDotDot && !hasSelection) {
        // ---- ".." entry --------------------------------------------------
        menu.addAction(tr("Up"), this, [panel]() { panel->goUp(); });
        menu.addAction(m_refreshAction);
        runMenu();
        return;
    }

    if (!hasSelection) {
        // ---- empty area -------------------------------------------------
        if (archiveMode) {
            menu.addAction(m_selectAllAction);
            menu.addAction(m_deselectAction);
            menu.addAction(m_invertAction);
            addSeparator();
            menu.addAction(tr("Extract..."), this,
                           &MainWindow::extractSelectionWithDialog);
            menu.addAction(tr("Extract Here"), this,
                           &MainWindow::extractSelectionHere);
            menu.addAction(m_testAction);
            addSeparator();
            menu.addAction(tr("Add Files..."), this,
                           &MainWindow::addFilesToArchive);
            menu.addAction(m_newFolderAction);
            addSeparator();
            menu.addAction(tr("Open Outside"), this, &MainWindow::openOutside);
        } else {
            menu.addAction(m_newFolderAction);
            menu.addAction(m_refreshAction);
            menu.addSeparator();
            menu.addAction(m_selectAllAction);
            menu.addAction(m_deselectAction);
            menu.addAction(m_invertAction);
            addSeparator();
            menu.addAction(tr("Open in File Manager"), this, [panel]() {
                QDesktopServices::openUrl(
                    QUrl::fromLocalFile(panel->currentPath()));
            });
        }
        runMenu();
        return;
    }

    // ---- open / view ---------------------------------------------------
    if (single) {
        const FileRow &row = rows.first();
        if (archiveMode) {
            if (row.isDir) {
                menu.addAction(tr("Open"), this, [panel, row]() {
                    panel->enterArchiveDir(row.fullPath);
                });
            } else {
                menu.addAction(m_viewAction);
            }
        } else if (row.isDir) {
            menu.addAction(tr("Open"), this, [panel, row]() {
                panel->navigateTo(row.fullPath);
            });
        } else if (isArchiveFile(row.fullPath)) {
            menu.addAction(tr("Open Archive"), this, [panel, row]() {
                panel->openArchive(row.fullPath);
            });
        } else {
            menu.addAction(m_viewAction);
            menu.addAction(m_editAction);
        }
    }

    // ---- extract -------------------------------------------------------
    if (archiveMode || selectionHasArchive) {
        addSeparator();
        menu.addAction(tr("Extract..."), this,
                       &MainWindow::extractSelectionWithDialog);
        menu.addAction(tr("Extract Here"), this,
                       &MainWindow::extractSelectionHere);
        if (single) {
            const QString archivePath =
                archiveMode ? panel->archiveFilePath() : rows.first().fullPath;
            menu.addAction(
                tr("Extract to \"%1\"")
                    .arg(QFileInfo(archivePath).completeBaseName()),
                this, &MainWindow::extractSelectionToFolder);
        } else {
            menu.addAction(tr("Extract Each to Folder"), this,
                           &MainWindow::extractSelectionToFolder);
        }
        menu.addAction(tr("Extract to Other Panel"), this,
                       &MainWindow::extractSelectionToOtherPanel);
        const bool multiArchives = !archiveMode && archiveCount > 1;
        menu.addAction(multiArchives ? tr("Test Archives")
                                     : tr("Test Archive"),
                       this, &MainWindow::testSelectedArchives);
    }

    // ---- compress ------------------------------------------------------
    if (!archiveMode) {
        addSeparator();
        menu.addAction(m_addAction);
        const QString quickName = QFileInfo(defaultArchiveName(
            rows, panel->currentPath(),
            AppSettings::defaultArchiveFormat())).fileName();
        menu.addAction(tr("Add to \"%1\"").arg(quickName), this,
                       &MainWindow::addToArchiveQuick);
    }

    // ---- file operations -----------------------------------------------
    if (!archiveMode) {
        addSeparator();
        menu.addAction(tr("Copy..."), this, [this]() { copySelected(false); });
        menu.addAction(m_moveAction);
        menu.addAction(m_deleteAction);
        if (single)
            menu.addAction(m_renameAction);
        addSeparator();
        menu.addAction(m_newFolderAction);
        menu.addAction(m_createFileAction);
        if (single && !current.isDir)
            menu.addAction(m_linkAction);
    } else {
        addSeparator();
        menu.addAction(tr("Add Files..."), this,
                       &MainWindow::addFilesToArchive);
        menu.addAction(m_newFolderAction);
        if (single)
            menu.addAction(m_renameAction);
        menu.addAction(m_deleteAction);
        if (hasSelection && SevenZ::isModifiable(panel->archiveFilePath())) {
            addSeparator();
            menu.addAction(m_copyToAction);
            menu.addAction(m_moveToAction);
        }
    }

    // ---- properties / checksums ----------------------------------------
    addSeparator();
    menu.addAction(m_propertiesAction);
    if (onlyFiles) {
        // Windows 7-Zip's "CRC SHA >" submenu (works in archives too).
        // The extra hash methods depend on the engine version: XXH64 came
        // with 24.01, SHA-384 / SHA-512 / SHA3-256 / MD5 with 24.09.  Older
        // engines answer "E_NOTIMPL", so the entries are shown on demand.
        QMenu *crcMenu = menu.addMenu(tr("CRC SHA"));
        const auto hash = [this](const char *label, const char *id) {
            computeChecksums(QString::fromLatin1(id),
                             QString::fromLatin1(label));
        };
        for (const auto &entry : {
                 qMakePair(QStringLiteral("CRC32"), QStringLiteral("CRC32")),
                 qMakePair(QStringLiteral("CRC64"), QStringLiteral("CRC64")),
                 qMakePair(QStringLiteral("SHA-1"), QStringLiteral("SHA1")),
                 qMakePair(QStringLiteral("SHA-256"),
                           QStringLiteral("SHA256")),
                 qMakePair(QStringLiteral("BLAKE2sp"),
                           QStringLiteral("BLAKE2sp"))})
            crcMenu->addAction(entry.first, this,
                               [hash, entry]() {
                                   hash(entry.first.toLatin1().constData(),
                                        entry.second.toLatin1().constData());
                               });

        const QStringList version = SevenZ::version().split(QLatin1Char('.'));
        const int major = version.value(0).toInt();
        const int minor = version.value(1).toInt();
        const auto atLeast = [major, minor](int wantMajor, int wantMinor) {
            return major > wantMajor
                   || (major == wantMajor && minor >= wantMinor);
        };
        if (atLeast(24, 1))
            crcMenu->addAction(QStringLiteral("XXH64"), this,
                               [hash]() { hash("XXH64", "XXH64"); });
        crcMenu->addSeparator();
        crcMenu->addAction(m_createChecksumAction);
        crcMenu->addAction(m_testChecksumAction);
        if (atLeast(24, 9)) {
            for (const auto &entry : {
                     qMakePair(QStringLiteral("SHA-384"),
                               QStringLiteral("SHA384")),
                     qMakePair(QStringLiteral("SHA-512"),
                               QStringLiteral("SHA512")),
                     qMakePair(QStringLiteral("SHA3-256"),
                               QStringLiteral("SHA3-256")),
                     qMakePair(QStringLiteral("MD5"), QStringLiteral("MD5"))})
                crcMenu->addAction(entry.first, this,
                                   [hash, entry]() {
                                       hash(entry.first.toLatin1().constData(),
                                            entry.second.toLatin1().constData());
                                   });
        }
    }
    addSeparator();
    menu.addAction(tr("Copy Path"), this, &MainWindow::copyPathToClipboard);

    runMenu();
}

// Windows 7-Zip: "File > Diff" runs the external comparison tool that is
// configured in Options > Editor.
void MainWindow::diffFiles()
{
    FilePanel *panel = activePanel();
    const QString program = AppSettings::diffProgram();
    if (program.isEmpty()) {
        QMessageBox::information(
            this, tr("7zipShell"),
            tr("Set the diff program in Tools > Options > Editor first."));
        return;
    }

    QStringList paths;
    for (const FileRow &row : panel->selectedFileRows())
        if (!row.isDir)
            paths.append(row.fullPath);
    if (paths.size() != 2) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Select exactly two files to compare."));
        return;
    }

    if (!QProcess::startDetached(program, paths)) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot start %1.").arg(program));
        return;
    }
    statusBar()->showMessage(tr("Started %1").arg(program), 6000);
}

// Windows 7-Zip: "CRC SHA > SHA-256 -> file.sha256" writes a checksum file
// next to the selected files ("7z a -thash"), and "Test Archive : Checksum"
// verifies one ("7z t -thash").
void MainWindow::createChecksumFile()
{
    FilePanel *panel = activePanel();
    if (!ensureEngineAvailable())
        return;
    const QStringList paths = selectedPathsForPanel(panel);
    if (paths.isEmpty())
        return;

    bool ok = false;
    const QString method = QInputDialog::getItem(
        this, tr("Create checksum file"), tr("Hash method:"),
        {QStringLiteral("SHA-256"), QStringLiteral("SHA-1"),
         QStringLiteral("SHA-512"), QStringLiteral("CRC32"),
         QStringLiteral("MD5"), QStringLiteral("BLAKE2sp")},
        0, false, &ok);
    if (!ok)
        return;

    static const QHash<QString, QString> extensions{
        {QStringLiteral("SHA-256"), QStringLiteral("sha256")},
        {QStringLiteral("SHA-1"), QStringLiteral("sha1")},
        {QStringLiteral("SHA-512"), QStringLiteral("sha512")},
        {QStringLiteral("CRC32"), QStringLiteral("crc32")},
        {QStringLiteral("MD5"), QStringLiteral("md5")},
        {QStringLiteral("BLAKE2sp"), QStringLiteral("blake2sp")},
    };
    const QString suffix = extensions.value(method, QStringLiteral("sha256"));

    // The checksum file goes next to the files, and the names inside are
    // relative to that folder - so 7-Zip runs with that folder as the
    // working directory.
    const QDir folder = paths.size() == 1 ? QFileInfo(paths.first()).dir()
                                         : QDir(panel->currentPath());
    const QString base = paths.size() == 1
                             ? QFileInfo(paths.first()).completeBaseName()
                             : QFileInfo(panel->currentPath()).fileName();
    const QString output =
        folder.filePath(base + QLatin1Char('.') + suffix);

    // -thash writes a checksum file; the hash method follows the file
    // extension (.sha256, .sha1, .md5, ...).
    QProcess proc;
    QStringList args{QStringLiteral("a"), QStringLiteral("-thash"),
                     QStringLiteral("-y")};
    args << QStringLiteral("--") << output;
    for (const QString &path : paths)
        args << QFileInfo(path).fileName();
    proc.setWorkingDirectory(folder.absolutePath());
    proc.start(SevenZ::executable(), args);
    QApplication::setOverrideCursor(Qt::WaitCursor);
    const bool finished = proc.waitForFinished(-1);
    QApplication::restoreOverrideCursor();

    if (!finished || proc.exitCode() != 0) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Cannot create the checksum file:\n%1")
                                 .arg(QString::fromLocal8Bit(
                                     proc.readAllStandardOutput())));
        return;
    }
    statusBar()->showMessage(tr("Created %1").arg(output), 8000);
    panel->refresh();
}

void MainWindow::testChecksumFile()
{
    FilePanel *panel = activePanel();
    if (!ensureEngineAvailable())
        return;

    QString target;
    for (const FileRow &row : panel->selectedFileRows()) {
        const QString lower = row.name.toLower();
        if (lower.endsWith(QLatin1String(".sha256"))
            || lower.endsWith(QLatin1String(".sha1"))
            || lower.endsWith(QLatin1String(".sha512"))
            || lower.endsWith(QLatin1String(".md5"))
            || lower.endsWith(QLatin1String(".crc32"))
            || lower.endsWith(QLatin1String(".blake2sp"))) {
            target = row.fullPath;
            break;
        }
    }
    if (target.isEmpty()) {
        QMessageBox::information(
            this, tr("7zipShell"),
            tr("Select a checksum file (.sha256, .sha1, .md5, ...) first."));
        return;
    }

    QProcess proc;
    proc.setWorkingDirectory(QFileInfo(target).absolutePath());
    proc.start(SevenZ::executable(),
               {QStringLiteral("t"), QStringLiteral("-thash"),
                QStringLiteral("-y"), QStringLiteral("--"), target});
    QApplication::setOverrideCursor(Qt::WaitCursor);
    const bool finished = proc.waitForFinished(-1);
    QApplication::restoreOverrideCursor();

    const QString output =
        QString::fromLocal8Bit(proc.readAllStandardOutput());
    QMessageBox::information(
        this, tr("Test checksum file"),
        finished && proc.exitCode() == 0
            ? tr("The checksum file is correct.\n\n%1").arg(output)
            : tr("Checksum mismatch.\n\n%1").arg(output));
    if (finished && proc.exitCode() == 0)
        statusBar()->showMessage(tr("Checksum file is OK."), 6000);
}

// Windows 7-Zip: Ctrl+C copies the *name* of the selected item (Ctrl+Shift+C
// style paths are on the "Copy Path" menu entry).
void MainWindow::copyNamesToClipboard()
{
    FilePanel *panel = activePanel();
    QStringList names;
    for (const FileRow &row : panel->selectedFileRows())
        names.append(row.name);
    if (names.isEmpty()) {
        const FileRow current = panel->currentFileRow();
        if (!current.name.isEmpty())
            names.append(current.name);
    }
    if (names.isEmpty())
        return;
    QApplication::clipboard()->setText(names.join(QLatin1Char('\n')));
    statusBar()->showMessage(tr("Copied %1 name(s).").arg(names.size()), 5000);
}

void MainWindow::copyPathToClipboard()
{
    FilePanel *panel = activePanel();
    const QList<FileRow> rows = panel->selectedFileRows();
    QStringList paths;
    for (const FileRow &row : rows)
        paths.append(row.fullPath);
    if (paths.isEmpty()) {
        const FileRow current = panel->currentFileRow();
        if (!current.fullPath.isEmpty())
            paths.append(current.fullPath);
        else
            paths.append(panel->currentPath());
    }
    QApplication::clipboard()->setText(paths.join(QLatin1Char('\n')));
}

// ---------------------------------------------------------------------------
// Copy / move
// ---------------------------------------------------------------------------

void MainWindow::copySelected(bool move)
{
    FilePanel *panel = activePanel();
    if (panel->isArchiveMode()) {
        QMessageBox::information(this, tr("7zipShell"),
                                 tr("Use Extract to unpack files from the archive."));
        return;
    }

    const QList<FileRow> rows = panel->selectedFileRows();
    if (rows.isEmpty())
        return;

    QString destination = inactivePanel()->currentPath();
    if (inactivePanel()->isArchiveMode() || destination.isEmpty()
        || destination == panel->currentPath()) {
        destination = QFileDialog::getExistingDirectory(
            this, move ? tr("Move to") : tr("Copy to"), destination);
        if (destination.isEmpty())
            return;
    }

    QStringList failures;
    for (const FileRow &row : rows) {
        const QString target =
            QDir(destination).filePath(row.name);
        QString error;
        if (!copyRecursively(row.fullPath, target, &error)) {
            failures.append(error);
            continue;
        }
        if (move) {
            if (row.isDir) {
                if (!QDir(row.fullPath).removeRecursively())
                    failures.append(tr("Cannot remove %1").arg(row.fullPath));
            } else if (!QFile::remove(row.fullPath)) {
                failures.append(tr("Cannot remove %1").arg(row.fullPath));
            }
        }
    }

    if (!failures.isEmpty()) {
        QMessageBox::warning(this, tr("7zipShell"),
                             tr("Some items could not be processed:\n%1")
                                 .arg(failures.join(QLatin1Char('\n'))));
    }
    refreshPanels();
}
