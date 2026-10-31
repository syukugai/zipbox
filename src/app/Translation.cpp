#include "app/Translation.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QTranslator>

namespace {
QTranslator *g_translator = nullptr;
}

QTranslator *Translation::translator()
{
    return g_translator;
}

bool Translation::apply(const QString &language)
{
    if (g_translator) {
        QCoreApplication::removeTranslator(g_translator);
        delete g_translator;
        g_translator = nullptr;
    }

    // English is the source language: removing the catalog is enough.
    if (language == QLatin1String("en"))
        return true;

    const QStringList paths{
        QStringLiteral(":/i18n"),
        QCoreApplication::applicationDirPath() + QStringLiteral("/i18n"),
        QCoreApplication::applicationDirPath()
            + QStringLiteral("/../share/7zipShell/i18n"),
    };
    for (const QString &path : paths) {
        const QString file =
            QStringLiteral("%1/7zipShell_%2.qm").arg(path, language);
        if (qEnvironmentVariableIsSet("SEVENZIP_GUI_DEBUG_I18N"))
            fprintf(stderr, "i18n: probing %s (exists=%d)\n",
                    qPrintable(file), QFile::exists(file));

        auto *translator = new QTranslator(QCoreApplication::instance());
        if (translator->load(QStringLiteral("7zipShell_%1").arg(language),
                             path)) {
            QCoreApplication::installTranslator(translator);
            g_translator = translator;
            return true;
        }
        delete translator;
    }

    fprintf(stderr,
            "i18n: no translation catalog for '%s' found\n",
            qPrintable(language));
    return false;
}
