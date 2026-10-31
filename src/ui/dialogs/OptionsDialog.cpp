#include "ui/dialogs/OptionsDialog.h"
#include "app/AppSettings.h"
#include "engine/SevenZ.h"

#include <QCheckBox>
#include <QComboBox>
#include <QDialogButtonBox>
#include <QFileDialog>
#include <QFormLayout>
#include <QGroupBox>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QTabWidget>
#include <QVBoxLayout>

OptionsDialog::OptionsDialog(QWidget *parent)
    : QDialog(parent)
{
    setWindowTitle(tr("Options"));
    setMinimumWidth(520);

    auto *layout = new QVBoxLayout(this);
    auto *tabs = new QTabWidget(this);

    // ---- General ---------------------------------------------------------
    auto *general = new QWidget(tabs);
    auto *generalLayout = new QVBoxLayout(general);

    auto *viewGroup = new QGroupBox(tr("View"), general);
    auto *viewForm = new QFormLayout(viewGroup);
    m_languageCombo = new QComboBox(viewGroup);
    m_languageCombo->addItem(QStringLiteral("English"), QStringLiteral("en"));
    m_languageCombo->addItem(QStringLiteral("中文 (简体)"), QStringLiteral("zh_CN"));
    const int langIndex = m_languageCombo->findData(AppSettings::language());
    m_languageCombo->setCurrentIndex(langIndex < 0 ? 0 : langIndex);
    viewForm->addRow(tr("Language:"), m_languageCombo);

    m_themeCombo = new QComboBox(viewGroup);
    m_themeCombo->addItem(tr("Follow the system"), QStringLiteral("system"));
    m_themeCombo->addItem(tr("Light"), QStringLiteral("light"));
    m_themeCombo->addItem(tr("Dark"), QStringLiteral("dark"));
    const int themeIndex = m_themeCombo->findData(AppSettings::theme());
    m_themeCombo->setCurrentIndex(themeIndex < 0 ? 0 : themeIndex);
    viewForm->addRow(tr("Theme:"), m_themeCombo);

    m_showHiddenCheck = new QCheckBox(tr("Show hidden files"), viewGroup);
    m_showHiddenCheck->setChecked(AppSettings::showHidden());
    viewForm->addRow(QString(), m_showHiddenCheck);

    m_showGridCheck = new QCheckBox(tr("Show table grid"), viewGroup);
    m_showGridCheck->setChecked(AppSettings::showGrid());
    viewForm->addRow(QString(), m_showGridCheck);

    m_alternateRowsCheck = new QCheckBox(tr("Alternate row colors"), viewGroup);
    m_alternateRowsCheck->setChecked(AppSettings::alternateRowColors());
    viewForm->addRow(QString(), m_alternateRowsCheck);
    generalLayout->addWidget(viewGroup);

    auto *confirmGroup = new QGroupBox(tr("Confirmations"), general);
    auto *confirmForm = new QFormLayout(confirmGroup);
    m_confirmDeleteCheck = new QCheckBox(tr("Confirm file deletion"), confirmGroup);
    m_confirmDeleteCheck->setChecked(AppSettings::confirmDelete());
    confirmForm->addRow(QString(), m_confirmDeleteCheck);
    m_confirmExitCheck = new QCheckBox(tr("Confirm on exit"), confirmGroup);
    m_confirmExitCheck->setChecked(AppSettings::confirmExit());
    confirmForm->addRow(QString(), m_confirmExitCheck);
    m_showDotDotCheck = new QCheckBox(tr("Show .. item"), confirmGroup);
    m_showDotDotCheck->setChecked(AppSettings::showDotDot());
    confirmForm->addRow(QString(), m_showDotDotCheck);

    m_realIconsCheck = new QCheckBox(tr("Show real file icons"), confirmGroup);
    m_realIconsCheck->setChecked(AppSettings::showRealIcons());
    confirmForm->addRow(QString(), m_realIconsCheck);

    m_fullRowCheck = new QCheckBox(tr("Full row select"), confirmGroup);
    m_fullRowCheck->setChecked(AppSettings::fullRowSelect());
    confirmForm->addRow(QString(), m_fullRowCheck);

    m_singleClickCheck = new QCheckBox(tr("Single-click to open an item"),
                                       confirmGroup);
    m_singleClickCheck->setChecked(AppSettings::singleClickOpen());
    confirmForm->addRow(QString(), m_singleClickCheck);
    generalLayout->addWidget(confirmGroup);
    generalLayout->addStretch(1);
    tabs->addTab(general, tr("General"));

    // ---- Folders ---------------------------------------------------------
    auto *folders = new QWidget(tabs);
    auto *foldersLayout = new QVBoxLayout(folders);
    auto *workGroup = new QGroupBox(tr("Working folder"), folders);
    auto *workForm = new QFormLayout(workGroup);
    workForm->addRow(QString(), new QLabel(
        tr("7-Zip uses this folder for the temporary files of an update "
           "operation."), workGroup));

    m_workFolderModeCombo = new QComboBox(workGroup);
    m_workFolderModeCombo->addItem(tr("System temp folder"),
                                   QStringLiteral("temp"));
    m_workFolderModeCombo->addItem(tr("Current folder"),
                                   QStringLiteral("current"));
    m_workFolderModeCombo->addItem(tr("Specified folder"),
                                   QStringLiteral("specified"));
    const QString workMode = AppSettings::workingFolderMode();
    const int workIndex = m_workFolderModeCombo->findData(workMode);
    m_workFolderModeCombo->setCurrentIndex(workIndex < 0 ? 0 : workIndex);
    workForm->addRow(tr("Use:"), m_workFolderModeCombo);

    auto *workRow = new QHBoxLayout;
    m_workFolderEdit = new QLineEdit(AppSettings::workingFolder(), workGroup);
    m_workFolderEdit->setPlaceholderText(tr("Empty = system temp folder"));
    workRow->addWidget(m_workFolderEdit, 1);
    auto *workBrowse = new QPushButton(tr("Browse..."), workGroup);
    connect(workBrowse, &QPushButton::clicked, this, [this]() {
        const QString path = QFileDialog::getExistingDirectory(
            this, tr("Working folder"), m_workFolderEdit->text());
        if (!path.isEmpty())
            m_workFolderEdit->setText(path);
    });
    workRow->addWidget(workBrowse);
    workForm->addRow(tr("Folder:"), workRow);

    foldersLayout->addWidget(workGroup);
    foldersLayout->addStretch(1);
    tabs->addTab(folders, tr("Folders"));

    // ---- Engine ----------------------------------------------------------
    auto *engine = new QWidget(tabs);
    auto *engineLayout = new QVBoxLayout(engine);
    auto *engineGroup = new QGroupBox(tr("7-Zip engine"), engine);
    auto *engineForm = new QFormLayout(engineGroup);

    auto *pathRow = new QHBoxLayout;
    m_sevenZEdit = new QLineEdit(engineGroup);
    m_sevenZEdit->setText(AppSettings::sevenZPath());
    m_sevenZEdit->setPlaceholderText(tr("Empty = auto detect (7zz / 7z / 7za)"));
    pathRow->addWidget(m_sevenZEdit, 1);
    auto *browseButton = new QPushButton(tr("Browse..."), engineGroup);
    connect(browseButton, &QPushButton::clicked, this,
            &OptionsDialog::browseSevenZ);
    pathRow->addWidget(browseButton);
    engineForm->addRow(tr("Executable:"), pathRow);

    auto *versionLabel =
        new QLabel(tr("Detected version: %1")
                       .arg(SevenZ::version().isEmpty() ? tr("not found")
                                                        : SevenZ::version()),
                   engineGroup);
    engineForm->addRow(QString(), versionLabel);
    engineLayout->addWidget(engineGroup);
    engineLayout->addStretch(1);
    tabs->addTab(engine, tr("Engine"));

    // ---- Editor ----------------------------------------------------------
    auto *editor = new QWidget(tabs);
    auto *editorLayout = new QVBoxLayout(editor);
    auto *editorGroup = new QGroupBox(tr("External programs"), editor);
    auto *editorForm = new QFormLayout(editorGroup);

    m_editorEdit = new QLineEdit(AppSettings::editorProgram(), editorGroup);
    m_editorEdit->setPlaceholderText(tr("Empty = system default editor"));
    editorForm->addRow(tr("Editor (F4):"), m_editorEdit);

    m_diffEdit = new QLineEdit(AppSettings::diffProgram(), editorGroup);
    m_diffEdit->setPlaceholderText(tr("Empty = no diff command"));
    editorForm->addRow(tr("Diff program:"), m_diffEdit);

    editorLayout->addWidget(editorGroup);
    editorLayout->addStretch(1);
    tabs->addTab(editor, tr("Editor"));

    // ---- Archives --------------------------------------------------------
    auto *archives = new QWidget(tabs);
    auto *archivesLayout = new QVBoxLayout(archives);
    auto *archiveGroup = new QGroupBox(tr("Defaults"), archives);
    auto *archiveForm = new QFormLayout(archiveGroup);

    m_formatCombo = new QComboBox(archiveGroup);
    for (const SevenZ::FormatInfo &format : SevenZ::supportedWriteFormats())
        m_formatCombo->addItem(format.label, format.id);
    const int formatIndex =
        m_formatCombo->findData(AppSettings::defaultArchiveFormat());
    m_formatCombo->setCurrentIndex(formatIndex < 0 ? 0 : formatIndex);
    archiveForm->addRow(tr("Archive format:"), m_formatCombo);

    m_levelCombo = new QComboBox(archiveGroup);
    const struct {
        const char *label;
        int level;
    } levels[] = {
        {QT_TR_NOOP("Store"), 0},   {QT_TR_NOOP("Fastest"), 1},
        {QT_TR_NOOP("Fast"), 3},    {QT_TR_NOOP("Normal"), 5},
        {QT_TR_NOOP("Maximum"), 7}, {QT_TR_NOOP("Ultra"), 9},
    };
    int currentLevel = 3;
    for (int i = 0; i < 6; ++i) {
        m_levelCombo->addItem(tr(levels[i].label), levels[i].level);
        if (levels[i].level == AppSettings::defaultCompressionLevel())
            currentLevel = i;
    }
    m_levelCombo->setCurrentIndex(currentLevel);
    archiveForm->addRow(tr("Compression level:"), m_levelCombo);

    auto *extractRow = new QHBoxLayout;
    m_extractDirEdit = new QLineEdit(AppSettings::defaultExtractDir(), archiveGroup);
    extractRow->addWidget(m_extractDirEdit, 1);
    auto *extractBrowse = new QPushButton(tr("Browse..."), archiveGroup);
    connect(extractBrowse, &QPushButton::clicked, this, [this]() {
        const QString dir = QFileDialog::getExistingDirectory(
            this, tr("Default extraction folder"), m_extractDirEdit->text());
        if (!dir.isEmpty())
            m_extractDirEdit->setText(dir);
    });
    extractRow->addWidget(extractBrowse);
    archiveForm->addRow(tr("Extract to:"), extractRow);

    archivesLayout->addWidget(archiveGroup);
    archivesLayout->addStretch(1);
    tabs->addTab(archives, tr("Archives"));

    layout->addWidget(tabs);

    auto *buttons = new QDialogButtonBox(
        QDialogButtonBox::Ok | QDialogButtonBox::Cancel, this);
    buttons->button(QDialogButtonBox::Ok)->setText(tr("OK"));
    buttons->button(QDialogButtonBox::Cancel)->setText(tr("Cancel"));
    connect(buttons, &QDialogButtonBox::accepted, this, &OptionsDialog::apply);
    connect(buttons, &QDialogButtonBox::rejected, this, &QDialog::reject);
    layout->addWidget(buttons);
}

