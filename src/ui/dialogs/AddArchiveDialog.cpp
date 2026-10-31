#include "ui/dialogs/AddArchiveDialog.h"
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
#include <QSignalBlocker>
#include <QSpinBox>
#include <QVBoxLayout>

AddArchiveDialog::AddArchiveDialog(const QString &defaultArchivePath,
                                   const QStringList &itemsToAdd,
                                   QWidget *parent)
    : QDialog(parent)
    , m_items(itemsToAdd)
{
    setWindowTitle(tr("Add to Archive"));
    setMinimumWidth(520);

    auto *layout = new QVBoxLayout(this);
    auto *form = new QFormLayout;

    // Archive name ---------------------------------------------------------
    auto *archiveRow = new QHBoxLayout;
    m_archiveEdit = new QLineEdit(defaultArchivePath, this);
    archiveRow->addWidget(m_archiveEdit, 1);
    auto *browseButton = new QPushButton(tr("Browse..."), this);
    connect(browseButton, &QPushButton::clicked, this,
            &AddArchiveDialog::browseArchivePath);
    archiveRow->addWidget(browseButton);
    form->addRow(tr("Archive:"), archiveRow);

    // Format ---------------------------------------------------------------
    m_formatCombo = new QComboBox(this);
    for (const SevenZ::FormatInfo &format : SevenZ::supportedWriteFormats()) {
        m_formatCombo->addItem(
            QStringLiteral("%1 (*.%2)").arg(format.label, format.id), format.id);
    }
    const int formatIndex =
        m_formatCombo->findData(AppSettings::defaultArchiveFormat());
    m_formatCombo->setCurrentIndex(formatIndex < 0 ? 0 : formatIndex);
    connect(m_formatCombo, &QComboBox::currentIndexChanged, this,
            [this](int) { updateAvailability(); });
    form->addRow(tr("Archive format:"), m_formatCombo);

    // Compression level ----------------------------------------------------
    m_levelCombo = new QComboBox(this);
    const struct {
        const char *label;
        int level;
    } levels[] = {
        {QT_TR_NOOP("Store"), 0},
        {QT_TR_NOOP("Fastest"), 1},
        {QT_TR_NOOP("Fast"), 3},
        {QT_TR_NOOP("Normal"), 5},
        {QT_TR_NOOP("Maximum"), 7},
        {QT_TR_NOOP("Ultra"), 9},
    };
    int currentLevelIndex = 3;
    for (int i = 0; i < 6; ++i) {
        m_levelCombo->addItem(tr(levels[i].label), levels[i].level);
        if (levels[i].level == AppSettings::defaultCompressionLevel())
            currentLevelIndex = i;
    }
    m_levelCombo->setCurrentIndex(currentLevelIndex);
    form->addRow(tr("Compression level:"), m_levelCombo);

    // Compression method ---------------------------------------------------
    m_methodCombo = new QComboBox(this);
    connect(m_methodCombo, &QComboBox::currentIndexChanged, this,
            [this](int) { updateAvailability(); });
    form->addRow(tr("Method:"), m_methodCombo);

    // Dictionary size ------------------------------------------------------
    m_dictionaryCombo = new QComboBox(this);
    m_dictionaryCombo->setEditable(true);
    for (const QString &size : {QStringLiteral("64k"), QStringLiteral("1m"),
                                QStringLiteral("4m"), QStringLiteral("16m"),
                                QStringLiteral("32m"), QStringLiteral("64m"),
                                QStringLiteral("128m"), QStringLiteral("256m")})
        m_dictionaryCombo->addItem(size);
    m_dictionaryCombo->setCurrentText(QStringLiteral("16m"));
    m_dictionaryCombo->setToolTip(
        tr("Larger dictionaries improve the ratio but need more memory."));
    form->addRow(tr("Dictionary size:"), m_dictionaryCombo);

    // Word size (PPMd only) ------------------------------------------------
    m_wordSizeEdit = new QLineEdit(this);
    m_wordSizeEdit->setPlaceholderText(QStringLiteral("32"));
    m_wordSizeEdit->setToolTip(
        tr("PPMd word size (order), 2 to 32.  Larger values usually compress "
           "better."));
    form->addRow(tr("Word size:"), m_wordSizeEdit);

    // Threads --------------------------------------------------------------
    m_threadsSpin = new QSpinBox(this);
    m_threadsSpin->setRange(0, 256);
    m_threadsSpin->setSpecialValueText(tr("Auto"));
    m_threadsSpin->setValue(0);
    form->addRow(tr("Threads:"), m_threadsSpin);

    // Solid archive --------------------------------------------------------
    m_solidCheck = new QCheckBox(tr("Create solid archive"), this);
    m_solidCheck->setChecked(true);
    form->addRow(QString(), m_solidCheck);

    // Split volumes --------------------------------------------------------
    m_volumeCombo = new QComboBox(this);
    m_volumeCombo->setEditable(true);
    m_volumeCombo->addItem(tr("No split"));
    for (const QString &volume : {QStringLiteral("10m"), QStringLiteral("100m"),
                                  QStringLiteral("650m"), QStringLiteral("1g"),
                                  QStringLiteral("4480m")})
        m_volumeCombo->addItem(volume);
    m_volumeCombo->setToolTip(
        tr("Split the archive into volumes of this size, e.g. 100m."));
    form->addRow(tr("Split to volumes:"), m_volumeCombo);

    // Update mode ----------------------------------------------------------
    m_updateModeCombo = new QComboBox(this);
    m_updateModeCombo->addItem(tr("Add and replace files"), QStringLiteral("a"));
    m_updateModeCombo->addItem(tr("Update and add files"), QStringLiteral("u"));
    m_updateModeCombo->addItem(tr("Freshen existing files"),
                               QStringLiteral("freshen"));
    m_updateModeCombo->addItem(tr("Synchronize files"),
                               QStringLiteral("sync"));
    form->addRow(tr("Update mode:"), m_updateModeCombo);

    // Excludes -------------------------------------------------------------
    m_excludesEdit = new QLineEdit(this);
    m_excludesEdit->setPlaceholderText(tr("e.g. *.tmp  (separate with new lines)"));
    form->addRow(tr("Exclude files:"), m_excludesEdit);

    m_deleteAfterCheck =
        new QCheckBox(tr("Delete files after compression"), this);
    form->addRow(QString(), m_deleteAfterCheck);

    // Path mode ----------------------------------------------------------
    m_pathModeCombo = new QComboBox(this);
    m_pathModeCombo->addItem(tr("Full paths"), QStringLiteral("full"));
    m_pathModeCombo->addItem(tr("Relative paths"), QStringLiteral("relative"));
    m_pathModeCombo->addItem(tr("No paths (only file names)"),
                             QStringLiteral("none"));
    m_pathModeCombo->addItem(tr("Absolute paths"), QStringLiteral("absolute"));
    m_pathModeCombo->setToolTip(
        tr("How the paths of the added files are stored in the archive."));
    form->addRow(tr("Path mode:"), m_pathModeCombo);

    // Memory limit -------------------------------------------------------
    m_memoryEdit = new QLineEdit(this);
    m_memoryEdit->setPlaceholderText(tr("no limit"));
    m_memoryEdit->setToolTip(
        tr("Limit the RAM used for compressing, e.g. 2g or 512m."));
    form->addRow(tr("Memory limit:"), m_memoryEdit);

    // Extra parameters ---------------------------------------------------
    m_parametersEdit = new QLineEdit(this);
    m_parametersEdit->setPlaceholderText(tr("e.g. -mf=BCJ2 -mmt=2"));
    m_parametersEdit->setToolTip(
        tr("Additional 7-Zip switches, passed to the engine as given."));
    form->addRow(tr("Parameters:"), m_parametersEdit);

    layout->addLayout(form);

    // Encryption -----------------------------------------------------------
    auto *cryptoGroup = new QGroupBox(tr("Encryption"), this);
    auto *cryptoLayout = new QFormLayout(cryptoGroup);
    m_passwordEdit = new QLineEdit(cryptoGroup);
    m_passwordEdit->setEchoMode(QLineEdit::Password);
    cryptoLayout->addRow(tr("Password:"), m_passwordEdit);
    m_encryptNamesCheck = new QCheckBox(tr("Encrypt file names"), cryptoGroup);
    cryptoLayout->addRow(QString(), m_encryptNamesCheck);
    layout->addWidget(cryptoGroup);

    // Buttons --------------------------------------------------------------
    auto *buttons = new QDialogButtonBox(
        QDialogButtonBox::Ok | QDialogButtonBox::Cancel, this);
    buttons->button(QDialogButtonBox::Ok)->setText(tr("OK"));
    buttons->button(QDialogButtonBox::Cancel)->setText(tr("Cancel"));
    connect(buttons, &QDialogButtonBox::accepted, this, &QDialog::accept);
    connect(buttons, &QDialogButtonBox::rejected, this, &QDialog::reject);
    layout->addWidget(buttons);

    updateAvailability();
}

