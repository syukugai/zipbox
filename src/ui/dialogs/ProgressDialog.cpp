#include "ui/dialogs/ProgressDialog.h"

#include <QLabel>
#include <QPlainTextEdit>
#include <QProgressBar>
#include <QPushButton>
#include <QVBoxLayout>

ProgressDialog::ProgressDialog(const QString &title, QWidget *parent)
    : QDialog(parent)
{
    setWindowTitle(title);
    setMinimumSize(560, 380);
    setModal(true);

    auto *layout = new QVBoxLayout(this);

    m_description = new QLabel(tr("Preparing..."), this);
    layout->addWidget(m_description);

    m_progress = new QProgressBar(this);
    m_progress->setRange(0, 100);
    m_progress->setValue(0);
    layout->addWidget(m_progress);

    m_currentFile = new QLabel(this);
    m_currentFile->setTextInteractionFlags(Qt::TextSelectableByMouse);
    layout->addWidget(m_currentFile);

    m_log = new QPlainTextEdit(this);
    m_log->setReadOnly(true);
    m_log->setMaximumBlockCount(2000);
    layout->addWidget(m_log, 1);

    auto *buttonRow = new QHBoxLayout;
    m_cancelButton = new QPushButton(tr("Cancel"), this);
    m_closeButton = new QPushButton(tr("Close"), this);
    m_closeButton->setEnabled(false);
    buttonRow->addStretch(1);
    buttonRow->addWidget(m_cancelButton);
    buttonRow->addWidget(m_closeButton);
    layout->addLayout(buttonRow);

    connect(m_cancelButton, &QPushButton::clicked, this,
            &ProgressDialog::cancelRequested);
    connect(m_closeButton, &QPushButton::clicked, this, &QDialog::accept);
}

void ProgressDialog::setDescription(const QString &text)
{
    m_description->setText(text);
}

void ProgressDialog::setProgress(int percent, const QString &currentFile)
{
    if (percent >= 0) {
        m_progress->setRange(0, 100);
        m_progress->setValue(percent);
    } else {
        m_progress->setRange(0, 0);   // busy indicator
    }
    m_currentFile->setText(currentFile);
}

void ProgressDialog::appendLog(const QString &line)
{
    m_log->appendPlainText(line);
}

void ProgressDialog::setFinished(bool ok, const QString &message)
{
    m_progress->setRange(0, 100);
    m_progress->setValue(ok ? 100 : m_progress->value());
    m_cancelButton->setEnabled(false);
    m_closeButton->setEnabled(true);
    m_closeButton->setDefault(true);
    m_description->setText(message);
    m_currentFile->clear();
}
