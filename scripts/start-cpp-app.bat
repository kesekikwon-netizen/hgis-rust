@echo off
setlocal
set "ROOT=%~dp0.."
for %%I in ("%ROOT%") do set "ROOT=%%~fI"
set "APP_DIR=%ROOT%\build\Release"
set "APP_EXE=%APP_DIR%\ka-hgis.exe"
set "PATH=C:\OSGeo4W\apps\Qt6\bin;C:\OSGeo4W\apps\qgis-dev\bin;C:\OSGeo4W\apps\gdal-dev\bin;C:\OSGeo4W\bin;%PATH%"
set "QT_PLUGIN_PATH=C:\OSGeo4W\apps\Qt6\plugins;C:\OSGeo4W\apps\qgis-dev\qtplugins"
if not exist "%APP_EXE%" (
    echo [ERROR] C++ Strata executable not found: "%APP_EXE%"
    exit /b 1
)
cd /d "%APP_DIR%"
start "" "%APP_EXE%"
endlocal