void AddArchiveDialog::updateAvailability()
{
    const QString format = m_formatCombo->currentData().toString();
    const bool is7z = format == QLatin1String("7z");
    const bool isZip = format == QLatin1String("zip");

    // Compression methods offered by the selected format.  The first entry
    // is the format default, so it is not passed on the command line.
    const QString previous = m_methodCombo->currentData().toString();
    QStringList methods;
    if (is7z)
        methods = {QStringLiteral("LZMA2"), QStringLiteral("LZMA"),
                   QStringLiteral("PPMd"), QStringLiteral("BZip2"),
                   QStringLiteral("Deflate"), QStringLiteral("Copy")};
    else if (isZip)
        methods = {QStringLiteral("Deflate"), QStringLiteral("Deflate64"),
                   QStringLiteral("BZip2"), QStringLiteral("LZMA"),
                   QStringLiteral("PPMd"), QStringLiteral("Copy")};
    else if (format == QLatin1String("gzip"))
        methods = {QStringLiteral("Deflate")};
    else if (format == QLatin1String("bzip2"))
        methods = {QStringLiteral("BZip2")};
    else if (format == QLatin1String("xz"))
        methods = {QStringLiteral("LZMA2")};

    {
        const QSignalBlocker blocker(m_methodCombo);
        m_methodCombo->clear();
        for (const QString &method : methods)
            m_methodCombo->addItem(method, method);
        const int index = m_methodCombo->findData(previous);
        m_methodCombo->setCurrentIndex(index < 0 ? 0 : index);
    }
    m_methodCombo->setEnabled(!methods.isEmpty());

    // Only some methods take a dictionary; 7-Zip rejects "-md" for the
    // others, so the control is shown accordingly.  PPMd uses it as its
    // memory size and additionally takes a word size.
    const QString method = m_methodCombo->currentData().toString().toUpper();
    const bool ppmd = method == QLatin1String("PPMD");
    const bool hasDictionary = ppmd || method == QLatin1String("LZMA")
                               || method == QLatin1String("LZMA2")
                               || method == QLatin1String("BZIP2");
    m_wordSizeEdit->setEnabled(ppmd);
    m_dictionaryCombo->setEnabled(hasDictionary);

    m_solidCheck->setEnabled(is7z);
    m_encryptNamesCheck->setEnabled(is7z);
    m_volumeCombo->setEnabled(is7z || isZip);
    m_passwordEdit->setEnabled(format != QLatin1String("tar")
                               && format != QLatin1String("wim"));
}

