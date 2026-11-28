# Results

Median overhead in ms (click → usable `Float32Array`, minus the Python callback), p90 in parentheses. `memcpy` is one plain copy of the samples in Python: the floor.

## inproc

`Mozilla/5.0 (X11; Ubuntu; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15`

| variant | 64 KB | 1 MB | 4 MB | 16 MB | 64 MB |
|---|---|---|---|---|---|
| *memcpy floor* | 0.00 | 0.01 | 0.05 | 0.19 | 1.56 |
| tauri-json | 0.84 (0.94) | 12.48 (12.73) | 53.01 (53.50) | 309.15 (320.29) | – |
| tauri-raw | 0.15 (0.16) | 0.98 (1.11) | 3.44 (3.72) | 21.47 (22.97) | 289.51 (291.18) |
| tauri-channel | 0.28 (0.34) | 1.10 (1.23) | 3.44 (3.72) | 22.30 (24.30) | 286.07 (289.94) |
| tauri-protocol | 0.12 (0.15) | 0.98 (1.11) | 3.20 (3.70) | 22.26 (23.30) | 291.81 (293.24) |
| rust-ws | 0.09 (0.25) | 0.73 (0.75) | 2.44 (2.69) | 16.93 (17.04) | 74.10 (76.87) |
| rust-http | 0.19 (0.22) | 1.11 (1.36) | 5.43 (5.71) | 48.90 (49.53) | 338.48 (340.34) |
| py-ws | 0.12 (0.13) | 0.86 (0.98) | 2.44 (2.69) | 16.93 (17.06) | 81.47 (83.50) |
| py-ws-json | 0.78 (0.84) | 12.47 (12.72) | 50.74 (51.21) | 219.11 (221.31) | – |
| py-http | 0.20 (0.25) | 1.11 (1.48) | 5.39 (5.71) | 47.96 (48.95) | 330.32 (331.68) |
| py-http-json | 0.96 (1.03) | 12.10 (12.47) | 53.42 (54.57) | 309.00 (312.23) | – |

Stages at 4 MB (medians, ms): request→callback, callback, callback→send (framing, sidecar hop, serialization), send→received, decode.

| variant | req | callback | frame | transfer | decode |
|---|---|---|---|---|---|
| tauri-json | 1.57 | 0.24 | 17.58 | 33.63 | 0.00 |
| tauri-raw | 1.46 | 0.06 | 0.10 | 1.98 | 0.00 |
| tauri-channel | 1.40 | 0.06 | 0.09 | 2.01 | 0.00 |
| tauri-protocol | 1.45 | 0.05 | 0.09 | 2.00 | 0.00 |
| rust-ws | 1.48 | 0.06 | 0.09 | 1.10 | 0.00 |
| rust-http | 1.55 | 0.06 | 0.10 | 3.77 | 0.00 |
| py-ws | 1.14 | 0.06 | 0.13 | 0.94 | 0.00 |
| py-ws-json | 1.46 | 0.27 | 16.04 | 32.95 | 0.00 |
| py-http | 1.39 | 0.10 | 0.04 | 3.86 | 0.00 |
| py-http-json | 1.71 | 0.19 | 15.85 | 35.17 | 0.00 |

## sidecar-socket

`Mozilla/5.0 (X11; Ubuntu; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15`

| variant | 64 KB | 1 MB | 4 MB | 16 MB | 64 MB |
|---|---|---|---|---|---|
| *memcpy floor* | 0.00 | 0.01 | 0.05 | 0.20 | 1.45 |
| tauri-json | 0.87 (1.03) | 12.47 (12.85) | 52.99 (53.78) | 309.12 (314.70) | – |
| tauri-raw | 0.15 (0.31) | 0.98 (1.36) | 3.44 (3.71) | 23.11 (25.17) | 291.81 (293.47) |
| tauri-channel | 0.31 (0.53) | 1.11 (1.25) | 3.68 (4.19) | 23.23 (24.77) | 286.26 (292.93) |
| tauri-protocol | 0.12 (0.28) | 0.98 (1.36) | 3.43 (3.93) | 24.09 (25.16) | 292.89 (296.36) |
| rust-ws | 0.12 (0.28) | 0.85 (1.11) | 2.68 (2.93) | 16.95 (17.96) | 78.83 (81.29) |
| rust-http | 0.20 (0.35) | 1.23 (1.37) | 5.67 (5.92) | 49.88 (50.57) | 342.29 (342.74) |
| py-ws | 0.12 (0.12) | 0.85 (0.98) | 2.44 (2.72) | 16.99 (18.64) | 81.04 (84.91) |
| py-ws-json | 0.78 (0.84) | 12.35 (12.85) | 50.47 (51.00) | 219.12 (225.11) | – |
| py-http | 0.22 (0.31) | 1.11 (1.23) | 5.19 (5.72) | 47.93 (48.58) | 329.99 (330.48) |
| py-http-json | 0.94 (1.10) | 12.23 (12.62) | 53.80 (54.57) | 310.02 (311.12) | – |

Stages at 4 MB (medians, ms): request→callback, callback, callback→send (framing, sidecar hop, serialization), send→received, decode.

