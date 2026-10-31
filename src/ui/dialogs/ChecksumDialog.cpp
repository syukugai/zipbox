#include "ui/dialogs/ChecksumDialog.h"
#include "engine/ArchiveJob.h"
#include "engine/SevenZ.h"

#include <QApplication>
#include <QClipboard>
#include <QCloseEvent>
#include <QDialogButtonBox>
#include <QFontDatabase>
#include <QLabel>
#include <QPlainTextEdit>
#include <QProcess>
#include <QPushButton>
#include <QVBoxLayout>

ChecksumDialog::ChecksumDialog(const QString &method, const QStringList &paths,
                               QWidget *parent, const QString &display)
    : QDialog(parent)
    , m_method(method)
    , m_display(display.isEmpty() ? method : display)
{
    setWindowTitle(tr("%1 Checksums").arg(m_display));
    resize(720, 420);

    auto *layout = new QVBoxLayout(this);

    m_summary = new QLabel(
        tr("Computing %1 checksums for %2 file(s)...")
            .arg(m_display)
            .arg(paths.size()),
        this);
    layout->addWidget(m_summary);

    m_output = new QPlainTextEdit(this);
    m_output->setReadOnly(true);
    m_output->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
    m_output->setLineWrapMode(QPlainTextEdit::NoWrap);
    layout->addWidget(m_output, 1);

    auto *buttons = new QDialogButtonBox(this);
    m_copyButton = buttons->addButton(tr("Copy"), QDialogButtonBox::ActionRole);
    m_copyButton->setEnabled(false);
    auto *closeButton = buttons->addButton(QDialogButtonBox::Close);
    layout->addWidget(buttons);

    connect(m_copyButton, &QPushButton::clicked, this, [this]() {
        QApplication::clipboard()->setText(m_output->toPlainText());
        m_summary->setText(tr("Checksums copied to the clipboard."));
    });
    connect(closeButton, &QPushButton::clicked, this, &QDialog::close);

    m_process = new QProcess(this);
    m_process->setProcessChannelMode(QProcess::MergedChannels);

    connect(m_process, &QProcess::readyReadStandardOutput, this, [this]() {
        appendChunk(m_process->readAllStandardOutput());
    });
    connect(m_process,
            QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished), this,
            [this](int exitCode, QProcess::ExitStatus status) {
                appendChunk(m_process->readAllStandardOutput());
                if (!m_pending.isEmpty()) {
                    const QString line = ArchiveJob::sanitizeLine(m_pending);
                    if (!line.isEmpty())
                        m_output->appendPlainText(line);
                    m_pending.clear();
                }
                const bool ok = status == QProcess::NormalExit
                                && (exitCode == 0 || exitCode == 1);
                m_summary->setText(
                    ok ? tr("%1 checksums ready.").arg(m_display)
                       : tr("Could not compute the checksums (exit code %1).")
                             .arg(exitCode));
                m_copyButton->setEnabled(ok);
            });

    QStringList args{QStringLiteral("h"),
                     QStringLiteral("-scrc%1").arg(method),
                     QStringLiteral("-sccUTF-8"),
                     QStringLiteral("--")};
    args.append(paths);
    m_process->start(SevenZ::executable(), args);
    if (!m_process->waitForStarted(5000)) {
        m_summary->setText(tr("Failed to start 7-Zip."));
        delete m_process;
        m_process = nullptr;
    }
}

void ChecksumDialog::appendChunk(const QByteArray &data)
{
    m_pending.append(QString::fromUtf8(data));
    qsizetype newline = -1;
    while ((newline = m_pending.indexOf(QLatin1Char('\n'))) >= 0) {
        const QString line = ArchiveJob::sanitizeLine(m_pending.left(newline));
        m_pending.remove(0, newline + 1);
        if (!line.isEmpty())
            m_output->appendPlainText(line);
    }
}

void ChecksumDialog::closeEvent(QCloseEvent *event)
{
    if (m_process && m_process->state() != QProcess::NotRunning) {
        m_process->kill();
        m_process->waitForFinished(1000);
    }
    QDialog::closeEvent(event);
}
