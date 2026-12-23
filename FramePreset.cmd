@echo off
setlocal DisableDelayedExpansion
set "PYTHON_MANAGER_AUTOMATIC_INSTALL=false"
set "PYLAUNCHER_ALLOW_INSTALL="
set "PYLAUNCHER_ALWAYS_INSTALL="
pushd "%~dp0" || exit /b 1
if not exist "aethertune\__main__.py" goto broken
where py.exe >nul 2>nul || goto nopy
py -3 -E -s -B -c "import sys,tkinter,struct;sys.exit(0 if sys.version_info[:2] >= (3,11) and struct.calcsize('P') == 8 else 1)" >nul 2>nul || goto nopy
py -3 -E -s -B -m aethertune
set "rc=%ERRORLEVEL%"
if not "%rc%"=="0" pause
popd
exit /b %rc%
:nopy
echo FramePreset needs an installed 64-bit Python 3.11+ with Tcl/Tk and py.exe.
echo No automatic installation. See README.md for manual launch.
pause
popd
exit /b 2
:broken
echo Extract the complete FramePreset ZIP first.
pause
popd
exit /b 3
