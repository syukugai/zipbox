#pragma once

#include <QDialog>

class QLineEdit;
class QCheckBox;

// Password prompt used when opening encrypted archives and when setting a
// password for new archives (with optional confirmation field).
class PasswordDialog : public QDialog
{
    Q_OBJECT
public:
    enum Mode { Prompt, SetPassword };

    explicit PasswordDialog(Mode mode, QWidget *parent = nullptr);

    QString password() const;
    void setPassword(const QString &password);
    bool encryptNames() const;
    void setEncryptNames(bool on);
    void setAllowEncryptNames(bool on);

private:
    Mode m_mode;
    QLineEdit *m_passwordEdit = nullptr;
    QLineEdit *m_confirmEdit = nullptr;
    QCheckBox *m_showCheck = nullptr;
    QCheckBox *m_encryptNamesCheck = nullptr;
};
