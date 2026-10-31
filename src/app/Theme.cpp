#include "app/Theme.h"

#include <QApplication>
#include <QPalette>
#include <QStyleHints>

QPalette Theme::darkPalette()
{
    QPalette palette;
    const QColor window(45, 45, 48);
    const QColor base(30, 30, 32);
    const QColor text(220, 220, 220);
    const QColor disabled(128, 128, 128);
    const QColor highlight(0, 122, 204);

    palette.setColor(QPalette::Window, window);
    palette.setColor(QPalette::WindowText, text);
    palette.setColor(QPalette::Base, base);
    palette.setColor(QPalette::AlternateBase, QColor(38, 38, 40));
    palette.setColor(QPalette::ToolTipBase, window);
    palette.setColor(QPalette::ToolTipText, text);
    palette.setColor(QPalette::Text, text);
    palette.setColor(QPalette::Button, window);
    palette.setColor(QPalette::ButtonText, text);
    palette.setColor(QPalette::BrightText, Qt::red);
    palette.setColor(QPalette::Link, highlight);
    palette.setColor(QPalette::Highlight, highlight);
    palette.setColor(QPalette::HighlightedText, Qt::white);
    palette.setColor(QPalette::PlaceholderText, disabled);

    palette.setColor(QPalette::Disabled, QPalette::Text, disabled);
    palette.setColor(QPalette::Disabled, QPalette::ButtonText, disabled);
    palette.setColor(QPalette::Disabled, QPalette::WindowText, disabled);
    return palette;
}

void Theme::apply(const QString &name)
{
    if (name == QLatin1String("dark")) {
        QApplication::setPalette(darkPalette());
        return;
    }
    if (name == QLatin1String("light")) {
        // Force the light scheme where the platform supports it.
        if (auto *hints = QGuiApplication::styleHints())
            hints->setColorScheme(Qt::ColorScheme::Light);
        QApplication::setPalette(QPalette());
        return;
    }
    // "system": follow whatever the desktop uses.
    if (auto *hints = QGuiApplication::styleHints())
        hints->setColorScheme(Qt::ColorScheme::Unknown);
    QApplication::setPalette(QPalette());
}