| variant | req | callback | frame | transfer | decode |
|---|---|---|---|---|---|
| tauri-json | 1.76 | 0.25 | 17.71 | 33.40 | 0.00 |
| tauri-raw | 1.34 | 0.06 | 0.20 | 1.75 | 0.00 |
| tauri-channel | 1.36 | 0.06 | 0.27 | 2.06 | 0.00 |
| tauri-protocol | 1.37 | 0.06 | 0.21 | 1.81 | 0.00 |
| rust-ws | 1.36 | 0.06 | 0.25 | 0.91 | 0.00 |
| rust-http | 1.61 | 0.08 | 0.29 | 3.88 | 0.00 |
| py-ws | 1.44 | 0.06 | 0.14 | 0.89 | 0.00 |
| py-ws-json | 1.52 | 0.26 | 16.07 | 32.31 | 0.00 |
| py-http | 1.49 | 0.06 | 0.02 | 3.66 | 0.00 |
| py-http-json | 1.99 | 0.20 | 15.99 | 35.55 | 0.00 |

## sidecar-shm

`Mozilla/5.0 (X11; Ubuntu; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15`

| variant | 64 KB | 1 MB | 4 MB | 16 MB | 64 MB |
|---|---|---|---|---|---|
| *memcpy floor* | 0.00 | 0.01 | 0.05 | 0.20 | 1.55 |
| tauri-json | 0.90 (0.94) | 12.47 (12.74) | 52.75 (53.49) | 309.18 (317.50) | – |
| tauri-raw | 0.15 (0.22) | 0.98 (1.11) | 3.44 (3.70) | 23.09 (24.11) | 293.11 (297.78) |
| tauri-channel | 0.31 (0.53) | 1.11 (1.38) | 3.66 (3.90) | 23.11 (25.27) | 290.89 (295.90) |
| tauri-protocol | 0.12 (0.29) | 0.98 (1.12) | 3.43 (3.93) | 23.03 (23.99) | 294.91 (299.86) |
| rust-ws | 0.12 (0.16) | 0.98 (1.11) | 2.66 (2.71) | 16.90 (17.92) | 80.80 (83.93) |
| rust-http | 0.22 (0.32) | 1.17 (1.36) | 5.65 (5.95) | 49.00 (49.96) | 343.22 (344.28) |
| py-ws | 0.12 (0.15) | 0.85 (0.98) | 2.65 (2.70) | 17.00 (18.44) | 82.33 (86.02) |
| py-ws-json | 0.78 (0.81) | 12.35 (12.49) | 50.74 (51.27) | 221.08 (223.28) | – |
| py-http | 0.19 (0.25) | 1.23 (1.36) | 5.16 (5.46) | 47.02 (48.60) | 330.28 (332.21) |
| py-http-json | 0.90 (0.97) | 12.10 (12.49) | 53.80 (54.77) | 309.99 (317.25) | – |

Stages at 4 MB (medians, ms): request→callback, callback, callback→send (framing, sidecar hop, serialization), send→received, decode.

| variant | req | callback | frame | transfer | decode |
|---|---|---|---|---|---|
| tauri-json | 1.86 | 0.25 | 17.43 | 33.65 | 0.00 |
| tauri-raw | 1.42 | 0.06 | 0.15 | 1.81 | 0.00 |
| tauri-channel | 1.50 | 0.06 | 0.15 | 1.92 | 0.00 |
| tauri-protocol | 1.43 | 0.05 | 0.15 | 1.70 | 0.00 |
| rust-ws | 1.53 | 0.10 | 0.19 | 0.97 | 0.00 |
| rust-http | 1.63 | 0.07 | 0.18 | 3.90 | 0.00 |
| py-ws | 1.46 | 0.06 | 0.13 | 0.93 | 0.00 |
| py-ws-json | 1.58 | 0.27 | 15.92 | 32.78 | 0.00 |
| py-http | 1.41 | 0.07 | 0.03 | 3.51 | 0.00 |
| py-http-json | 1.90 | 0.21 | 15.85 | 35.55 | 0.00 |

## browser-chrome

`Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/155.0.0.0 Safari/537.36`

| variant | 64 KB | 1 MB | 4 MB | 16 MB | 64 MB |
|---|---|---|---|---|---|
| *memcpy floor* | 0.00 | 0.01 | 0.05 | 0.21 | 1.55 |
| py-ws | 0.06 (0.07) | 0.36 (0.90) | 1.27 (1.70) | 5.02 (5.85) | 39.83 (41.68) |
| py-ws-json | 0.68 (0.75) | 10.98 (11.24) | 42.47 (44.06) | 192.99 (199.97) | – |
| py-http | 0.32 (0.38) | 0.96 (1.48) | 2.84 (3.92) | 9.41 (10.12) | 36.30 (40.28) |
| py-http-json | 0.96 (1.13) | 11.58 (12.09) | 45.61 (46.76) | 198.54 (201.75) | – |

Stages at 4 MB (medians, ms): request→callback, callback, callback→send (framing, sidecar hop, serialization), send→received, decode.

| variant | req | callback | frame | transfer | decode |
|---|---|---|---|---|---|
| py-ws | -0.03 | 0.05 | 0.13 | 1.03 | 0.00 |
| py-ws-json | 0.06 | 0.14 | 15.92 | 25.61 | 0.70 |
| py-http | 0.12 | 0.06 | 0.03 | 2.59 | 0.00 |
| py-http-json | 0.44 | 0.16 | 16.00 | 27.94 | 0.70 |
