#pragma once

#include <QDialog>

class QLabel;
class QPlainTextEdit;
class QProgressBar;
class QPushButton;

// Progress window for compress / extract / test jobs.  The ArchiveJob is
// driven by the caller; this dialog only visualises it and forwards Cancel.
class ProgressDialog : public QDialog
{
    Q_OBJECT
public:
    explicit ProgressDialog(const QString &title, QWidget *parent = nullptr);

public slots:
    void setDescription(const QString &text);
    void setProgress(int percent, const QString &currentFile);
    void appendLog(const QString &line);
    void setFinished(bool ok, const QString &message);

signals:
    void cancelRequested();

private:
    QLabel *m_description = nullptr;
    QLabel *m_currentFile = nullptr;
    QProgressBar *m_progress = nullptr;
    QPlainTextEdit *m_log = nullptr;
    QPushButton *m_cancelButton = nullptr;
    QPushButton *m_closeButton = nullptr;
};
