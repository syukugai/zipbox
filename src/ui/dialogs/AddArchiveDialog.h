#pragma once

#include "engine/ArchiveJob.h"

#include <QDialog>

class QCheckBox;
class QComboBox;
class QLineEdit;
class QSpinBox;

// The "Add to Archive" dialog (File > Add to archive... / Ctrl+A).
class AddArchiveDialog : public QDialog
{
    Q_OBJECT
public:
    AddArchiveDialog(const QString &defaultArchivePath,
                     const QStringList &itemsToAdd,
                     QWidget *parent = nullptr);

    ArchiveJob::Request request() const;
    QString archivePath() const;

private:
    void updateAvailability();
    void browseArchivePath();

    QStringList m_items;

    QLineEdit *m_archiveEdit = nullptr;
    QComboBox *m_formatCombo = nullptr;
    QComboBox *m_levelCombo = nullptr;
    QComboBox *m_methodCombo = nullptr;
    QComboBox *m_dictionaryCombo = nullptr;
    QLineEdit *m_wordSizeEdit = nullptr;
    QSpinBox *m_threadsSpin = nullptr;
    QCheckBox *m_solidCheck = nullptr;
    QComboBox *m_volumeCombo = nullptr;
    QComboBox *m_updateModeCombo = nullptr;
    QComboBox *m_pathModeCombo = nullptr;
    QLineEdit *m_memoryEdit = nullptr;
    QLineEdit *m_parametersEdit = nullptr;
    QLineEdit *m_excludesEdit = nullptr;
    QCheckBox *m_deleteAfterCheck = nullptr;
    QLineEdit *m_passwordEdit = nullptr;
    QCheckBox *m_encryptNamesCheck = nullptr;
};
