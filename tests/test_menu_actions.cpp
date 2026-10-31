#include "ui/MainWindow.h"

#include <QApplication>
#include <QMenu>
#include <QMenuBar>
#include <QTest>

// Guards against menu actions that are declared but never created or never
// put on a menu: addAction(nullptr) is invisible at compile time and can
// crash the moment the menu is opened, and a command that exists as a
// method but has no action is simply unreachable from the UI.
static void collect(QMenu *menu, QStringList *texts, int *nulls)
{
    for (QAction *action : menu->actions()) {
        if (!action) {
            ++*nulls;
            continue;
        }
        if (action->isSeparator())
            continue;
        if (action->menu()) {
            texts->append(action->text());      // the menu title
            collect(action->menu(), texts, nulls);
            continue;
        }
        texts->append(action->text());
    }
}

class TestMenuActions : public QObject
{
    Q_OBJECT

private slots:
    void menusHaveNoNullActions();
    void everyCommandIsReachable();
};

void TestMenuActions::menusHaveNoNullActions()
{
    MainWindow window;
    QStringList texts;
    int nulls = 0;
    for (QAction *top : window.menuBar()->actions()) {
        if (top->menu())
            collect(top->menu(), &texts, &nulls);
    }
    QVERIFY(!texts.isEmpty());
    QCOMPARE(nulls, 0);
}

void TestMenuActions::everyCommandIsReachable()
{
    MainWindow window;
    QStringList texts;
    int nulls = 0;
    for (QAction *top : window.menuBar()->actions()) {
        if (top->menu())
            collect(top->menu(), &texts, &nulls);
    }

    // The tests run without a translator, so tr() returns the source text.
    const QStringList expected{
        QStringLiteral("Open Archive..."),
        QStringLiteral("Open Inside"),
        QStringLiteral("Open Outside"),
        QStringLiteral("Up One Level"),
        QStringLiteral("Close Archive"),
        QStringLiteral("Add to Archive..."),
        QStringLiteral("Extract / Copy..."),
        QStringLiteral("Test Archive"),
        QStringLiteral("View"),
        QStringLiteral("Edit"),
        QStringLiteral("Properties"),
        QStringLiteral("Copy Name"),
        QStringLiteral("Diff"),
        QStringLiteral("Rename"),
        QStringLiteral("Delete"),
        QStringLiteral("Create Folder"),
        QStringLiteral("Create File"),
        QStringLiteral("Link..."),
        QStringLiteral("Move..."),
        QStringLiteral("Split File..."),
        QStringLiteral("Combine Files..."),
        QStringLiteral("Create Self-Extracting Package..."),
        QStringLiteral("Create checksum file..."),
        QStringLiteral("Test checksum file"),
        QStringLiteral("Flat View"),
        QStringLiteral("Auto Refresh"),
        QStringLiteral("Folders History..."),
        QStringLiteral("Large Icons"),
        QStringLiteral("Small Icons"),
        QStringLiteral("List"),
        QStringLiteral("Details"),
        QStringLiteral("Select by Type"),
        QStringLiteral("Deselect by Type"),
        QStringLiteral("Benchmark..."),
        QStringLiteral("Options..."),
    };

    for (const QString &name : expected) {
        QVERIFY2(texts.contains(name),
                 qPrintable(QStringLiteral("menu item missing: %1").arg(name)));
    }
}

QTEST_MAIN(TestMenuActions)
#include "test_menu_actions.moc"
