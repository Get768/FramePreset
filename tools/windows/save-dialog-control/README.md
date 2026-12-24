# Save dialog cancellation control

This test-only branch compares the Windows Save dialog against the exact FramePreset Rust 0.1.7 cancellation test. It does not build an installer or change the preview or default branch.

The independent program calls [GetSaveFileNameW](https://learn.microsoft.com/windows/win32/api/commdlg/nf-commdlg-getsavefilenamew) with the same options as the application test. On [CDN_INITDONE](https://learn.microsoft.com/windows/win32/dlgbox/cdn-initdone), it verifies that the modal window belongs to its own process and posts only the normal Cancel command to that window. It does not click other windows or send keyboard input. The application lane uses the existing exact test patch and invokes the named test once in each application case.

The Windows-hosted runner uses fresh isolated Temp and LocalAppData paths for the no-dialog negative case and each of the four dialog cases. After the negative case, the sequence is stock, application, application, stock. The test only recognizes absence of a footprint in both cases or an identical, empty `Microsoft\Windows\Caches` folder created in all four dialog cases and absent in the no-dialog control. It reports bounded types, attributes and sizes for any entries in that exact directory, not their names or contents. Anything unclassified still fails. Temporary synthetic files are checked and no arbitrary files are cleaned up.

The runner does not request elevation or change permissions. A runner token with the Administrators role already enabled is not an ordinary-user test. This lane does not verify selecting an output through the actual dialog, a shipped executable, real game/user files, or behavior outside the hosted Windows image.
