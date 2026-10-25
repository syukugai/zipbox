#pragma once

#include <QDialog>
#include <QProcess>

class QLabel;
class QPlainTextEdit;
class QPushButton;
class QSpinBox;

// Tools > Benchmark...  Wraps `7z b` and streams its output.
class BenchmarkDialog : public QDialog
{
    Q_OBJECT
public:
    explicit BenchmarkDialog(QWidget *parent = nullptr);
    ~BenchmarkDialog() override;

private slots:
    void start();
    void stop();
    void onReadyRead();
    void onFinished(int exitCode, QProcess::ExitStatus status);

private:
    QSpinBox *m_iterationsSpin = nullptr;
    QSpinBox *m_dictionarySpin = nullptr;
    QPushButton *m_startButton = nullptr;
    QPushButton *m_stopButton = nullptr;
    QPlainTextEdit *m_output = nullptr;
    QLabel *m_status = nullptr;
    QProcess *m_process = nullptr;
};
