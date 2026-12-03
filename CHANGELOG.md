# Changelog

## v0.1.0

### ✨ Features

- validate offline video fixtures ([#2](https://github.com/lhajoosten/stream-io/pull/2)) by [@lhajoosten](https://github.com/lhajoosten)
- add Windows graphics and media API probe ([#4](https://github.com/lhajoosten/stream-io/pull/4)) by [@lhajoosten](https://github.com/lhajoosten)
- score reconciled frame latency bounds ([#5](https://github.com/lhajoosten/stream-io/pull/5)) by [@lhajoosten](https://github.com/lhajoosten)
- render synthetic Windows video workload ([#9](https://github.com/lhajoosten/stream-io/pull/9)) by [@lhajoosten](https://github.com/lhajoosten)
- convert synthetic frames to D3D11 NV12 ([#11](https://github.com/lhajoosten/stream-io/pull/11)) by [@lhajoosten](https://github.com/lhajoosten)
- encode synthetic NV12 with Windows hardware MFT ([#13](https://github.com/lhajoosten/stream-io/pull/13)) by [@lhajoosten](https://github.com/lhajoosten)
- decode synthetic H.264 to Windows decoder surfaces ([#14](https://github.com/lhajoosten/stream-io/pull/14)) by [@lhajoosten](https://github.com/lhajoosten)
- format validated fixture indexes for host handoff ([#17](https://github.com/lhajoosten/stream-io/pull/17)) by [@lhajoosten](https://github.com/lhajoosten)
- accumulate capture IDs and encoded fixture units ([#20](https://github.com/lhajoosten/stream-io/pull/20)) by [@lhajoosten](https://github.com/lhajoosten)
- probe DXGI Desktop Duplication frame metadata ([#22](https://github.com/lhajoosten/stream-io/pull/22)) by [@lhajoosten](https://github.com/lhajoosten)
- generate verified synthetic 60-AU H.264 fixtures ([#26](https://github.com/lhajoosten/stream-io/pull/26)) by [@lhajoosten](https://github.com/lhajoosten)
- gate native pre-EOS decode for a trusted 60-AU fixture ([#28](https://github.com/lhajoosten/stream-io/pull/28)) by [@lhajoosten](https://github.com/lhajoosten)
- check NVIDIA host routing without opening capture ([#54](https://github.com/lhajoosten/stream-io/pull/54)) by [@lhajoosten](https://github.com/lhajoosten)
- pin the approved NVIDIA output during metadata observation ([#56](https://github.com/lhajoosten/stream-io/pull/56)) by [@lhajoosten](https://github.com/lhajoosten)
- add a synthetic Windows CPU presentation reference ([#61](https://github.com/lhajoosten/stream-io/pull/61)) by [@lhajoosten](https://github.com/lhajoosten)
- add an offline laptop controls demo ([#62](https://github.com/lhajoosten/stream-io/pull/62)) by [@lhajoosten](https://github.com/lhajoosten)
- bridge pinned decoder frames to owned CPU pixels ([#64](https://github.com/lhajoosten/stream-io/pull/64)) by [@lhajoosten](https://github.com/lhajoosten)
- preview the final verified synthetic decoder frame ([#70](https://github.com/lhajoosten/stream-io/pull/70)) by [@lhajoosten](https://github.com/lhajoosten)

### 📚 Documentation

- plan Windows hardware video and latency measurement ([#1](https://github.com/lhajoosten/stream-io/pull/1)) by [@lhajoosten](https://github.com/lhajoosten)
- establish autonomous verified PR integration ([#3](https://github.com/lhajoosten/stream-io/pull/3)) by [@lhajoosten](https://github.com/lhajoosten)
- define Rust engine and C++ reference boundary ([#6](https://github.com/lhajoosten/stream-io/pull/6)) by [@lhajoosten](https://github.com/lhajoosten)
- preserve local Windows API probe evidence ([#7](https://github.com/lhajoosten/stream-io/pull/7)) by [@lhajoosten](https://github.com/lhajoosten)
- add project, contribution, ownership and private-source guides ([#32](https://github.com/lhajoosten/stream-io/pull/32)) by [@lhajoosten](https://github.com/lhajoosten)
- document the pinned native decoder test ([#36](https://github.com/lhajoosten/stream-io/pull/36)) by [@lhajoosten](https://github.com/lhajoosten)
- separate laptop controls from native video ([#71](https://github.com/lhajoosten/stream-io/pull/71)) by [@lhajoosten](https://github.com/lhajoosten)
- specify native connection observability ([#91](https://github.com/lhajoosten/stream-io/pull/91)) by [@lhajoosten](https://github.com/lhajoosten)
- document native Windows packaging and private delivery ([#92](https://github.com/lhajoosten/stream-io/pull/92)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- stage an explicitly paused Rolling Release preview ([#8](https://github.com/lhajoosten/stream-io/pull/8)) by [@lhajoosten](https://github.com/lhajoosten)
- add Rolling Release proposal automation ([#10](https://github.com/lhajoosten/stream-io/pull/10)) by [@lhajoosten](https://github.com/lhajoosten)
- run the portable O001 checks on pull requests ([#15](https://github.com/lhajoosten/stream-io/pull/15)) by [@lhajoosten](https://github.com/lhajoosten)
- build and inspect the Windows API probe with MSVC ([#16](https://github.com/lhajoosten/stream-io/pull/16)) by [@lhajoosten](https://github.com/lhajoosten)
- qualify synthetic video references with hosted MSVC ([#24](https://github.com/lhajoosten/stream-io/pull/24)) by [@lhajoosten](https://github.com/lhajoosten)
- verify authenticated read-only loopback stub replay ([#30](https://github.com/lhajoosten/stream-io/pull/30)) by [@lhajoosten](https://github.com/lhajoosten)
- run the authenticated loopback contract ([#34](https://github.com/lhajoosten/stream-io/pull/34)) by [@lhajoosten](https://github.com/lhajoosten)
- add an opt-in 1440p60 H.264 software fixture ([#38](https://github.com/lhajoosten/stream-io/pull/38)) by [@lhajoosten](https://github.com/lhajoosten)
- decode pinned synthetic H.264 before authenticated loopback END ([#40](https://github.com/lhajoosten/stream-io/pull/40)) by [@lhajoosten](https://github.com/lhajoosten)
- verify matching software output before decoder stdin EOF ([#42](https://github.com/lhajoosten/stream-io/pull/42)) by [@lhajoosten](https://github.com/lhajoosten)
- verify matching software frame before localhost tail and END ([#44](https://github.com/lhajoosten/stream-io/pull/44)) by [@lhajoosten](https://github.com/lhajoosten)
- add a Windows-native pinned decoder operator path ([#46](https://github.com/lhajoosten/stream-io/pull/46)) by [@lhajoosten](https://github.com/lhajoosten)
- share the pinned decoder build with CI ([#48](https://github.com/lhajoosten/stream-io/pull/48)) by [@lhajoosten](https://github.com/lhajoosten)
- verify an early 1440p60 frame over localhost TLS ([#50](https://github.com/lhajoosten/stream-io/pull/50)) by [@lhajoosten](https://github.com/lhajoosten)
- run the pinned 1080p60 replay in separate processes ([#52](https://github.com/lhajoosten/stream-io/pull/52)) by [@lhajoosten](https://github.com/lhajoosten)
- validate conventional PR and commit titles ([#59](https://github.com/lhajoosten/stream-io/pull/59)) by [@lhajoosten](https://github.com/lhajoosten)
- qualify the Windows Tauri shell ([#66](https://github.com/lhajoosten/stream-io/pull/66)) by [@lhajoosten](https://github.com/lhajoosten)
- smoke-test hosted Windows shell startup ([#69](https://github.com/lhajoosten/stream-io/pull/69)) by [@lhajoosten](https://github.com/lhajoosten)
- verify laptop disconnect and reconnect ([#73](https://github.com/lhajoosten/stream-io/pull/73)) by [@lhajoosten](https://github.com/lhajoosten)
- qualify isolated Wry surface geometry on Windows ([#75](https://github.com/lhajoosten/stream-io/pull/75)) by [@lhajoosten](https://github.com/lhajoosten)
- verify Windows authenticated loopback ([#77](https://github.com/lhajoosten/stream-io/pull/77)) by [@lhajoosten](https://github.com/lhajoosten)
- probe inbox software H.264 round trip ([#93](https://github.com/lhajoosten/stream-io/pull/93)) by [@lhajoosten](https://github.com/lhajoosten)
