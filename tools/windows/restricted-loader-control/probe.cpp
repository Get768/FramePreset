#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cwchar>
extern "C" __declspec(dllimport) unsigned framepreset_loader_probe();
int wmain(int argc, wchar_t** argv) {
    if (framepreset_loader_probe() != 73 || argc != 5 || std::wcscmp(argv[3], L"-logFile") != 0) return 2;
    HANDLE file = CreateFileW(argv[4], GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return static_cast<int>(0x10000u | (GetLastError() & 0xFFFFu));
    constexpr char marker[] = "FRAMEPRESET_ADJACENT_DLL_CONTROL\n";
    DWORD bytes = 0;
    const auto ok = WriteFile(file, marker, sizeof(marker) - 1, &bytes, nullptr);
    CloseHandle(file);
    return ok && bytes == sizeof(marker) - 1 ? 0 : 4;
}
