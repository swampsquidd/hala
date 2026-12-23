# Floor proof

This sheet shows what stock Servo `0.9.0` really used on one Windows PC, and how to check or dispute it. **The 2 MB / 2 MiB goal is not met, and neither is the 50 MB / 50 MiB interim bar.**

These are observed results for the settings listed. They do not prove that no other setting or engine change could go lower.

## Measured so far

| Workload | pWS | Commit | Threads | Result |
|---|---:|---:|---:|---|
| Baseline, `about:blank` (`V01-run1`) | 80.42 MiB | 125.68 MiB | 65 | Measured |
| Tuned idle, `-y 1 --zealous-gc --temporary-storage`, `about:blank` | 79.14 MiB | 123.56 MiB | 66 | Measured |
| YouTube watch page, desktop, experimental flag + Firefox user agent | 719.89 MiB | 836.78 MiB | 128 | Interface renders; **video fails** (no MSE) |

- The raw baseline data, including GPU memory, is in `HalaBrowser/staging/V01-run1/` in the repository. A second run is in `V01-run2/`.
- The tuned and YouTube rows were recorded by hand. No raw capture for them is in the repository, so re-run them before relying on them.
- The tuned result is a single run, only slightly below the baseline. Results vary between runs, so do not read it as a proven saving.

### Tuned idle against the targets

| Target | Bytes | Gap | Status |
|---|---:|---:|---|
| Moonshot 2 MB | 2,000,000 | ~41.49× | **FAIL** |
| Moonshot 2 MiB | 2,097,152 | ~39.57× | **FAIL** |
| Interim 50 MB | 50,000,000 | ~1.66× | **FAIL** |
| Interim 50 MiB | 52,428,800 | ~1.58× | **FAIL** |

Ratios are calculated from the rounded 79.14 MiB value.

## Still to be measured

| Item | Result |
|---|---|
| Launch-to-window proxy (not true first paint) | [pending — run Prove-Floor.ps1] |
| Idle CPU, system and single core | [pending — run Prove-Floor.ps1] |
| `compat` profile on `about:blank` | [pending — run Prove-Floor.ps1] |
| Local new-tab page | [pending — run Prove-Floor.ps1] |
| Loaded modules and media DLLs | [pending — run Prove-Floor.ps1] |
| Engine folder size by file type | [pending — run Prove-Floor.ps1] |
| Zip size | [pending — run Package-Alpha.ps1] |

## Run it yourself

1. Use 64-bit Windows PowerShell 5.1. Close heavy programs and keep the PC plugged in.
2. Get the engine: use the release zip, or place it as described in [README.md](README.md).
3. Check the engine version. It should report Servo `0.9.0`: `.\engine\HalaEngine.exe --version`
4. Preview the runs. Nothing starts:

   ```powershell
   # Cloned repo
   powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Prove-Floor.ps1 -RunMatrix -DryRun
   # Unzipped release
   powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\tools\Prove-Floor.ps1 -RunMatrix -DryRun
   ```

5. Run the same command without `-DryRun`. Browser windows open one after another; leave them alone, and check that each page renders.
6. Optional: add `-HeavyUrl "https://www.youtube.com/watch?v=<id>"`. Keep the quotes.
7. Read `floor-proof.md` and `floor-proof.json` in `release\floor-proof\` (repo) or `floor-proof\` (zip).

## How it is scored

- Targets are compared with the exact bytes of the whole process tree. Engine-only figures are listed separately.
- CPU private memory, commit and GPU memory are never added together.
- A run that crashes, shows no window, hangs or loses a counter is `ERROR`. It is never a `PASS`.
- Module sizes are mapped address space, not private RAM.
- Peaks cover the sampling window, not startup.
- The script cannot tell whether a page rendered correctly. You have to look.

## Dispute a number

Open an issue with your `floor-proof.json`, your GPU model and driver version, and what you saw on screen. The script removes user-profile paths and the computer name, but read the file before you share it. A `-HeavyUrl` address is saved as you typed it.
