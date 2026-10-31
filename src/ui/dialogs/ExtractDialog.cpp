#include "ui/dialogs/ExtractDialog.h"
#include "app/AppSettings.h"

#include <QCheckBox>
#include <QComboBox>
#include <QDialogButtonBox>
#include <QFileDialog>
#include <QFileInfo>
#include <QFormLayout>
#include <QGroupBox>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QVBoxLayout>

ExtractDialog::ExtractDialog(const QString &archivePath,
                             const QString &defaultDestination,
                             const QStringList &selectedItems,
                             QWidget *parent)
    : QDialog(parent)
    , m_archivePath(archivePath)
    , m_selectedItems(selectedItems)
{
    setWindowTitle(tr("Extract"));
    setMinimumWidth(520);

    auto *layout = new QVBoxLayout(this);
    auto *form = new QFormLayout;

    // Destination ----------------------------------------------------------
    auto *destRow = new QHBoxLayout;
    m_destEdit = new QLineEdit(defaultDestination, this);
    m_destEdit->setToolTip(
        tr("A * in the path is replaced by the name of the archive."));
    destRow->addWidget(m_destEdit, 1);
    auto *browseButton = new QPushButton(tr("Browse..."), this);
    connect(browseButton, &QPushButton::clicked, this,
            &ExtractDialog::browseDestination);
    destRow->addWidget(browseButton);
    form->addRow(tr("Extract to:"), destRow);

    // Overwrite mode -------------------------------------------------------
    m_overwriteCombo = new QComboBox(this);
    m_overwriteCombo->addItem(tr("Overwrite existing files"), QStringLiteral("a"));
    m_overwriteCombo->addItem(tr("Skip existing files"), QStringLiteral("s"));
    m_overwriteCombo->addItem(tr("Auto rename extracting file"),
                              QStringLiteral("t"));
    m_overwriteCombo->addItem(tr("Auto rename existing file"),
                              QStringLiteral("u"));
    form->addRow(tr("Overwrite mode:"), m_overwriteCombo);

    // Path handling --------------------------------------------------------
    m_restorePathsCheck = new QCheckBox(tr("Restore full paths"), this);
    m_restorePathsCheck->setChecked(true);
    m_restorePathsCheck->setToolTip(
        tr("Uncheck to extract the selected files without their folders."));
    form->addRow(QString(), m_restorePathsCheck);

    m_eliminateRootCheck =
        new QCheckBox(tr("Eliminate duplication of root folder"), this);
    m_eliminateRootCheck->setToolTip(
        tr("If the archive has a single root folder with the same name as "
           "the output folder, extract its contents directly."));
    form->addRow(QString(), m_eliminateRootCheck);

    layout->addLayout(form);

    // Selection / filters --------------------------------------------------
    auto *filterGroup = new QGroupBox(tr("Files"), this);
    auto *filterLayout = new QFormLayout(filterGroup);
    m_includeMaskEdit = new QLineEdit(filterGroup);
    m_includeMaskEdit->setPlaceholderText(
        tr("e.g. *.txt  (empty = all selected items)"));
    filterLayout->addRow(tr("Include mask:"), m_includeMaskEdit);
    if (!m_selectedItems.isEmpty()) {
        auto *info = new QLabel(
            tr("%1 item(s) selected from the archive").arg(m_selectedItems.size()),
            filterGroup);
        filterLayout->addRow(QString(), info);
    }
    layout->addWidget(filterGroup);

    // Password -------------------------------------------------------------
    auto *cryptoGroup = new QGroupBox(tr("Encryption"), this);
    auto *cryptoLayout = new QFormLayout(cryptoGroup);
    m_passwordEdit = new QLineEdit(cryptoGroup);
    m_passwordEdit->setEchoMode(QLineEdit::Password);
    cryptoLayout->addRow(tr("Password:"), m_passwordEdit);
    layout->addWidget(cryptoGroup);

    // Buttons --------------------------------------------------------------
    auto *buttons = new QDialogButtonBox(
        QDialogButtonBox::Ok | QDialogButtonBox::Cancel, this);
    buttons->button(QDialogButtonBox::Ok)->setText(tr("OK"));
    buttons->button(QDialogButtonBox::Cancel)->setText(tr("Cancel"));
    connect(buttons, &QDialogButtonBox::accepted, this, &QDialog::accept);
    connect(buttons, &QDialogButtonBox::rejected, this, &QDialog::reject);
    layout->addWidget(buttons);
}

void ExtractDialog::browseDestination()
{
    const QString path = QFileDialog::getExistingDirectory(
        this, tr("Extract to"), m_destEdit->text());
    if (!path.isEmpty())
        m_destEdit->setText(path);
}

QString ExtractDialog::destination() const
{
    return m_destEdit->text().trimmed();
}

ArchiveJob::Request ExtractDialog::request() const
{
    ArchiveJob::Request request;
    request.type = ArchiveJob::Type::Extract;
    request.archive = m_archivePath;
    request.items = m_selectedItems;
    // Windows 7-Zip replaces a "*" in the destination with the archive name.
    QString output = destination();
    const QString base =
        QFileInfo(m_archivePath).completeBaseName();
    output.replace(QLatin1Char('*'), base);
    request.outputDir = output;

    request.eliminateRootDuplication = m_eliminateRootCheck->isChecked();
    request.overwriteMode = m_overwriteCombo->currentData().toString();
    request.restorePaths = m_restorePathsCheck->isChecked();
    request.password = m_passwordEdit->text();
    request.includeMask = m_includeMaskEdit->text();
    return request;
}
