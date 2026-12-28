# Native 10k input-to-captured-pixel matrix

Exact implementation commit `a35ed7fbef18c63d6d72f885b8de30749253f384` (clean at measurement start); release binary SHA-256 `821e72bc2894312e4f2e80c0ff166f11661d3a7e707b8d85968e955076af5340`. Command: `python3 tools/input_latency_matrix.py --output target/input-latency-matrix-a35`; exit code 0. 24 runs, 288/288 samples measured, 0 missed.

| viewport | scale | state | samples | missed | p50 ms | p95 ms | p99 ms | min ms | max ms | mean ms | input bracket p50/max ms |
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 800×600 | 1 | cold | 36/36 | 0 | 52.661 | 84.742 | 85.890 | 36.402 | 86.316 | 56.969 | 1.740/12.945 |
| 800×600 | 1 | warm | 36/36 | 0 | 51.040 | 69.679 | 82.604 | 34.009 | 88.173 | 53.588 | 2.388/7.724 |
| 1280×800 | 1 | cold | 36/36 | 0 | 77.567 | 125.356 | 142.382 | 44.360 | 151.392 | 80.635 | 1.855/8.722 |
| 1280×800 | 1 | warm | 36/36 | 0 | 66.992 | 84.821 | 95.911 | 45.580 | 96.872 | 69.480 | 2.415/10.629 |
| 1920×1080 | 1 | cold | 36/36 | 0 | 84.166 | 129.537 | 143.878 | 48.017 | 150.270 | 85.540 | 2.587/6.842 |
| 1920×1080 | 1 | warm | 36/36 | 0 | 77.926 | 112.726 | 148.358 | 51.627 | 155.564 | 81.784 | 2.455/4.505 |
| 1280×800 | 2 | cold | 36/36 | 0 | 95.489 | 126.616 | 135.702 | 55.234 | 139.611 | 96.904 | 1.754/4.266 |
| 1280×800 | 2 | warm | 36/36 | 0 | 89.880 | 126.146 | 136.494 | 64.316 | 141.141 | 94.721 | 1.954/9.750 |

This is input-to-captured-screen-pixel-change in nested Weston/X11, not compositor presentation time or hardware scanout. Scale 2 is nested Weston logical scale factor 2, not physical HiDPI hardware.
