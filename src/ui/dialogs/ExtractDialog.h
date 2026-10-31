#pragma once

#include "engine/ArchiveJob.h"

#include <QDialog>

class QCheckBox;
class QComboBox;
class QLineEdit;

// The "Extract" dialog (File > Extract... / Ctrl+E).
class ExtractDialog : public QDialog
{
    Q_OBJECT
public:
    ExtractDialog(const QString &archivePath,
                  const QString &defaultDestination,
                  const QStringList &selectedItems,
                  QWidget *parent = nullptr);

    ArchiveJob::Request request() const;
    QString destination() const;

private:
    void browseDestination();

    QString m_archivePath;
    QStringList m_selectedItems;

    QLineEdit *m_destEdit = nullptr;
    QComboBox *m_overwriteCombo = nullptr;
    QCheckBox *m_restorePathsCheck = nullptr;
    QCheckBox *m_eliminateRootCheck = nullptr;
    QLineEdit *m_passwordEdit = nullptr;
    QLineEdit *m_includeMaskEdit = nullptr;
};