void OptionsDialog::browseSevenZ()
{
    const QString path = QFileDialog::getOpenFileName(
        this, tr("Select the 7-Zip executable"), QStringLiteral("/usr/bin"));
    if (!path.isEmpty())
        m_sevenZEdit->setText(path);
}

void OptionsDialog::apply()
{
    AppSettings::setLanguage(m_languageCombo->currentData().toString());
    AppSettings::setTheme(m_themeCombo->currentData().toString());
    AppSettings::setShowHidden(m_showHiddenCheck->isChecked());
    AppSettings::setShowDotDot(m_showDotDotCheck->isChecked());
    AppSettings::setShowRealIcons(m_realIconsCheck->isChecked());
    AppSettings::setFullRowSelect(m_fullRowCheck->isChecked());
    AppSettings::setSingleClickOpen(m_singleClickCheck->isChecked());
    AppSettings::setWorkingFolderMode(
        m_workFolderModeCombo->currentData().toString());
    AppSettings::setWorkingFolder(m_workFolderEdit->text().trimmed());
    AppSettings::setShowGrid(m_showGridCheck->isChecked());
    AppSettings::setAlternateRowColors(m_alternateRowsCheck->isChecked());
    AppSettings::setConfirmDelete(m_confirmDeleteCheck->isChecked());
    AppSettings::setConfirmExit(m_confirmExitCheck->isChecked());
    AppSettings::setSevenZPath(m_sevenZEdit->text().trimmed());
    AppSettings::setEditorProgram(m_editorEdit->text().trimmed());
    AppSettings::setDiffProgram(m_diffEdit->text().trimmed());
    AppSettings::setDefaultArchiveFormat(m_formatCombo->currentData().toString());
    AppSettings::setDefaultCompressionLevel(m_levelCombo->currentData().toInt());
    AppSettings::setDefaultExtractDir(m_extractDirEdit->text().trimmed());
    SevenZ::invalidate();
    accept();
}
