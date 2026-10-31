#pragma once

#include <QDialog>

class QCheckBox;
class QComboBox;
class QLineEdit;

// Tools > Options...
class OptionsDialog : public QDialog
{
    Q_OBJECT
public:
    explicit OptionsDialog(QWidget *parent = nullptr);

private slots:
    void apply();
    void browseSevenZ();

private:
    QComboBox *m_languageCombo = nullptr;
    QCheckBox *m_showHiddenCheck = nullptr;
    QCheckBox *m_showGridCheck = nullptr;
    QCheckBox *m_alternateRowsCheck = nullptr;
    QCheckBox *m_confirmDeleteCheck = nullptr;
    QCheckBox *m_confirmExitCheck = nullptr;
    QLineEdit *m_sevenZEdit = nullptr;
    QLineEdit *m_editorEdit = nullptr;
    QLineEdit *m_diffEdit = nullptr;
    QComboBox *m_formatCombo = nullptr;
    QComboBox *m_levelCombo = nullptr;
    QLineEdit *m_extractDirEdit = nullptr;
};
