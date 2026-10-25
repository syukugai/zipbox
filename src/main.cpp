#include "app/AppSettings.h"
#include "ui/MainWindow.h"

#include <QApplication>
#include <QFile>
#include <QIcon>
#include <QLibraryInfo>
#include <QLocale>
#include <QPainter>
#include <QTimer>
#include <QTranslator>

namespace {

bool installTranslator(const QString &language)
{
    if (language == QLatin1String("en"))
        return true;                    // English is the source language

    auto *qtTranslator = new QTranslator(QApplication::instance());
    if (qtTranslator->load(QLocale(language), QStringLiteral("qtbase"),
                           QStringLiteral("_"),
                           QLibraryInfo::path(QLibraryInfo::TranslationsPath))) {
        QApplication::installTranslator(qtTranslator);
    }

    auto *translator = new QTranslator(QApplication::instance());
    const QStringList paths{
        QStringLiteral(":/i18n"),
        QCoreApplication::applicationDirPath() + QStringLiteral("/i18n"),
        QCoreApplication::applicationDirPath() + QStringLiteral("/../share/7zipShell/i18n"),
    };
    for (const QString &path : paths) {
        const QString file = QStringLiteral("%1/7zipShell_%2.qm").arg(path, language);
        if (qEnvironmentVariableIsSet("SEVENZIP_GUI_DEBUG_I18N")) {
            fprintf(stderr, "i18n: probing %s (exists=%d)\n",
                    qPrintable(file), QFile::exists(file) ? 1 : 0);
        }
        if (translator->load(QStringLiteral("7zipShell_%1").arg(language), path)) {
            QApplication::installTranslator(translator);
            return true;
        }
    }
    fprintf(stderr, "i18n: no translation catalog for '%s' found\n",
            qPrintable(language));
    return false;
}

} // namespace

int main(int argc, char *argv[])
{
    QApplication app(argc, argv);
    QApplication::setApplicationName(QStringLiteral("7zipShell"));
    QApplication::setApplicationDisplayName(QStringLiteral("7zipShell"));
    QApplication::setApplicationVersion(QStringLiteral("0.1.0"));
    QApplication::setOrganizationName(QStringLiteral("7zipShell"));
    QApplication::setWindowIcon(QIcon(QStringLiteral(":/7zipshell.svg")));

    installTranslator(AppSettings::language());

    // Hidden developer option: render the window and save a PNG.
    //   7zipShell --screenshot /tmp/ui.png
    const QStringList args = QApplication::arguments();
    const int screenshotIndex = args.indexOf(QStringLiteral("--screenshot"));
    if (screenshotIndex >= 0 && screenshotIndex + 1 < args.size()) {
        const QString target = args.at(screenshotIndex + 1);
        MainWindow window;
        window.show();
        window.raise();

        const int openIndex = args.indexOf(QStringLiteral("--open"));
        if (openIndex >= 0 && openIndex + 1 < args.size()) {
            window.openPath(args.at(openIndex + 1));
            // Archive listings resolve on a worker thread; give it time.
            for (int i = 0; i < 60; ++i)
                QApplication::processEvents(QEventLoop::AllEvents, 50);
        }

        // With SEVENZIP_GUI_MENU_SHOT set, also exercise the context menu.
        if (qEnvironmentVariableIsSet("SEVENZIP_GUI_MENU_SHOT")) {
            window.debugShowContextMenu();
            for (int i = 0; i < 4; ++i)
                QApplication::processEvents(QEventLoop::AllEvents, 50);
        }

        // With SEVENZIP_GUI_MENU_TRIGGER set, give the triggered job time to
        // finish before taking the screenshot (smoke tests only).
        if (qEnvironmentVariableIsSet("SEVENZIP_GUI_MENU_TRIGGER")) {
            for (int i = 0; i < 400; ++i)
                QApplication::processEvents(QEventLoop::AllEvents, 50);
        }

        // Give the layout engine a chance to settle, then grab synchronously.
        for (int i = 0; i < 10; ++i)
            QApplication::processEvents(QEventLoop::AllEvents, 50);
        window.repaint();
        const QPixmap pixmap = window.grab();
        const bool saved = pixmap.save(target);
        fprintf(stderr, "screenshot: %s (%dx%d)\n",
                saved ? "saved" : "FAILED", pixmap.width(), pixmap.height());
        return saved ? 0 : 1;
    }

    MainWindow window;
    window.show();
    return app.exec();
}
