#pragma once

#include <QDialog>

class QLabel;
class QPlainTextEdit;
class QProcess;
class QPushButton;

// "CRC SHA" dialog: runs "7z h -scrc<method>" over the selected files and
// shows the hashes (same feature as 7-Zip's shell submenu).
class ChecksumDialog : public QDialog
{
    Q_OBJECT
public:
    ChecksumDialog(const QString &method, const QStringList &paths,
                   QWidget *parent = nullptr);

protected:
    void closeEvent(QCloseEvent *event) override;

private:
    void appendChunk(const QByteArray &data);

    QString m_method;
    QString m_pending;
    QLabel *m_summary = nullptr;
    QPlainTextEdit *m_output = nullptr;
    QPushButton *m_copyButton = nullptr;
    QProcess *m_process = nullptr;
};
