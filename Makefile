# Run nmake in the x64 Native Tools Command Prompt for Visual Studio 2022.

MIN=third_party\minhook
FLAGS=/nologo /O2 /MT /W3 /EHsc /std:c++17 /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /DNOMINMAX /Iinclude /Iresources /I$(MIN)\include /I$(MIN)\src
DLL=build\obj\wgc_border_hook.dll
EXE=build\bin\wgc-borderless-win10.exe
DLL_SOURCES=src\border_hook.cpp $(MIN)\src\buffer.c $(MIN)\src\hook.c $(MIN)\src\trampoline.c $(MIN)\src\hde\hde64.c
APP_SOURCES=src\app.cpp src\dialog.cpp src\operations.cpp src\startup_task.cpp src\dwm_hook.cpp src\pdb.cpp

all: $(EXE)

$(DLL): $(DLL_SOURCES) include\hook_contract.h include\pdb_identity.h include\supported_windows.h $(MIN)\include\MinHook.h $(MIN)\src\buffer.h $(MIN)\src\trampoline.h $(MIN)\src\hde\hde64.h $(MIN)\src\hde\pstdint.h $(MIN)\src\hde\table64.h resources\dll.rc resources\version_block.rc resources\version_numbers.h
	if not exist build\obj mkdir build\obj
	rc /nologo /I include /I resources /I . /fo build\obj\dll_version.res resources\dll.rc
	cl $(FLAGS) /LD /Fobuild\obj\ /Fe$(DLL) $(DLL_SOURCES) build\obj\dll_version.res

$(EXE): $(APP_SOURCES) $(DLL) include\dialog.h include\dwm_hook.h include\hook_contract.h include\operations.h include\pdb.h include\pdb_identity.h include\resource_ids.h include\startup_task.h include\supported_windows.h resources\app.rc resources\app.manifest resources\version_block.rc resources\version_numbers.h
	if not exist build\obj mkdir build\obj
	if not exist build\bin mkdir build\bin
	rc /nologo /I include /I resources /I . /fo build\obj\app.res resources\app.rc
	cl $(FLAGS) /Fobuild\obj\ /Fe$(EXE) $(APP_SOURCES) build\obj\app.res /link /SUBSYSTEM:WINDOWS kernel32.lib user32.lib shell32.lib advapi32.lib ole32.lib oleaut32.lib taskschd.lib uuid.lib dbghelp.lib winhttp.lib comctl32.lib

clean:
	if exist build\obj rmdir /s /q build\obj
	if exist build\bin rmdir /s /q build\bin
