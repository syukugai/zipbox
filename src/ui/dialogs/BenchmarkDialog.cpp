#include "ui/dialogs/BenchmarkDialog.h"
#include "engine/SevenZ.h"

#include <QDialogButtonBox>
#include <QFormLayout>
#include <QLabel>
#include <QPlainTextEdit>
#include <QProcess>
#include <QPushButton>
#include <QSpinBox>
#include <QVBoxLayout>

BenchmarkDialog::BenchmarkDialog(QWidget *parent)
    : QDialog(parent)
{
    setWindowTitle(tr("Benchmark"));
    setMinimumSize(640, 460);

    auto *layout = new QVBoxLayout(this);
    auto *form = new QFormLayout;

    m_iterationsSpin = new QSpinBox(this);
    m_iterationsSpin->setRange(0, 256);
    m_iterationsSpin->setSpecialValueText(tr("Auto"));
    m_iterationsSpin->setValue(0);
    form->addRow(tr("Threads:"), m_iterationsSpin);

    m_dictionarySpin = new QSpinBox(this);
    m_dictionarySpin->setRange(16, 256);
    m_dictionarySpin->setValue(32);
    m_dictionarySpin->setSuffix(QStringLiteral(" MB"));
    form->addRow(tr("Dictionary size:"), m_dictionarySpin);
    layout->addLayout(form);

    auto *buttonRow = new QHBoxLayout;
    m_startButton = new QPushButton(tr("Start"), this);
    m_stopButton = new QPushButton(tr("Stop"), this);
    m_stopButton->setEnabled(false);
    buttonRow->addWidget(m_startButton);
    buttonRow->addWidget(m_stopButton);
    buttonRow->addStretch(1);
    layout->addLayout(buttonRow);

    m_status = new QLabel(this);
    layout->addWidget(m_status);

    m_output = new QPlainTextEdit(this);
    m_output->setReadOnly(true);
    m_output->setFont(QFont(QStringLiteral("Monospace")));
    layout->addWidget(m_output, 1);

    auto *buttons = new QDialogButtonBox(QDialogButtonBox::Close, this);
    buttons->button(QDialogButtonBox::Close)->setText(tr("Close"));
    connect(buttons, &QDialogButtonBox::rejected, this, &QDialog::reject);
    layout->addWidget(buttons);

    connect(m_startButton, &QPushButton::clicked, this, &BenchmarkDialog::start);
    connect(m_stopButton, &QPushButton::clicked, this, &BenchmarkDialog::stop);

    m_status->setText(tr("7-Zip binary: %1").arg(SevenZ::executable()));
}

BenchmarkDialog::~BenchmarkDialog()
{
    stop();
}

void BenchmarkDialog::start()
{
    if (m_process)
        return;
    m_output->clear();

    auto *proc = new QProcess(this);
    m_process = proc;
    connect(proc, &QProcess::readyReadStandardOutput, this,
            &BenchmarkDialog::onReadyRead);
    connect(proc, &QProcess::readyReadStandardError, this,
            &BenchmarkDialog::onReadyRead);
    connect(proc, QOverload<int, QProcess::ExitStatus>::of(&QProcess::finished),
            this, &BenchmarkDialog::onFinished);

    const QStringList args{
        QStringLiteral("b"),
        QStringLiteral("-mmt=%1").arg(m_iterationsSpin->value()),
        QStringLiteral("-md=%1m").arg(m_dictionarySpin->value()),
        QStringLiteral("-mmtf=on"),
    };
    proc->start(SevenZ::executable(), args);

    m_startButton->setEnabled(false);
    m_stopButton->setEnabled(true);
    m_status->setText(tr("Running benchmark..."));
}

void BenchmarkDialog::stop()
{
    if (!m_process)
        return;
    m_process->kill();
}

void BenchmarkDialog::onReadyRead()
{
    const QString text = QString::fromLocal8Bit(m_process->readAllStandardOutput())
                         + QString::fromLocal8Bit(m_process->readAllStandardError());
    m_output->moveCursor(QTextCursor::End);
    m_output->insertPlainText(text);
    m_output->moveCursor(QTextCursor::End);
}

void BenchmarkDialog::onFinished(int exitCode, QProcess::ExitStatus status)
{
    if (!m_process)
        return;
    onReadyRead();
    m_process->deleteLater();
    m_process = nullptr;
    m_startButton->setEnabled(true);
    m_stopButton->setEnabled(false);
    m_status->setText(status == QProcess::NormalExit
                          ? tr("Benchmark finished (exit code %1).").arg(exitCode)
                          : tr("Benchmark stopped."));
}
