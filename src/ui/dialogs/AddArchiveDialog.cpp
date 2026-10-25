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
    m_updateModeCombo->addItem(tr("Add only new files"), QStringLiteral("u"));
    m_updateModeCombo->addItem(tr("Update existing files only"), QStringLiteral("r"));
    form->addRow(tr("Update mode:"), m_updateModeCombo);

    // Excludes -------------------------------------------------------------
    m_excludesEdit = new QLineEdit(this);
    m_excludesEdit->setPlaceholderText(tr("e.g. *.tmp  (separate with new lines)"));
    form->addRow(tr("Exclude files:"), m_excludesEdit);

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
    const bool isTar = format == QLatin1String("tar");
    const bool isSingleFile =
        format == QLatin1String("gzip") || format == QLatin1String("bzip2")
        || format == QLatin1String("xz");

    m_solidCheck->setEnabled(is7z);
    m_encryptNamesCheck->setEnabled(is7z);
    m_dictionaryCombo->setEnabled(!isTar && !isSingleFile);
    m_volumeCombo->setEnabled(format == QLatin1String("7z")
                              || format == QLatin1String("zip"));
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
    request.dictionarySize = m_dictionaryCombo->currentText().trimmed();
    request.threads = m_threadsSpin->value();
    request.solid = m_solidCheck->isChecked();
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

    return request;
}
