#pragma once

#include "engine/FileRow.h"

#include <QDialog>
#include <QList>

class QFormLayout;

// Alt+Enter properties window for files / archive entries / selections.
class PropertiesDialog : public QDialog
{
    Q_OBJECT
public:
    PropertiesDialog(const QList<FileRow> &rows, const QString &location,
                     QWidget *parent = nullptr);

private:
    void addRow(QFormLayout *form, const QString &key, const QString &value);
};
