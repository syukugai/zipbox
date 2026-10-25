#include "ui/dialogs/PasswordDialog.h"

#include <QCheckBox>
#include <QDialogButtonBox>
#include <QFormLayout>
#include <QLabel>
#include <QLineEdit>
#include <QVBoxLayout>

PasswordDialog::PasswordDialog(Mode mode, QWidget *parent)
    : QDialog(parent)
    , m_mode(mode)
{
    setWindowTitle(mode == SetPassword ? tr("Enter password")
                                       : tr("Password required"));
    setModal(true);

    auto *layout = new QVBoxLayout(this);
    auto *form = new QFormLayout;

    m_passwordEdit = new QLineEdit(this);
    m_passwordEdit->setEchoMode(QLineEdit::Password);
    form->addRow(tr("Password:"), m_passwordEdit);

    if (mode == SetPassword) {
        m_confirmEdit = new QLineEdit(this);
        m_confirmEdit->setEchoMode(QLineEdit::Password);
        form->addRow(tr("Confirm:"), m_confirmEdit);

        m_encryptNamesCheck = new QCheckBox(tr("Encrypt file names"), this);
        m_encryptNamesCheck->setToolTip(
            tr("Hides file names and the structure of the archive "
               "(7z format only)."));
        form->addRow(QString(), m_encryptNamesCheck);
    }

    m_showCheck = new QCheckBox(tr("Show password"), this);
    form->addRow(QString(), m_showCheck);
    layout->addLayout(form);

    connect(m_showCheck, &QCheckBox::toggled, this, [this](bool on) {
        const auto mode = on ? QLineEdit::Normal : QLineEdit::Password;
        m_passwordEdit->setEchoMode(mode);
        if (m_confirmEdit)
            m_confirmEdit->setEchoMode(mode);
    });

    auto *buttons = new QDialogButtonBox(
        QDialogButtonBox::Ok | QDialogButtonBox::Cancel, this);
    connect(buttons, &QDialogButtonBox::accepted, this, [this]() {
        if (m_mode == SetPassword && m_confirmEdit
            && m_passwordEdit->text() != m_confirmEdit->text()) {
            m_confirmEdit->setStyleSheet(QStringLiteral("color: red;"));
            return;
        }
        accept();
    });
    connect(buttons, &QDialogButtonBox::rejected, this, &QDialog::reject);
    layout->addWidget(buttons);

    m_passwordEdit->setFocus();
}

QString PasswordDialog::password() const
{
    return m_passwordEdit->text();
}

void PasswordDialog::setPassword(const QString &password)
{
    m_passwordEdit->setText(password);
}

bool PasswordDialog::encryptNames() const
{
    return m_encryptNamesCheck && m_encryptNamesCheck->isChecked();
}

void PasswordDialog::setEncryptNames(bool on)
{
    if (m_encryptNamesCheck)
        m_encryptNamesCheck->setChecked(on);
}

void PasswordDialog::setAllowEncryptNames(bool on)
{
    if (m_encryptNamesCheck)
        m_encryptNamesCheck->setVisible(on);
}
