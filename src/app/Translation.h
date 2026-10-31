#pragma once

#include <QString>

class QTranslator;

// Loads the translation catalog for a language ("en", "zh_CN", ...).
//
// Qt resolves tr() when a widget is created, so switching the language at
// run time needs two steps: apply() here, then rebuild the widgets that
// were already on screen (MainWindow::changeLanguageTo does that).
class Translation
{
public:
    // Installs the catalog for `language`, removing the previous one.
    // Returns false when the catalog could not be loaded.
    static bool apply(const QString &language);

    // The translator currently in use (owned by this class).
    static QTranslator *translator();
};
