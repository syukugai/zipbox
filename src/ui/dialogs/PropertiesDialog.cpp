#include "ui/dialogs/PropertiesDialog.h"
#include "engine/FileScanner.h"

#include <QDialogButtonBox>
#include <QFormLayout>
#include <QLabel>
#include <QPushButton>
#include <QVBoxLayout>

PropertiesDialog::PropertiesDialog(const QList<FileRow> &rows,
                                   const QString &location, QWidget *parent)
    : QDialog(parent)
{
    setWindowTitle(tr("Properties"));
    setMinimumWidth(420);

    auto *layout = new QVBoxLayout(this);
    auto *form = new QFormLayout;
    form->setLabelAlignment(Qt::AlignRight | Qt::AlignVCenter);

    if (rows.isEmpty()) {
        auto *empty = new QLabel(tr("Nothing selected."), this);
        layout->addWidget(empty);
    } else if (rows.size() == 1) {
        const FileRow &row = rows.first();
        addRow(form, tr("Name:"), row.name);
        addRow(form, tr("Location:"), location);
        addRow(form, tr("Type:"), row.type);
        if (!row.isDir) {
            addRow(form, tr("Size:"),
                   QStringLiteral("%1 (%2 bytes)")
                       .arg(FileScanner::formatSize(row.size),
                            FileScanner::formatSizeShort(row.size)));
            if (row.packedKnown)
                addRow(form, tr("Compressed size:"),
                       QStringLiteral("%1 (%2 bytes)")
                           .arg(FileScanner::formatSize(row.packedSize),
                                FileScanner::formatSizeShort(row.packedSize)));
            if (!row.method.isEmpty())
                addRow(form, tr("Method:"), row.method);
            if (!row.crc.isEmpty())
                addRow(form, tr("CRC:"), row.crc);
        }
        if (row.modified.isValid())
            addRow(form, tr("Modified:"),
                   row.modified.toString(QStringLiteral("yyyy-MM-dd hh:mm:ss")));
        if (!row.attributes.isEmpty())
            addRow(form, tr("Attributes:"), row.attributes);
        if (row.encrypted)
            addRow(form, tr("Encrypted:"), tr("Yes"));
        if (row.isSymLink && !row.linkTarget.isEmpty())
            addRow(form, tr("Link target:"), row.linkTarget);
    } else {
        quint64 files = 0, folders = 0, size = 0, packed = 0;
        for (const FileRow &row : rows) {
            if (row.isDir) {
                ++folders;
            } else {
                ++files;
                size += row.size;
                packed += row.packedSize;
            }
        }
        addRow(form, tr("Selected:"), tr("%1 item(s)").arg(rows.size()));
        addRow(form, tr("Location:"), location);
        addRow(form, tr("Files:"), QString::number(files));
        addRow(form, tr("Folders:"), QString::number(folders));
        addRow(form, tr("Size:"),
               QStringLiteral("%1 (%2 bytes)")
                   .arg(FileScanner::formatSize(size),
                        FileScanner::formatSizeShort(size)));
        addRow(form, tr("Compressed size:"),
               QStringLiteral("%1 (%2 bytes)")
                   .arg(FileScanner::formatSize(packed),
                        FileScanner::formatSizeShort(packed)));
    }

    layout->addLayout(form);

    auto *buttons = new QDialogButtonBox(QDialogButtonBox::Close, this);
    buttons->button(QDialogButtonBox::Close)->setText(tr("Close"));
    connect(buttons, &QDialogButtonBox::rejected, this, &QDialog::reject);
    connect(buttons, &QDialogButtonBox::accepted, this, &QDialog::accept);
    layout->addWidget(buttons);
}

void PropertiesDialog::addRow(QFormLayout *form, const QString &key,
                              const QString &value)
{
    auto *label = new QLabel(value, this);
    label->setTextInteractionFlags(Qt::TextSelectableByMouse);
    label->setWordWrap(true);
    form->addRow(key, label);
}
