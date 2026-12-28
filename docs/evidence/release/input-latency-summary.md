# 10k native input-to-captured-pixel latency matrix

Implementation commit recorded by the harness: `eaa2c250a0dcb64e9a756fd75c233e12b0ae9e75`; git dirty at launch: `False`.
Release binary SHA-256: `ecd470c3e9db1836f9bbfbcd6b8097aa9ab8f4364e94e151b6809aafe8374100`.

Method: real release GPUI binary in nested Weston/X11, synthetic 10,000-asset library, progressive query `bench-000000` (12 keys per run), three cold and three warm repetitions per viewport. Persistent xdotool injects `key --delay 0`; the midpoint of write/acknowledgement brackets input time. ffmpeg x11grab records the search-input crop and the first glyph-like frame-to-frame RGB diff after input is the paint observation.

This is **input-to-captured-screen-pixel-change** in an instrumented nested compositor. It is not a compositor presentation timestamp, hardware scanout timestamp, or literal display dropped-frame measurement. The scale-2 row is nested Weston logical 1280×800 scaled to 2560×1600 physical pixels, not physical HiDPI hardware.

| viewport | scale | state | samples | missed | p50 ms | p95 ms | p99 ms | min ms | max ms | mean ms | input bracket p50/max ms |
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 800×600 | 1 | cold | 36/36 | 0 | 54.022 | 80.273 | 83.705 | 36.384 | 85.040 | 56.811 | 1.794/13.475 |
| 800×600 | 1 | warm | 36/36 | 0 | 52.242 | 70.581 | 80.082 | 34.373 | 81.805 | 53.046 | 1.762/6.788 |
| 1280×800 | 1 | cold | 36/36 | 0 | 79.596 | 130.347 | 173.405 | 49.675 | 195.357 | 91.165 | 1.865/15.453 |
| 1280×800 | 1 | warm | 36/36 | 0 | 66.139 | 95.664 | 116.222 | 43.494 | 126.999 | 70.443 | 2.215/4.529 |
| 1920×1080 | 1 | cold | 36/36 | 0 | 77.526 | 115.397 | 122.497 | 46.238 | 125.388 | 79.683 | 2.415/15.536 |
| 1920×1080 | 1 | warm | 36/36 | 0 | 72.466 | 113.121 | 114.761 | 52.442 | 114.852 | 77.615 | 2.466/4.967 |
| 1280×800 | 2 | cold | 36/36 | 0 | 94.121 | 151.715 | 163.871 | 59.995 | 165.746 | 95.186 | 1.979/6.018 |
| 1280×800 | 2 | warm | 36/36 | 0 | 84.002 | 105.966 | 111.780 | 62.034 | 112.576 | 84.801 | 2.904/13.985 |

| viewport | scale | state | repetition | measured | p50 ms | p95 ms | p99 ms | max ms | effective capture fps |
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 800×600 | 1 | cold | 1 | 12/12 | 61.632 | 76.467 | 83.325 | 85.040 | 124.177 |
| 800×600 | 1 | cold | 2 | 12/12 | 57.754 | 80.528 | 81.086 | 81.226 | 123.942 |
| 800×600 | 1 | cold | 3 | 12/12 | 49.707 | 65.354 | 72.238 | 73.959 | 124.222 |
| 800×600 | 1 | warm | 1 | 12/12 | 51.045 | 69.261 | 79.296 | 81.805 | 124.215 |
| 800×600 | 1 | warm | 2 | 12/12 | 52.791 | 63.364 | 65.818 | 66.432 | 124.175 |
| 800×600 | 1 | warm | 3 | 12/12 | 53.156 | 72.261 | 75.958 | 76.882 | 124.171 |
| 1280×800 | 1 | cold | 1 | 12/12 | 77.008 | 99.985 | 118.977 | 123.725 | 124.197 |
| 1280×800 | 1 | cold | 2 | 12/12 | 79.380 | 109.595 | 114.623 | 115.880 | 124.258 |
| 1280×800 | 1 | cold | 3 | 12/12 | 113.546 | 160.862 | 188.458 | 195.357 | 124.195 |
| 1280×800 | 1 | warm | 1 | 12/12 | 64.150 | 91.782 | 92.329 | 92.466 | 124.195 |
| 1280×800 | 1 | warm | 2 | 12/12 | 66.107 | 99.135 | 121.426 | 126.999 | 124.184 |
| 1280×800 | 1 | warm | 3 | 12/12 | 68.513 | 95.809 | 96.127 | 96.207 | 124.209 |
| 1920×1080 | 1 | cold | 1 | 12/12 | 76.386 | 100.597 | 111.975 | 114.820 | 124.182 |
| 1920×1080 | 1 | cold | 2 | 12/12 | 78.996 | 112.237 | 122.758 | 125.388 | 124.193 |
| 1920×1080 | 1 | cold | 3 | 12/12 | 76.316 | 113.577 | 116.419 | 117.129 | 124.165 |
| 1920×1080 | 1 | warm | 1 | 12/12 | 74.767 | 114.710 | 114.824 | 114.852 | 124.168 |
| 1920×1080 | 1 | warm | 2 | 12/12 | 72.466 | 91.894 | 99.421 | 101.303 | 124.180 |
| 1920×1080 | 1 | warm | 3 | 12/12 | 68.439 | 91.933 | 96.270 | 97.354 | 124.217 |
| 1280×800 | 2 | cold | 1 | 12/12 | 94.349 | 121.788 | 143.416 | 148.823 | 123.267 |
| 1280×800 | 2 | cold | 2 | 12/12 | 90.205 | 116.076 | 123.207 | 124.990 | 123.304 |
| 1280×800 | 2 | cold | 3 | 12/12 | 92.488 | 162.800 | 165.157 | 165.746 | 123.300 |
| 1280×800 | 2 | warm | 1 | 12/12 | 87.236 | 103.913 | 104.399 | 104.521 | 123.321 |
| 1280×800 | 2 | warm | 2 | 12/12 | 83.584 | 105.444 | 109.330 | 110.301 | 123.332 |
| 1280×800 | 2 | warm | 3 | 12/12 | 81.579 | 101.634 | 110.388 | 112.576 | 123.414 |

Interpretation boundaries: cold runs include a newly launched app but still wait for API readiness and a short settle period before measurement. Warm runs type and clear `bench` before measurement. Larger viewport/scale rows cost more raster/compositor work; they are not directly comparable as pure application logic cost. The capture itself consumes CPU and the nominal capture quantum is about 8.3 ms at 120 fps, so small differences below that quantum are not meaningful.
