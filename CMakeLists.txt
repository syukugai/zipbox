cmake_minimum_required(VERSION 3.22)
project(7zipShell VERSION 1.0.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)
set(CMAKE_AUTORCC ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

find_package(Qt6 REQUIRED COMPONENTS Core Gui Widgets Concurrent)
find_package(Qt6 COMPONENTS LinguistTools)

set(SOURCES
    src/main.cpp

    src/app/AppSettings.h
    src/app/AppSettings.cpp
    src/app/Translation.h
    src/app/Translation.cpp
    src/app/Theme.h
    src/app/Theme.cpp

    src/engine/ArchiveEntry.h
    src/engine/SltParser.h
    src/engine/SltParser.cpp
    src/engine/SevenZ.h
    src/engine/SevenZ.cpp
    src/engine/ArchiveJob.h
    src/engine/ArchiveJob.cpp
    src/engine/FileRow.h
    src/engine/FileScanner.h
    src/engine/FileScanner.cpp
    src/engine/FileSplitter.h
    src/engine/FileSplitter.cpp
    src/engine/FileSfx.h
    src/engine/FileSfx.cpp

    src/ui/MainWindow.h
    src/ui/MainWindow.cpp
    src/ui/FilePanel.h
    src/ui/FilePanel.cpp
    src/ui/FileTableModel.h
    src/ui/FileTableModel.cpp
    src/ui/dialogs/AddArchiveDialog.h
    src/ui/dialogs/AddArchiveDialog.cpp
    src/ui/dialogs/ExtractDialog.h
    src/ui/dialogs/ExtractDialog.cpp
    src/ui/dialogs/PasswordDialog.h
    src/ui/dialogs/PasswordDialog.cpp
    src/ui/dialogs/ProgressDialog.h
    src/ui/dialogs/ProgressDialog.cpp
    src/ui/dialogs/PropertiesDialog.h
    src/ui/dialogs/PropertiesDialog.cpp
    src/ui/dialogs/BenchmarkDialog.h
    src/ui/dialogs/BenchmarkDialog.cpp
    src/ui/dialogs/ChecksumDialog.h
    src/ui/dialogs/ChecksumDialog.cpp
    src/ui/dialogs/OptionsDialog.h
    src/ui/dialogs/OptionsDialog.cpp
    src/ui/viewers/FileViewer.h
    src/ui/viewers/FileViewer.cpp

    resources/7zipshell.qrc
)

add_executable(7zipShell WIN32 ${SOURCES})
target_include_directories(7zipShell PRIVATE src)
target_link_libraries(7zipShell PRIVATE
    Qt6::Core Qt6::Gui Qt6::Widgets Qt6::Concurrent)

# ---------------------------------------------------------------------------
# Tests (QTest) - build with -DBUILD_TESTS=ON
# ---------------------------------------------------------------------------
option(BUILD_TESTS "Build unit tests" ON)
if(BUILD_TESTS)
    find_package(Qt6 COMPONENTS Test QUIET)
    if(Qt6Test_FOUND)
        enable_testing()
        add_executable(test_slt tests/test_slt.cpp
            src/engine/SltParser.cpp
            src/engine/SevenZ.cpp
            src/engine/FileScanner.cpp
            src/app/AppSettings.cpp)
        target_include_directories(test_slt PRIVATE src)
        target_link_libraries(test_slt PRIVATE
            Qt6::Core Qt6::Gui Qt6::Test)
        add_test(NAME SltParser COMMAND test_slt)

        add_executable(test_archive_job tests/test_archive_job.cpp
            src/engine/SltParser.cpp
            src/engine/SevenZ.cpp
            src/engine/ArchiveJob.cpp
            src/app/AppSettings.cpp)
        target_include_directories(test_archive_job PRIVATE src)
        target_link_libraries(test_archive_job PRIVATE
            Qt6::Core Qt6::Gui Qt6::Test)
        add_test(NAME ArchiveJob COMMAND test_archive_job)

        add_executable(test_file_splitter tests/test_file_splitter.cpp
            src/engine/FileSplitter.cpp)
        target_include_directories(test_file_splitter PRIVATE src)
        target_link_libraries(test_file_splitter PRIVATE
            Qt6::Core Qt6::Test)
        add_test(NAME FileSplitter COMMAND test_file_splitter)

        add_executable(test_file_scanner tests/test_file_scanner.cpp
            src/engine/FileScanner.cpp
            src/engine/SltParser.cpp
            src/engine/SevenZ.cpp
            src/app/AppSettings.cpp)
        target_include_directories(test_file_scanner PRIVATE src)
        target_link_libraries(test_file_scanner PRIVATE
            Qt6::Core Qt6::Gui Qt6::Test)
        add_test(NAME FileScanner COMMAND test_file_scanner)

        # Menu integrity: catches "declared a QAction but never created or
        # never put on a menu", which compiles fine and can crash on open.
        set(APP_SOURCES ${SOURCES})
        list(REMOVE_ITEM APP_SOURCES src/main.cpp)
        add_executable(test_menu_actions tests/test_menu_actions.cpp ${APP_SOURCES})
        target_include_directories(test_menu_actions PRIVATE src)
        target_link_libraries(test_menu_actions PRIVATE
            Qt6::Core Qt6::Gui Qt6::Widgets Qt6::Concurrent Qt6::Test)
        add_test(NAME MenuActions COMMAND test_menu_actions)
        set_tests_properties(MenuActions PROPERTIES
            ENVIRONMENT "QT_QPA_PLATFORM=offscreen")
    endif()
endif()

# ---------------------------------------------------------------------------
# Translations: English is the source language, Chinese is the translation.
# ---------------------------------------------------------------------------
if(Qt6LinguistTools_FOUND)
    set(TS_FILES i18n/7zipShell_zh_CN.ts)
    qt_add_translations(7zipShell TS_FILES ${TS_FILES}
        SOURCES ${SOURCES}
        UPDATE_TRANSLATIONS OFF
        EMBED_TRANSLATIONS)
endif()

install(TARGETS 7zipShell RUNTIME DESTINATION bin)

install(FILES packaging/7zipShell.desktop
        DESTINATION share/applications)
install(FILES resources/7zipshell.svg
        DESTINATION share/icons/hicolor/scalable/apps
        RENAME 7zipShell.svg)

# Ship the translation catalog next to the binary as a fallback for the
# embedded copy (":/i18n").
if(Qt6LinguistTools_FOUND)
    install(FILES ${CMAKE_BINARY_DIR}/7zipShell_zh_CN.qm
            DESTINATION share/7zipShell/i18n
            OPTIONAL)
endif()

# File-manager integration (Nautilus / Dolphin context menus).  Kept as a
# self-contained tree so the installer can locate its assets relative to
# itself, e.g. prefix/share/7zipShell/packaging/.
install(PROGRAMS packaging/install-file-manager-integration.sh
        DESTINATION share/7zipShell/packaging)
install(DIRECTORY packaging/integration
        DESTINATION share/7zipShell/packaging)
