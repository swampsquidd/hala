# Floor proof

This sheet shows what stock Servo `0.9.0` really used on one Windows PC, and how to check or dispute it. **The 2 MB / 2 MiB goal is not met, and neither is the 50 MB / 50 MiB interim bar.**

These are observed results for the settings listed. They do not prove that no other setting or engine change could go lower.

## Historical baseline: 23 December 2026

Servo `0.9.0-e6a7c8e27`, measured with the earlier PowerShell scripts.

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

## Newer run: 24 December 2026

Measured with `hala prove-floor --run-matrix` (15 s warmup, 5 s sampling) and the same engine, Servo `0.9.0-e6a7c8e27`. All four runs miss every memory target.

| Run | pWS | Commit | GPU committed | Threads | Launch to window (proxy) | CPU, system | CPU, one core |
|---|---:|---:|---:|---:|---:|---:|---:|
| `baseline` | 78.14 MiB | 121.50 MiB | 38.05 MiB | 66 | 211 ms | 0.039% | 0.312% |
| `lean` | 78.38 MiB | 122.07 MiB | 38.02 MiB | 64 | 63 ms | 0.195% | 1.562% |
| `compat` | 78.91 MiB | 122.38 MiB | 38.02 MiB | 67 | 64 ms | 0.117% | 0.937% |
| `local-newtab` | 93.13 MiB | 175.71 MiB | 80.35 MiB | 66 | 66 ms | 0.039% | 0.312% |

- `lean` used no less memory than `baseline` here.
- The launch time is when the window appears, not the first painted frame. The first start is slower than the ones after it.
- Each run loaded 171 modules: 88 from the engine folder, 67 of them media libraries.
- The engine folder holds 278.36 MiB: DLLs 168.28 MiB, `HalaEngine.exe` 107.31 MiB, other files 2.77 MiB.
- The zip is about 100.8 MiB.

The tool now reads the counters directly from Windows instead of through WMI. For the same process, both gave identical bytes for pWS, commit and GPU memory, and the same thread count.
## Run it yourself

1. Use Windows 10 22H2 or newer. Close heavy programs and keep the PC plugged in.
2. Get the engine: use the release zip, or place it as described in [README.md](README.md).
3. Check the engine version. It should report Servo `0.9.0`: `.\engine\HalaEngine.exe --version`
4. Preview the runs. Nothing starts:

   ```powershell
   # Cloned repo
   .\target\release\hala.exe prove-floor --run-matrix --dry-run
   # Unzipped release
   .\hala.exe prove-floor --run-matrix --dry-run
   ```

5. Run the same command without `--dry-run`. Browser windows open one after another; leave them alone, and check that each page renders.
6. Optional: add `--heavy-url "https://www.youtube.com/watch?v=<id>"`. Keep the quotes.
7. Read `floor-proof.md` and `floor-proof.json` in `release\floor-proof\` (repo) or `floor-proof\` (zip).

## How it is scored

- Targets are compared with the exact bytes of the whole process tree. Engine-only figures are listed separately.
- CPU private memory, commit and GPU memory are never added together.
- A run that crashes, shows no window, hangs or loses a counter is `ERROR`. It is never a `PASS`.
- Module sizes are mapped address space, not private RAM.
- Peaks cover the sampling window, not startup.
- The tool cannot tell whether a page rendered correctly. You have to look.

## Dispute a number

Open an issue with your `floor-proof.json`, your GPU model and driver version, and what you saw on screen. The tool removes user-profile paths and the computer name, but read the file before you share it. A `--heavy-url` address is saved as you typed it.
