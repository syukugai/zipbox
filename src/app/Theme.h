#pragma once

#include <QString>

// Application colour scheme: "system", "light" or "dark".
class Theme
{
public:
    // Applies the theme to the running application.
    static void apply(const QString &name);

    // A dark palette matching the Fusion style.
    static class QPalette darkPalette();
};