void AddArchiveDialog::browseArchivePath()
{
    const QString filter = tr("Archives (*.7z *.zip *.tar *.gz *.bz2 *.xz *.wim);;All files (*)");
    const QString path = QFileDialog::getSaveFileName(
        this, tr("Archive name"), m_archiveEdit->text(), filter);
    if (!path.isEmpty())
        m_archiveEdit->setText(path);
}

QString AddArchiveDialog::archivePath() const
{
    return m_archiveEdit->text().trimmed();
}

ArchiveJob::Request AddArchiveDialog::request() const
{
    ArchiveJob::Request request;
    request.type = ArchiveJob::Type::Compress;
    request.archive = archivePath();
    request.items = m_items;
    request.format = m_formatCombo->currentData().toString();
    request.level = m_levelCombo->currentData().toInt();
    const QString method = m_methodCombo->currentData().toString();
    // The first combo entry is the format default; leave it implicit.
    request.method = m_methodCombo->currentIndex() > 0 ? method : QString();
    if (method == QLatin1String("PPMd")) {
        request.wordSize = m_wordSizeEdit->text().trimmed();
        bool numeric = false;
        const int order = request.wordSize.toInt(&numeric);
        if (numeric && (order < 2 || order > 32))
            request.wordSize.clear();      // invalid, fall back to the default
    }
    request.dictionarySize = m_dictionaryCombo->currentText().trimmed();
    request.threads = m_threadsSpin->value();
    request.solid = m_solidCheck->isChecked();
    request.updateMode = m_updateModeCombo->currentData().toString();
    request.deleteAfterCompress = m_deleteAfterCheck->isChecked();
    request.pathMode = m_pathModeCombo->currentData().toString();
    request.memoryLimit = m_memoryEdit->text().trimmed();
    request.extraParams = m_parametersEdit->text().trimmed();
    request.password = m_passwordEdit->text();
    request.encryptNames = request.format == QLatin1String("7z")
                           && m_encryptNamesCheck->isChecked();
    request.excludes = m_excludesEdit->text();

    const QString volume = m_volumeCombo->currentText().trimmed();
    if (m_volumeCombo->currentIndex() > 0 && !volume.isEmpty()
        && volume != tr("No split"))
        request.volumeSize = volume;
    else
        request.volumeSize.clear();

    if (request.encryptNames && request.format != QLatin1String("7z"))
        request.encryptNames = false;

    // "Store" means no compression at all: use the Copy method when the
    // format offers one, exactly like the Windows dialog does.
    if (request.level == 0
        && m_methodCombo->findData(QStringLiteral("Copy")) >= 0)
        request.method = QStringLiteral("Copy");

    return request;
}
