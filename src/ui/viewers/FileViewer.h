#pragma once

#include "engine/FileRow.h"

#include <QDialog>

class QComboBox;
class QPlainTextEdit;

// F3 viewer: shows a local file or an archive entry as text or hex dump.
// Large files are read up to a limit so the viewer stays responsive.
class FileViewer : public QDialog
{
    Q_OBJECT
public:
    // Shows the file in a modal dialog.  archiveFile is empty for local files.
    static void view(QWidget *parent, const FileRow &row,
                     const QString &archiveFile);

private:
    FileViewer(const FileRow &row, const QString &archiveFile,
               QWidget *parent = nullptr);

    void loadContent();
    void renderText();
    void renderHex();
    QByteArray fetchContent() const;

    FileRow m_row;
    QString m_archiveFile;
    QByteArray m_data;
    bool m_truncated = false;

    QComboBox *m_modeCombo = nullptr;
    QPlainTextEdit *m_view = nullptr;
};
