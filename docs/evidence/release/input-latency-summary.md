# 10k native input-to-captured-pixel latency matrix

Implementation commit recorded by the harness: `dc27431098a571a59af49446ad38b74a2322b498`; git dirty at launch: `False`.
Release binary SHA-256: `d532708c1896b42e17e632f44c3a27e0c5cf16c050c778efc997f8c61af3fe48`.

Method: real release GPUI binary in nested Weston/X11, synthetic 10,000-asset library, progressive query `bench-000000` (12 keys per run), three cold and three warm repetitions per viewport. Persistent xdotool injects `key --delay 0`; the midpoint of write/acknowledgement brackets input time. ffmpeg x11grab records the search-input crop and the first glyph-like frame-to-frame RGB diff after input is the paint observation.

This is **input-to-captured-screen-pixel-change** in an instrumented nested compositor. It is not a compositor presentation timestamp, hardware scanout timestamp, or literal display dropped-frame measurement. The scale-2 row is nested Weston logical 1280×800 scaled to 2560×1600 physical pixels, not physical HiDPI hardware.

| viewport | scale | state | samples | missed | p50 ms | p95 ms | p99 ms | min ms | max ms | mean ms | input bracket p50/max ms |
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 800×600 | 1 | cold | 36/36 | 0 | 52.427 | 74.074 | 92.774 | 33.206 | 98.535 | 54.978 | 2.563/14.255 |
| 800×600 | 1 | warm | 36/36 | 0 | 48.310 | 58.655 | 73.873 | 33.516 | 81.920 | 49.421 | 1.692/18.311 |
| 1280×800 | 1 | cold | 36/36 | 0 | 67.260 | 106.122 | 111.558 | 42.620 | 114.024 | 70.785 | 2.222/4.701 |
| 1280×800 | 1 | warm | 36/36 | 0 | 64.648 | 84.684 | 96.468 | 43.458 | 96.807 | 66.807 | 2.135/4.499 |
| 1920×1080 | 1 | cold | 36/36 | 0 | 78.930 | 118.732 | 126.923 | 49.307 | 131.219 | 83.052 | 1.664/5.241 |
| 1920×1080 | 1 | warm | 36/36 | 0 | 84.391 | 111.130 | 128.993 | 55.598 | 135.002 | 84.335 | 2.056/4.547 |
| 1280×800 | 2 | cold | 36/36 | 0 | 89.171 | 142.974 | 191.010 | 55.192 | 200.433 | 94.627 | 2.028/12.485 |
| 1280×800 | 2 | warm | 36/36 | 0 | 89.937 | 137.676 | 145.779 | 54.695 | 146.914 | 94.214 | 1.999/3.768 |

| viewport | scale | state | repetition | measured | p50 ms | p95 ms | p99 ms | max ms | effective capture fps |
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 800×600 | 1 | cold | 1 | 12/12 | 50.705 | 76.208 | 80.902 | 82.075 | 124.161 |
| 800×600 | 1 | cold | 2 | 12/12 | 57.840 | 60.037 | 60.800 | 60.991 | 124.154 |
| 800×600 | 1 | cold | 3 | 12/12 | 54.053 | 79.435 | 94.715 | 98.535 | 124.222 |
| 800×600 | 1 | warm | 1 | 12/12 | 46.456 | 69.275 | 79.391 | 81.920 | 124.193 |
| 800×600 | 1 | warm | 2 | 12/12 | 50.575 | 58.513 | 58.554 | 58.564 | 124.171 |
| 800×600 | 1 | warm | 3 | 12/12 | 47.624 | 50.722 | 50.864 | 50.899 | 124.196 |
| 1280×800 | 1 | cold | 1 | 12/12 | 70.654 | 109.521 | 113.123 | 114.024 | 124.184 |
| 1280×800 | 1 | cold | 2 | 12/12 | 64.941 | 90.771 | 103.737 | 106.978 | 124.166 |
| 1280×800 | 1 | cold | 3 | 12/12 | 67.025 | 90.195 | 102.446 | 105.509 | 124.214 |
| 1280×800 | 1 | warm | 1 | 12/12 | 67.211 | 96.274 | 96.700 | 96.807 | 124.185 |
| 1280×800 | 1 | warm | 2 | 12/12 | 64.823 | 80.548 | 80.882 | 80.966 | 124.005 |
| 1280×800 | 1 | warm | 3 | 12/12 | 64.183 | 74.213 | 75.103 | 75.325 | 124.200 |
| 1920×1080 | 1 | cold | 1 | 12/12 | 73.665 | 100.985 | 111.839 | 114.553 | 124.152 |
| 1920×1080 | 1 | cold | 2 | 12/12 | 79.816 | 111.102 | 117.376 | 118.945 | 124.201 |
| 1920×1080 | 1 | cold | 3 | 12/12 | 85.271 | 124.312 | 129.838 | 131.219 | 124.216 |
| 1920×1080 | 1 | warm | 1 | 12/12 | 75.828 | 104.699 | 115.207 | 117.834 | 124.171 |
| 1920×1080 | 1 | warm | 2 | 12/12 | 69.410 | 97.553 | 98.374 | 98.579 | 124.249 |
| 1920×1080 | 1 | warm | 3 | 12/12 | 95.531 | 120.644 | 132.130 | 135.002 | 124.252 |
| 1280×800 | 2 | cold | 1 | 12/12 | 85.114 | 163.233 | 192.993 | 200.433 | 123.286 |
| 1280×800 | 2 | cold | 2 | 12/12 | 93.186 | 110.947 | 121.949 | 124.699 | 123.306 |
| 1280×800 | 2 | cold | 3 | 12/12 | 88.499 | 134.213 | 165.650 | 173.509 | 123.432 |
| 1280×800 | 2 | warm | 1 | 12/12 | 92.644 | 123.594 | 133.261 | 135.678 | 123.376 |
| 1280×800 | 2 | warm | 2 | 12/12 | 98.309 | 145.130 | 146.557 | 146.914 | 123.340 |
| 1280×800 | 2 | warm | 3 | 12/12 | 84.104 | 99.932 | 100.428 | 100.552 | 123.325 |

Interpretation boundaries: cold runs include a newly launched app but still wait for API readiness and a short settle period before measurement. Warm runs type and clear `bench` before measurement. Larger viewport/scale rows cost more raster/compositor work; they are not directly comparable as pure application logic cost. The capture itself consumes CPU and the nominal capture quantum is about 8.3 ms at 120 fps, so small differences below that quantum are not meaningful.
