# What FramePreset detects

Inventory and discovery are read-only. They never launch the game or its
executables. Results stay local. An empty field means the measurement is
unavailable, not zero. To refresh hardware details, run the inventory again
from the app. If policy disables PowerShell or WMI, FramePreset does not change
those permissions.

## Windows hardware sources and limits

- **CIM/WMI:** CPU model, cores, logical processors, maximum clock reported by
  Windows, and L2/L3 cache; GPU model and driver version; display mode reported
  by the adapter; RAM capacity and configured speed per module; and storage
  model, capacity, media type, and bus. The stated CPU clock is not the current
  boost clock. The RAM clock is the SMBIOS value. Storage details can be
  unavailable.
- **DXGI:** `IDXGIFactory1::EnumAdapters1` and `IDXGIAdapter1::GetDesc1` report
  dedicated and shareable system memory separately, in GiB. These are capacity
  figures, not current VRAM usage. An integrated GPU may show little dedicated
  memory. FramePreset does not infer a dual-channel configuration from the
  number of modules. This inventory does not identify memory timings, GPU
  microarchitecture, or individual physical monitors.
- **Win32:** `GlobalMemoryStatusEx` supplies available and total physical memory;
  in-use RAM is total minus available. `GetSystemTimes` supplies CPU usage
  between two samples. The first CPU sample has no percentage. On systems with
  more than 64 logical processors, this API may cover only the calling thread's
  primary processor group, not the entire system.
- **Optional hardware sensors:** If you already run Libre Hardware Monitor or
  Open Hardware Monitor with its WMI provider, FramePreset can read
  unambiguously labeled CPU package or GPU core temperature, GPU core load,
  and used GPU memory. The app polls the provider in the background no more
  than once every 12 seconds and does not display stale values. It does not
  combine ambiguous values from several GPUs. Sensor software and drivers
  are not included.
- **Load hints:** `hardware.pressure_hints([(monotonic_seconds, sample), ...])`
  reports sustained pressure on CPU, GPU, and RAM. It requires at least ten
  seconds of valid samples, with gaps of no more than three seconds for counted
  intervals and the threshold met for at least 80% of the measured time. This
  can guide a before-and-after test. It does not measure a specific game's
  bottleneck or predict an FPS improvement.

Microsoft reference documentation:
[GetSystemTimes](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getsystemtimes),
[GlobalMemoryStatusEx](https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-globalmemorystatusex),
[DXGI_ADAPTER_DESC1](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/ns-dxgi-dxgi_adapter_desc1),
[Win32_PhysicalMemory](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-physicalmemory),
and [MSFT_PhysicalDisk](https://learn.microsoft.com/en-us/windows-hardware/drivers/storage/msft-physicaldisk).

## Game discovery sources

| Source | Scope |
| --- | --- |
| Steam | The usual client directory or its path in HKCU, libraries from `libraryfolders.vdf`, installed `appmanifest_*.acf` entries, and existing `common/<installdir>` directories. |
| Epic Games | The launcher's local ProgramData manifest directory. An `.item` record must name an install location, a title, and a relative launch executable; incomplete installs are skipped. |
| GOG | The GOG games branch in HKLM or a user-selected folder with a local `goggame-*.info` file. |
| Ubisoft | The known Ubisoft Connect installations branch. The folder name is used if a title is absent from the record. |
| EA | Legacy EA Games entries in HKLM. Installations without an entry, including builds using newer formats, can be added manually. |
| Xbox / GDK | The usual XboxGames directory on the system drive or a selected directory. The scanner checks `MicrosoftGame.config` in the game directory or its Content subdirectory. It does not open protected WindowsApps. |
| Manual | Select an installed game's directory or a library. Only the first 64 immediate child directories of a library are considered. Steam library layout also works when selected manually. |

This is compatibility with specific local formats, not a guarantee about every
launcher version. Add nonstandard libraries on other drives manually. The app
does not scan whole drives, network locations, personal documents, or process
memory. Metadata size and traversal limits keep the scan bounded; results may
be partial for large libraries. Permissions, installation layout, and launcher
versions can limit discovery. File markers can identify an engine family but
not its exact version: an Unreal Shipping executable does not distinguish
Unreal Engine 4 from Unreal Engine 5.

A true `Game.protected` value indicates a recognized anti-cheat marker or a known
Steam ID. A false value does **not** show that editing is safe or permitted.
An unknown engine, manually selected folder, or inferred engine is not enough
to enable a preset.

Run the portable module tests with:

```sh
python -B -m unittest -v tests.test_games tests.test_hardware
```

The tests use temporary directories and synthetic fixtures. They cover parsing,
bounds, and calculations; they do not exercise native Windows APIs, real
launcher installs, or live sensor providers.
