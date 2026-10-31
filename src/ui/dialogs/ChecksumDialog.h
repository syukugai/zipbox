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
    // `method` is the name passed to "7z h -scrc<method>" (no hyphens, e.g.
    // "SHA256"), `display` the label shown to the user ("SHA-256").
    ChecksumDialog(const QString &method, const QStringList &paths,
                   QWidget *parent = nullptr,
                   const QString &display = QString());

protected:
    void closeEvent(QCloseEvent *event) override;

private:
    void appendChunk(const QByteArray &data);

    QString m_method;
    QString m_display;
    QString m_pending;
    QLabel *m_summary = nullptr;
    QPlainTextEdit *m_output = nullptr;
    QPushButton *m_copyButton = nullptr;
    QProcess *m_process = nullptr;
};
