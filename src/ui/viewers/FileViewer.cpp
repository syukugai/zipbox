#include "ui/viewers/FileViewer.h"
#include "engine/SevenZ.h"

#include <QComboBox>
#include <QDialogButtonBox>
#include <QFile>
#include <QFileInfo>
#include <QHBoxLayout>
#include <QLabel>
#include <QPlainTextEdit>
#include <QProcess>
#include <QPushButton>
#include <QVBoxLayout>

namespace {
constexpr qint64 kMaxViewBytes = 8 * 1024 * 1024;
}

void FileViewer::view(QWidget *parent, const FileRow &row,
                      const QString &archiveFile)
{
    FileViewer viewer(row, archiveFile, parent);
    viewer.exec();
}

FileViewer::FileViewer(const FileRow &row, const QString &archiveFile,
                       QWidget *parent)
    : QDialog(parent)
    , m_row(row)
    , m_archiveFile(archiveFile)
{
    setWindowTitle(tr("View - %1").arg(row.name));
    setMinimumSize(760, 540);

    auto *layout = new QVBoxLayout(this);

    auto *topRow = new QHBoxLayout;
    auto *modeLabel = new QLabel(tr("Mode:"), this);
    m_modeCombo = new QComboBox(this);
    m_modeCombo->addItem(tr("Text"), QStringLiteral("text"));
    m_modeCombo->addItem(tr("Hexadecimal"), QStringLiteral("hex"));
    topRow->addWidget(modeLabel);
    topRow->addWidget(m_modeCombo);
    topRow->addStretch(1);
    auto *infoLabel = new QLabel(this);
    topRow->addWidget(infoLabel);
    layout->addLayout(topRow);

    m_view = new QPlainTextEdit(this);
    m_view->setReadOnly(true);
    m_view->setLineWrapMode(QPlainTextEdit::NoWrap);
    m_view->setFont(QFont(QStringLiteral("Monospace")));
    layout->addWidget(m_view, 1);

    auto *buttons = new QDialogButtonBox(QDialogButtonBox::Close, this);
    buttons->button(QDialogButtonBox::Close)->setText(tr("Close"));
    connect(buttons, &QDialogButtonBox::rejected, this, &QDialog::reject);
    layout->addWidget(buttons);

    connect(m_modeCombo, &QComboBox::currentIndexChanged, this,
            [this](int) {
                if (m_modeCombo->currentData().toString() == QLatin1String("hex"))
                    renderHex();
                else
                    renderText();
            });

    loadContent();

    infoLabel->setText(
        m_truncated ? tr("%1 (first %2 bytes shown)")
                          .arg(row.name,
                               QLocale().toString(qint64(qMin(m_row.size, quint64(kMaxViewBytes)))))
                    : tr("%1 (%2 bytes)")
                          .arg(row.name, QLocale().toString(qint64(m_data.size()))));

    renderText();
}

QByteArray FileViewer::fetchContent() const
{
    if (m_archiveFile.isEmpty()) {
        QFile file(m_row.fullPath);
        if (!file.open(QIODevice::ReadOnly))
            return {};
        return file.read(kMaxViewBytes);
    }

    // Stream the entry out of the archive:  7z e -so archive entry
    QProcess proc;
    proc.start(SevenZ::executable(),
               {QStringLiteral("e"), QStringLiteral("-so"),
                QStringLiteral("-sccUTF-8"), QStringLiteral("-y"),
                QStringLiteral("--"), m_archiveFile, m_row.fullPath});
    if (!proc.waitForFinished(30000))
        return {};
    return proc.readAllStandardOutput();
}

void FileViewer::loadContent()
{
    m_data = fetchContent();
    m_truncated = m_archiveFile.isEmpty()
                  && QFileInfo(m_row.fullPath).size() > kMaxViewBytes;
    if (m_archiveFile.isEmpty() && m_data.size() >= kMaxViewBytes)
        m_truncated = true;
}

void FileViewer::renderText()
{
    QString text = QString::fromUtf8(m_data);
    if (text.contains(QChar::ReplacementCharacter)) {
        // Not valid UTF-8: fall back to latin1 so bytes stay visible.
        text = QString::fromLatin1(m_data);
    }
    m_view->setPlainText(text);
}

void FileViewer::renderHex()
{
    QString out;
    out.reserve(m_data.size() * 5);
    for (qsizetype offset = 0; offset < m_data.size(); offset += 16) {
        const QByteArray line = m_data.mid(offset, 16);
        out += QStringLiteral("%1  ").arg(offset, 8, 16, QLatin1Char('0'));
        QString ascii;
        for (int i = 0; i < 16; ++i) {
            if (i < line.size()) {
                const uchar byte = uchar(line.at(i));
                out += QStringLiteral("%1 ").arg(byte, 2, 16, QLatin1Char('0'));
                ascii += (byte >= 0x20 && byte < 0x7f) ? QChar(byte)
                                                       : QLatin1Char('.');
            } else {
                out += QStringLiteral("   ");
            }
            if (i == 7)
                out += QLatin1Char(' ');
        }
        out += QLatin1Char(' ') + ascii + QLatin1Char('\n');
    }
    m_view->setPlainText(out);
}
