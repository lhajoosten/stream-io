# Changelog

## v0.5.0

### ✨ Features

- report desktop payload bytes and source tick gaps ([#352](https://github.com/lhajoosten/stream-io/pull/352)) by [@lhajoosten](https://github.com/lhajoosten)
- trace desktop frame gaps and stage latency ([#355](https://github.com/lhajoosten/stream-io/pull/355)) by [@lhajoosten](https://github.com/lhajoosten)
- retain desktop frame history across interruptions ([#356](https://github.com/lhajoosten/stream-io/pull/356)) by [@lhajoosten](https://github.com/lhajoosten)
- collect paired reports in a laptop ZIP ([#357](https://github.com/lhajoosten/stream-io/pull/357)) by [@lhajoosten](https://github.com/lhajoosten)
- unify Windows setup and run tests from the laptop ([#363](https://github.com/lhajoosten/stream-io/pull/363)) by [@lhajoosten](https://github.com/lhajoosten)
- compare verified Windows role inventories ([#408](https://github.com/lhajoosten/stream-io/pull/408)) by [@lhajoosten](https://github.com/lhajoosten)
- score both 1440p120 latency percentiles ([#410](https://github.com/lhajoosten/stream-io/pull/410)) by [@lhajoosten](https://github.com/lhajoosten)
- report observed stages from paired desktop trials ([#411](https://github.com/lhajoosten/stream-io/pull/411)) by [@lhajoosten](https://github.com/lhajoosten)
- score 1440p120 motion and delivery evidence ([#417](https://github.com/lhajoosten/stream-io/pull/417)) by [@lhajoosten](https://github.com/lhajoosten)
- report 1440p60 controls alongside 120 fps trials ([#422](https://github.com/lhajoosten/stream-io/pull/422)) by [@lhajoosten](https://github.com/lhajoosten)
- calibrate a full hour at 120 fps ([#425](https://github.com/lhajoosten/stream-io/pull/425)) by [@lhajoosten](https://github.com/lhajoosten)
- compare packaged 1440p120 endurance runs ([#427](https://github.com/lhajoosten/stream-io/pull/427)) by [@lhajoosten](https://github.com/lhajoosten)
- score saved-pair startup attempts ([#428](https://github.com/lhajoosten/stream-io/pull/428)) by [@lhajoosten](https://github.com/lhajoosten)
- enforce minute-based desktop sharing limits ([#440](https://github.com/lhajoosten/stream-io/pull/440)) by [@lhajoosten](https://github.com/lhajoosten)
- bind desktop authorization to minute limits ([#442](https://github.com/lhajoosten/stream-io/pull/442)) by [@lhajoosten](https://github.com/lhajoosten)
- inspect incomplete paired histories without scoring ([#446](https://github.com/lhajoosten/stream-io/pull/446)) by [@lhajoosten](https://github.com/lhajoosten)
- score each declared motion window independently ([#448](https://github.com/lhajoosten/stream-io/pull/448)) by [@lhajoosten](https://github.com/lhajoosten)
- offer one to sixty minute sharing limits ([#449](https://github.com/lhajoosten/stream-io/pull/449)) by [@lhajoosten](https://github.com/lhajoosten)

### 🐛 Fixes

- capture transfer failures and recover saved reports ([#358](https://github.com/lhajoosten/stream-io/pull/358)) by [@lhajoosten](https://github.com/lhajoosten)
- drain late shares and report native failures ([#359](https://github.com/lhajoosten/stream-io/pull/359)) by [@lhajoosten](https://github.com/lhajoosten)
- embed the Windows role picker manifest ([#365](https://github.com/lhajoosten/stream-io/pull/365)) by [@lhajoosten](https://github.com/lhajoosten)
- declare the laptop React update group ([#366](https://github.com/lhajoosten/stream-io/pull/366)) by [@lhajoosten](https://github.com/lhajoosten)
- end test permission after a failed host run ([#368](https://github.com/lhajoosten/stream-io/pull/368)) by [@lhajoosten](https://github.com/lhajoosten)
- correct pairing firewall guidance ([#397](https://github.com/lhajoosten/stream-io/pull/397)) by [@lhajoosten](https://github.com/lhajoosten)
- reject out-of-range report ticks ([#398](https://github.com/lhajoosten/stream-io/pull/398)) by [@lhajoosten](https://github.com/lhajoosten)
- pin reviewed React frontend notices ([#457](https://github.com/lhajoosten/stream-io/pull/457)) by [@lhajoosten](https://github.com/lhajoosten)

### 📚 Documentation

- set dual-bitrate 1440p120 LAN acceptance gates ([#351](https://github.com/lhajoosten/stream-io/pull/351)) by [@lhajoosten](https://github.com/lhajoosten)
- map installed apps and test permissions ([#369](https://github.com/lhajoosten/stream-io/pull/369)) by [@lhajoosten](https://github.com/lhajoosten)
- complete ownership evidence ([#394](https://github.com/lhajoosten/stream-io/pull/394)) by [@lhajoosten](https://github.com/lhajoosten)
- inventory historical Windows playback packages ([#415](https://github.com/lhajoosten/stream-io/pull/415)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- pin Rolling Release workflows to v1.1.0 ([#345](https://github.com/lhajoosten/stream-io/pull/345)) by [@lhajoosten](https://github.com/lhajoosten)
- pin Lint Gate v0.8.0 and report nesting and parameter counts ([#346](https://github.com/lhajoosten/stream-io/pull/346)) by [@lhajoosten](https://github.com/lhajoosten)
- replay paired diagnostics and isolate GPU stalls ([#360](https://github.com/lhajoosten/stream-io/pull/360)) by [@lhajoosten](https://github.com/lhajoosten)
- Update socket2 from 0.6.5 to 0.6.6 ([#361](https://github.com/lhajoosten/stream-io/pull/361)) by [@up-keep-bot&#91;bot&#93;](https://github.com/up-keep-bot%5Bbot%5D)
- share embedded asset loading across Windows apps ([#362](https://github.com/lhajoosten/stream-io/pull/362)) by [@lhajoosten](https://github.com/lhajoosten)
- Update 2 packages in react ([#367](https://github.com/lhajoosten/stream-io/pull/367)) by [@up-keep-bot&#91;bot&#93;](https://github.com/up-keep-bot%5Bbot%5D)
- separate test continuation from desktop replies ([#370](https://github.com/lhajoosten/stream-io/pull/370)) by [@lhajoosten](https://github.com/lhajoosten)
- run session and setup window tests on Linux ([#371](https://github.com/lhajoosten/stream-io/pull/371)) by [@lhajoosten](https://github.com/lhajoosten)
- Update @playwright/test from 1.56.1 to 1.66.0 ([#372](https://github.com/lhajoosten/stream-io/pull/372)) by [@up-keep-bot&#91;bot&#93;](https://github.com/up-keep-bot%5Bbot%5D)
- run routing, presentation and shell checks in CTest ([#373](https://github.com/lhajoosten/stream-io/pull/373)) by [@lhajoosten](https://github.com/lhajoosten)
- lock down v1 report and paired ZIP compatibility ([#375](https://github.com/lhajoosten/stream-io/pull/375)) by [@lhajoosten](https://github.com/lhajoosten)
- name desktop measurements and history fields ([#376](https://github.com/lhajoosten/stream-io/pull/376)) by [@lhajoosten](https://github.com/lhajoosten)
- classify frame failures by type ([#377](https://github.com/lhajoosten/stream-io/pull/377)) by [@lhajoosten](https://github.com/lhajoosten)
- check profile choices against packaged helpers ([#378](https://github.com/lhajoosten/stream-io/pull/378)) by [@lhajoosten](https://github.com/lhajoosten)
- isolate terminal failure precedence ([#379](https://github.com/lhajoosten/stream-io/pull/379)) by [@lhajoosten](https://github.com/lhajoosten)
- share desktop settings with the setup window ([#380](https://github.com/lhajoosten/stream-io/pull/380)) by [@lhajoosten](https://github.com/lhajoosten)
- pin upkeep v0.11.0 ([#387](https://github.com/lhajoosten/stream-io/pull/387)) by [@lhajoosten](https://github.com/lhajoosten)
- Update @types/react from 19.2.2 to 19.3.3 ([#390](https://github.com/lhajoosten/stream-io/pull/390)) by [@up-keep-bot&#91;bot&#93;](https://github.com/up-keep-bot%5Bbot%5D)
- isolate desktop session commands ([#392](https://github.com/lhajoosten/stream-io/pull/392)) by [@lhajoosten](https://github.com/lhajoosten)
- separate live transfer roles ([#393](https://github.com/lhajoosten/stream-io/pull/393)) by [@lhajoosten](https://github.com/lhajoosten)
- isolate fixture locks from child processes ([#395](https://github.com/lhajoosten/stream-io/pull/395)) by [@lhajoosten](https://github.com/lhajoosten)
- share frozen Windows release build ([#399](https://github.com/lhajoosten/stream-io/pull/399)) by [@lhajoosten](https://github.com/lhajoosten)
- enforce lint and configure dependency maintenance ([#400](https://github.com/lhajoosten/stream-io/pull/400)) by [@lhajoosten](https://github.com/lhajoosten)
- **Breaking:** clear all strict Lint Gate findings ([#401](https://github.com/lhajoosten/stream-io/pull/401)) by [@lhajoosten](https://github.com/lhajoosten)
- test Windows packaging tools in Quality ([#404](https://github.com/lhajoosten/stream-io/pull/404)) by [@lhajoosten](https://github.com/lhajoosten)
- share command and reply cases with the shell ([#406](https://github.com/lhajoosten/stream-io/pull/406)) by [@lhajoosten](https://github.com/lhajoosten)
- cover cancellation and supervisor cleanup races ([#412](https://github.com/lhajoosten/stream-io/pull/412)) by [@lhajoosten](https://github.com/lhajoosten)
- wait for receiver readiness before early decoder exit ([#416](https://github.com/lhajoosten/stream-io/pull/416)) by [@lhajoosten](https://github.com/lhajoosten)
- separate staging and role installer verification ([#418](https://github.com/lhajoosten/stream-io/pull/418)) by [@lhajoosten](https://github.com/lhajoosten)
- cover stale displays and cleanup across both roles ([#420](https://github.com/lhajoosten/stream-io/pull/420)) by [@lhajoosten](https://github.com/lhajoosten)
- Update @types/react-dom from 19.2.2 to 19.3.0 ([#421](https://github.com/lhajoosten/stream-io/pull/421)) by [@up-keep-bot&#91;bot&#93;](https://github.com/up-keep-bot%5Bbot%5D)
- separate first-run kit build and staging steps ([#423](https://github.com/lhajoosten/stream-io/pull/423)) by [@lhajoosten](https://github.com/lhajoosten)
- enforce Rust limits for replay and first-run kit ([#426](https://github.com/lhajoosten/stream-io/pull/426)) by [@lhajoosten](https://github.com/lhajoosten)
- run portable media and input suites on Linux ([#433](https://github.com/lhajoosten/stream-io/pull/433)) by [@lhajoosten](https://github.com/lhajoosten)
- check shared live framing bytes in Rust and C++ ([#435](https://github.com/lhajoosten/stream-io/pull/435)) by [@lhajoosten](https://github.com/lhajoosten)
- trace paired openings and report exchange failures ([#438](https://github.com/lhajoosten/stream-io/pull/438)) by [@lhajoosten](https://github.com/lhajoosten)
- simulate complete 1440p120 hours at both rates ([#439](https://github.com/lhajoosten/stream-io/pull/439)) by [@lhajoosten](https://github.com/lhajoosten)
- reserve the saved UDP port before exercising routing ([#443](https://github.com/lhajoosten/stream-io/pull/443)) by [@lhajoosten](https://github.com/lhajoosten)
- rehearse installer build and lifecycle on protected main ([#444](https://github.com/lhajoosten/stream-io/pull/444)) by [@lhajoosten](https://github.com/lhajoosten)
- isolate the saved PC fixture from concurrent forks ([#445](https://github.com/lhajoosten/stream-io/pull/445)) by [@lhajoosten](https://github.com/lhajoosten)
- separate delivery and cohort validation ([#447](https://github.com/lhajoosten/stream-io/pull/447)) by [@lhajoosten](https://github.com/lhajoosten)
- exercise disposable pairs and live sessions on Linux ([#450](https://github.com/lhajoosten/stream-io/pull/450)) by [@lhajoosten](https://github.com/lhajoosten)
- check staged Windows session features ([#451](https://github.com/lhajoosten/stream-io/pull/451)) by [@lhajoosten](https://github.com/lhajoosten)
- verify minute limits during paired discovery ([#452](https://github.com/lhajoosten/stream-io/pull/452)) by [@lhajoosten](https://github.com/lhajoosten)
- separate clock bounds and endurance checks ([#453](https://github.com/lhajoosten/stream-io/pull/453)) by [@lhajoosten](https://github.com/lhajoosten)
- isolate ownership of live shutdown resources ([#454](https://github.com/lhajoosten/stream-io/pull/454)) by [@lhajoosten](https://github.com/lhajoosten)
- score observed saved-pair opening stages ([#455](https://github.com/lhajoosten/stream-io/pull/455)) by [@lhajoosten](https://github.com/lhajoosten)
- enforce strict complexity for offline scoring ([#456](https://github.com/lhajoosten/stream-io/pull/456)) by [@lhajoosten](https://github.com/lhajoosten)
- require feature checks before compiling setup ([#458](https://github.com/lhajoosten/stream-io/pull/458)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.4.3...v0.5.0](https://github.com/lhajoosten/stream-io/compare/v0.4.3...v0.5.0)

## v0.4.3

### 🐛 Fixes

- migrate bot secrets and publish lint checks ([#342](https://github.com/lhajoosten/stream-io/pull/342)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- consolidate Stream I/O source languages ([#341](https://github.com/lhajoosten/stream-io/pull/341)) by [@lhajoosten](https://github.com/lhajoosten)
- pin Rolling Release workflows to v0.12.1 ([#343](https://github.com/lhajoosten/stream-io/pull/343)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.4.2...v0.4.3](https://github.com/lhajoosten/stream-io/compare/v0.4.2...v0.4.3)

## v0.4.2

### 🐛 Fixes

- reconnect the orphaned Stream I/O proposal ([#338](https://github.com/lhajoosten/stream-io/pull/338)) by [@lhajoosten](https://github.com/lhajoosten)

### 📚 Documentation

- clean up verified branches after merging to main ([#337](https://github.com/lhajoosten/stream-io/pull/337)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- remove the one-time proposal recovery workflow ([#340](https://github.com/lhajoosten/stream-io/pull/340)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.4.1...v0.4.2](https://github.com/lhajoosten/stream-io/compare/v0.4.1...v0.4.2)

## v0.4.1

The v0.4.0 proposal merged after `main` advanced. Promotion stopped before tagging or publication, so these notes cover all changes since v0.3.0. The [release recovery plan](https://github.com/lhajoosten/stream-io/blob/v0.4.1/docs/release/rolling-release.md#v041-recovery) ties the installers and tag to the same reviewed patch landing.

### ✨ Features

- pipe paced synthetic H.264 frames to a local supervisor ([#252](https://github.com/lhajoosten/stream-io/pull/252)) by [@lhajoosten](https://github.com/lhajoosten)
- present supervised synthetic frames in the native player ([#253](https://github.com/lhajoosten/stream-io/pull/253)) by [@lhajoosten](https://github.com/lhajoosten)
- bind the owned control window to a fresh paired session ([#254](https://github.com/lhajoosten/stream-io/pull/254)) by [@lhajoosten](https://github.com/lhajoosten)
- guide paired setup and confirm a host display locally ([#255](https://github.com/lhajoosten/stream-io/pull/255)) by [@lhajoosten](https://github.com/lhajoosten)
- add separately approved paired WASAPI playback trials ([#256](https://github.com/lhajoosten/stream-io/pull/256)) by [@lhajoosten](https://github.com/lhajoosten)
- supervise a paired live synthetic video trial ([#258](https://github.com/lhajoosten/stream-io/pull/258)) by [@lhajoosten](https://github.com/lhajoosten)
- distinguish an authenticated host stop from connection loss ([#259](https://github.com/lhajoosten/stream-io/pull/259)) by [@lhajoosten](https://github.com/lhajoosten)
- enforce Tailwind and connect the live setup window ([#262](https://github.com/lhajoosten/stream-io/pull/262)) by [@lhajoosten](https://github.com/lhajoosten)
- show the last saved playback request for the paired PC ([#263](https://github.com/lhajoosten/stream-io/pull/263)) by [@lhajoosten](https://github.com/lhajoosten)
- handle approved controls inside a focused trial window ([#264](https://github.com/lhajoosten/stream-io/pull/264)) by [@lhajoosten](https://github.com/lhajoosten)
- report frame coverage and software timing for live trials ([#265](https://github.com/lhajoosten/stream-io/pull/265)) by [@lhajoosten](https://github.com/lhajoosten)
- capture an approved display for a local hardware encode trial ([#267](https://github.com/lhajoosten/stream-io/pull/267)) by [@lhajoosten](https://github.com/lhajoosten)
- recover paired playback on an explicitly selected output ([#268](https://github.com/lhajoosten/stream-io/pull/268)) by [@lhajoosten](https://github.com/lhajoosten)
- review the paired laptop and wait again after cleanup ([#269](https://github.com/lhajoosten/stream-io/pull/269)) by [@lhajoosten](https://github.com/lhajoosten)
- review one retry for the same paired device ([#270](https://github.com/lhajoosten/stream-io/pull/270)) by [@lhajoosten](https://github.com/lhajoosten)
- guide Windows pairing through the first motion test ([#274](https://github.com/lhajoosten/stream-io/pull/274)) by [@lhajoosten](https://github.com/lhajoosten)
- connect one approved Windows display to paired LAN playback ([#275](https://github.com/lhajoosten/stream-io/pull/275)) by [@lhajoosten](https://github.com/lhajoosten)
- run optional audio and focused controls in one approved session ([#277](https://github.com/lhajoosten/stream-io/pull/277)) by [@lhajoosten](https://github.com/lhajoosten)
- build Windows host and laptop installers with Rolling Release ([#278](https://github.com/lhajoosten/stream-io/pull/278)) by [@lhajoosten](https://github.com/lhajoosten)
- pair Windows devices by code over LAN or Bluetooth ([#286](https://github.com/lhajoosten/stream-io/pull/286)) by [@lhajoosten](https://github.com/lhajoosten)
- add opt-in Direct3D 11 presentation for laptop motion tests ([#299](https://github.com/lhajoosten/stream-io/pull/299)) by [@lhajoosten](https://github.com/lhajoosten)
- pace Direct3D, process replies early and unify setup ([#307](https://github.com/lhajoosten/stream-io/pull/307)) by [@lhajoosten](https://github.com/lhajoosten)
- share a gaming PC display from the installed app ([#308](https://github.com/lhajoosten/stream-io/pull/308)) by [@lhajoosten](https://github.com/lhajoosten)
- offer 1440p, 1600p and 1800p at 120 fps ([#319](https://github.com/lhajoosten/stream-io/pull/319)) by [@lhajoosten](https://github.com/lhajoosten)

### 🐛 Fixes

- interrupt a stalled TLS handshake during a live trial ([#260](https://github.com/lhajoosten/stream-io/pull/260)) by [@lhajoosten](https://github.com/lhajoosten)
- clear stalled frames and keep live controls usable across displays ([#266](https://github.com/lhajoosten/stream-io/pull/266)) by [@lhajoosten](https://github.com/lhajoosten)
- wait for readiness and diagnose connection failures ([#289](https://github.com/lhajoosten/stream-io/pull/289)) by [@lhajoosten](https://github.com/lhajoosten)
- simplify downloads and verify Windows upgrades and removal ([#290](https://github.com/lhajoosten/stream-io/pull/290)) by [@lhajoosten](https://github.com/lhajoosten)
- reuse locked Rust dependencies in native and portable checks ([#292](https://github.com/lhajoosten/stream-io/pull/292)) by [@lhajoosten](https://github.com/lhajoosten)
- avoid clearing the picture between video frames ([#295](https://github.com/lhajoosten/stream-io/pull/295)) by [@lhajoosten](https://github.com/lhajoosten)
- overlap motion test transfers and explain timeouts ([#296](https://github.com/lhajoosten/stream-io/pull/296)) by [@lhajoosten](https://github.com/lhajoosten)
- bound decoder backlog and stabilize scaled playback ([#297](https://github.com/lhajoosten/stream-io/pull/297)) by [@lhajoosten](https://github.com/lhajoosten)
- pace Direct3D motion and explain missed submissions ([#302](https://github.com/lhajoosten/stream-io/pull/302)) by [@lhajoosten](https://github.com/lhajoosten)
- keep a still desktop visible during an active share ([#313](https://github.com/lhajoosten/stream-io/pull/313)) by [@lhajoosten](https://github.com/lhajoosten)
- keep test Cargo files out of release discovery ([#314](https://github.com/lhajoosten/stream-io/pull/314)) by [@lhajoosten](https://github.com/lhajoosten)
- compile refresh diagnostics only for 120 fps builds ([#320](https://github.com/lhajoosten/stream-io/pull/320)) by [@lhajoosten](https://github.com/lhajoosten)
- recover from missing stop replies and reject zero-paint results ([#321](https://github.com/lhajoosten/stream-io/pull/321)) by [@lhajoosten](https://github.com/lhajoosten)

### 📚 Documentation

- update runtime selection section in operations.md ([#287](https://github.com/lhajoosten/stream-io/pull/287)) by [@lhajoosten](https://github.com/lhajoosten)
- assign unique specification numbers ([#311](https://github.com/lhajoosten/stream-io/pull/311)) by [@lhajoosten](https://github.com/lhajoosten)
- remove remaining offline demo instructions ([#330](https://github.com/lhajoosten/stream-io/pull/330)) by [@lhajoosten](https://github.com/lhajoosten)
- specify source languages and scoped titles ([#335](https://github.com/lhajoosten/stream-io/pull/335)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- inventory dependencies with Upkeep v0.8.0 ([#280](https://github.com/lhajoosten/stream-io/pull/280)) by [@lhajoosten](https://github.com/lhajoosten)
- require scoped pull request titles ([#282](https://github.com/lhajoosten/stream-io/pull/282)) by [@lhajoosten](https://github.com/lhajoosten)
- retire the Python comparison launcher ([#309](https://github.com/lhajoosten/stream-io/pull/309)) by [@lhajoosten](https://github.com/lhajoosten)
- relocate shared Windows pane sources ([#310](https://github.com/lhajoosten/stream-io/pull/310)) by [@lhajoosten](https://github.com/lhajoosten)
- add an isolated Cargo workspace ([#312](https://github.com/lhajoosten/stream-io/pull/312)) by [@lhajoosten](https://github.com/lhajoosten)
- share the portable C++ test build ([#315](https://github.com/lhajoosten/stream-io/pull/315)) by [@lhajoosten](https://github.com/lhajoosten)
- share pinned Wry fixture setup ([#316](https://github.com/lhajoosten/stream-io/pull/316)) by [@lhajoosten](https://github.com/lhajoosten)
- move the laptop application to apps/laptop ([#317](https://github.com/lhajoosten/stream-io/pull/317)) by [@lhajoosten](https://github.com/lhajoosten)
- move native session to crates/session ([#318](https://github.com/lhajoosten/stream-io/pull/318)) by [@lhajoosten](https://github.com/lhajoosten)
- retire the offline demo ([#322](https://github.com/lhajoosten/stream-io/pull/322)) by [@lhajoosten](https://github.com/lhajoosten)
- retire redundant jobs and remove Python title checks ([#332](https://github.com/lhajoosten/stream-io/pull/332)) by [@lhajoosten](https://github.com/lhajoosten)
- keep local instructions out of git ([#333](https://github.com/lhajoosten/stream-io/pull/333)) by [@lhajoosten](https://github.com/lhajoosten)
- move video fixture index checks to Rust ([#334](https://github.com/lhajoosten/stream-io/pull/334)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.3.0...v0.4.1](https://github.com/lhajoosten/stream-io/compare/v0.3.0...v0.4.1)

## v0.3.0

### ✨ Features

- rehearse host approval in a local test window ([#207](https://github.com/lhajoosten/stream-io/pull/207)) by [@lhajoosten](https://github.com/lhajoosten)
- fit the authenticated setup stream to the laptop window ([#214](https://github.com/lhajoosten/stream-io/pull/214)) by [@lhajoosten](https://github.com/lhajoosten)
- fill the window and reveal controls on demand ([#215](https://github.com/lhajoosten/stream-io/pull/215)) by [@lhajoosten](https://github.com/lhajoosten)
- show the native session and let the owner stop it ([#219](https://github.com/lhajoosten/stream-io/pull/219)) by [@lhajoosten](https://github.com/lhajoosten)
- show local pairing and require approval before connecting ([#226](https://github.com/lhajoosten/stream-io/pull/226)) by [@lhajoosten](https://github.com/lhajoosten)
- let idle fullscreen video fill the monitor ([#235](https://github.com/lhajoosten/stream-io/pull/235)) by [@lhajoosten](https://github.com/lhajoosten)
- name and forget a paired PC in the native laptop app ([#236](https://github.com/lhajoosten/stream-io/pull/236)) by [@lhajoosten](https://github.com/lhajoosten)
- reset local preferences safely during simulated play ([#238](https://github.com/lhajoosten/stream-io/pull/238)) by [@lhajoosten](https://github.com/lhajoosten)
- launch the synthetic laptop trial from Rust ([#240](https://github.com/lhajoosten/stream-io/pull/240)) by [@lhajoosten](https://github.com/lhajoosten)
- bound one-way latency from offline QPC probes ([#242](https://github.com/lhajoosten/stream-io/pull/242)) by [@lhajoosten](https://github.com/lhajoosten)
- guide the approved synthetic trial in a separate Windows window ([#245](https://github.com/lhajoosten/stream-io/pull/245)) by [@lhajoosten](https://github.com/lhajoosten)
- allow one explicit output reselection in the Windows trial ([#249](https://github.com/lhajoosten/stream-io/pull/249)) by [@lhajoosten](https://github.com/lhajoosten)
- offer one manual retry after native connection teardown ([#250](https://github.com/lhajoosten/stream-io/pull/250)) by [@lhajoosten](https://github.com/lhajoosten)
- report observed turnaround by sustained encoder preset ([#251](https://github.com/lhajoosten/stream-io/pull/251)) by [@lhajoosten](https://github.com/lhajoosten)

### 🐛 Fixes

- return focus to rejected two-factor codes ([#220](https://github.com/lhajoosten/stream-io/pull/220)) by [@lhajoosten](https://github.com/lhajoosten)
- reveal hidden controls safely on the first tap ([#224](https://github.com/lhajoosten/stream-io/pull/224)) by [@lhajoosten](https://github.com/lhajoosten)
- replace stale summaries when the host stops before playback ([#243](https://github.com/lhajoosten/stream-io/pull/243)) by [@lhajoosten](https://github.com/lhajoosten)
- show permissions and distinguish host stop from disconnect ([#244](https://github.com/lhajoosten/stream-io/pull/244)) by [@lhajoosten](https://github.com/lhajoosten)
- announce repeated verification errors once per retry ([#247](https://github.com/lhajoosten/stream-io/pull/247)) by [@lhajoosten](https://github.com/lhajoosten)
- verify saved PC removal before reporting success ([#248](https://github.com/lhajoosten/stream-io/pull/248)) by [@lhajoosten](https://github.com/lhajoosten)

### 📚 Documentation

- license original Stream I/O code and documentation under MIT ([#225](https://github.com/lhajoosten/stream-io/pull/225)) by [@lhajoosten](https://github.com/lhajoosten)
- introduce Stream I/O and guide readers through the offline demo ([#233](https://github.com/lhajoosten/stream-io/pull/233)) by [@lhajoosten](https://github.com/lhajoosten)
- add a security policy, code owners and issue forms ([#241](https://github.com/lhajoosten/stream-io/pull/241)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- package separate Windows host and laptop previews ([#221](https://github.com/lhajoosten/stream-io/pull/221)) by [@lhajoosten](https://github.com/lhajoosten)
- isolate Chromium setup from unrelated package feeds ([#228](https://github.com/lhajoosten/stream-io/pull/228)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.2.0...v0.3.0](https://github.com/lhajoosten/stream-io/compare/v0.2.0...v0.3.0)

## v0.2.0

### ✨ Features

- add native preview lifecycle policy ([#102](https://github.com/lhajoosten/stream-io/pull/102)) by [@lhajoosten](https://github.com/lhajoosten)
- recover from demo timeouts and interrupted previews ([#133](https://github.com/lhajoosten/stream-io/pull/133)) by [@lhajoosten](https://github.com/lhajoosten)
- add four themes and a responsive illustrated preview ([#139](https://github.com/lhajoosten/stream-io/pull/139)) by [@lhajoosten](https://github.com/lhajoosten)
- connect approved Windows peers without media ([#165](https://github.com/lhajoosten/stream-io/pull/165)) by [@lhajoosten](https://github.com/lhajoosten)
- show native fixed-clip playback measurements ([#166](https://github.com/lhajoosten/stream-io/pull/166)) by [@lhajoosten](https://github.com/lhajoosten)
- rehearse everyday play with equal responsive panels ([#168](https://github.com/lhajoosten/stream-io/pull/168)) by [@lhajoosten](https://github.com/lhajoosten)
- measure sustained synthetic H.264 encoding ([#169](https://github.com/lhajoosten/stream-io/pull/169)) by [@lhajoosten](https://github.com/lhajoosten)
- pace and measure continuous native decoder replay ([#170](https://github.com/lhajoosten/stream-io/pull/170)) by [@lhajoosten](https://github.com/lhajoosten)
- score frame delivery across uncertain clock boundaries ([#173](https://github.com/lhajoosten/stream-io/pull/173)) by [@lhajoosten](https://github.com/lhajoosten)
- exercise a bounded synthetic playback clock ([#178](https://github.com/lhajoosten/stream-io/pull/178)) by [@lhajoosten](https://github.com/lhajoosten)
- deliver a pinned H.264 fixture over native mutual TLS ([#185](https://github.com/lhajoosten/stream-io/pull/185)) by [@lhajoosten](https://github.com/lhajoosten)
- practice controls inside an approved simulated session ([#186](https://github.com/lhajoosten/stream-io/pull/186)) by [@lhajoosten](https://github.com/lhajoosten)
- add optional profiles, email verification and authenticator recovery ([#189](https://github.com/lhajoosten/stream-io/pull/189)) by [@lhajoosten](https://github.com/lhajoosten)
- add an opt-in Windows playback trial ([#195](https://github.com/lhajoosten/stream-io/pull/195)) by [@lhajoosten](https://github.com/lhajoosten)
- connect authenticated synthetic video to a native presentation trial ([#197](https://github.com/lhajoosten/stream-io/pull/197)) by [@lhajoosten](https://github.com/lhajoosten)
- make pairing handoffs and session recovery explicit ([#198](https://github.com/lhajoosten/stream-io/pull/198)) by [@lhajoosten](https://github.com/lhajoosten)
- measure synthetic output across playback presets ([#201](https://github.com/lhajoosten/stream-io/pull/201)) by [@lhajoosten](https://github.com/lhajoosten)
- explain synthetic playback observations on the laptop ([#205](https://github.com/lhajoosten/stream-io/pull/205)) by [@lhajoosten](https://github.com/lhajoosten)
- fit the pinned motion fixture to a window or fullscreen ([#206](https://github.com/lhajoosten/stream-io/pull/206)) by [@lhajoosten](https://github.com/lhajoosten)
- show local progress before changing Windows trust ([#210](https://github.com/lhajoosten/stream-io/pull/210)) by [@lhajoosten](https://github.com/lhajoosten)

### 🐛 Fixes

- stage preview lifecycle in Windows Rust pilot ([#125](https://github.com/lhajoosten/stream-io/pull/125)) by [@lhajoosten](https://github.com/lhajoosten)
- build independent Windows shell variants in parallel ([#132](https://github.com/lhajoosten/stream-io/pull/132)) by [@lhajoosten](https://github.com/lhajoosten)
- explain skipped Rolling Release pushes ([#160](https://github.com/lhajoosten/stream-io/pull/160)) by [@lhajoosten](https://github.com/lhajoosten)
- wait for WebView startup before the isolated status audit ([#164](https://github.com/lhajoosten/stream-io/pull/164)) by [@lhajoosten](https://github.com/lhajoosten)
- reconcile overlapping PRs in the release preview ([#172](https://github.com/lhajoosten/stream-io/pull/172)) by [@lhajoosten](https://github.com/lhajoosten)
- reject contradictory delivery ledgers ([#175](https://github.com/lhajoosten/stream-io/pull/175)) by [@lhajoosten](https://github.com/lhajoosten)
- exclude verified target history from PR title checks ([#176](https://github.com/lhajoosten/stream-io/pull/176)) by [@lhajoosten](https://github.com/lhajoosten)
- verify stable evidence after timestamp-only changes ([#188](https://github.com/lhajoosten/stream-io/pull/188)) by [@lhajoosten](https://github.com/lhajoosten)

### 📚 Documentation

- introduce Stream I/O with the concept trailer ([#171](https://github.com/lhajoosten/stream-io/pull/171)) by [@lhajoosten](https://github.com/lhajoosten)

### 🔧 Internal maintenance

- prove one-way WebView status on the owned main window ([#115](https://github.com/lhajoosten/stream-io/pull/115)) by [@lhajoosten](https://github.com/lhajoosten)
- add a self-hosted Windows Rust policy test ([#123](https://github.com/lhajoosten/stream-io/pull/123)) by [@lhajoosten](https://github.com/lhajoosten)
- route workflows to self-hosted runners ([#126](https://github.com/lhajoosten/stream-io/pull/126)) by [@lhajoosten](https://github.com/lhajoosten)
- run automatic checks on GitHub-hosted images and trim repeated work ([#129](https://github.com/lhajoosten/stream-io/pull/129)) by [@lhajoosten](https://github.com/lhajoosten)
- use hosted manual checks and adopt Rolling Release v0.10.2 ([#137](https://github.com/lhajoosten/stream-io/pull/137)) by [@lhajoosten](https://github.com/lhajoosten)
- separate cold WebView2 timing from fixture checks ([#140](https://github.com/lhajoosten/stream-io/pull/140)) by [@lhajoosten](https://github.com/lhajoosten)
- run offline audio, encoder and title regressions ([#187](https://github.com/lhajoosten/stream-io/pull/187)) by [@lhajoosten](https://github.com/lhajoosten)
- reconcile gameplay attempts and independent repeats ([#196](https://github.com/lhajoosten/stream-io/pull/196)) by [@lhajoosten](https://github.com/lhajoosten)
- compose React screens with Tailwind, Oxc and Vitest ([#203](https://github.com/lhajoosten/stream-io/pull/203)) by [@lhajoosten](https://github.com/lhajoosten)

[Full changelog v0.1.0...v0.2.0](https://github.com/lhajoosten/stream-io/compare/v0.1.0...v0.2.0)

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
- add offline connection controls and host switching ([#98](https://github.com/lhajoosten/stream-io/pull/98)) by [@lhajoosten](https://github.com/lhajoosten)
- isolate deterministic native preview policy ([#104](https://github.com/lhajoosten/stream-io/pull/104)) by [@lhajoosten](https://github.com/lhajoosten)
- add a private fixed preview to the normal laptop app ([#110](https://github.com/lhajoosten/stream-io/pull/110)) by [@lhajoosten](https://github.com/lhajoosten)
- classify offline fixture presentation health ([#117](https://github.com/lhajoosten/stream-io/pull/117)) by [@lhajoosten](https://github.com/lhajoosten)

### 🐛 Fixes

- distinguish runner labels from display names ([#122](https://github.com/lhajoosten/stream-io/pull/122)) by [@lhajoosten](https://github.com/lhajoosten)

### 📚 Documentation

- plan Windows hardware video and latency measurement ([#1](https://github.com/lhajoosten/stream-io/pull/1)) by [@lhajoosten](https://github.com/lhajoosten)
- establish autonomous verified PR integration ([#3](https://github.com/lhajoosten/stream-io/pull/3)) by [@lhajoosten](https://github.com/lhajoosten)
- define Rust engine and C++ reference boundary ([#6](https://github.com/lhajoosten/stream-io/pull/6)) by [@lhajoosten](https://github.com/lhajoosten)
- preserve local Windows API probe evidence ([#7](https://github.com/lhajoosten/stream-io/pull/7)) by [@lhajoosten](https://github.com/lhajoosten)
- add project, contribution, ownership and private-source guides ([#32](https://github.com/lhajoosten/stream-io/pull/32)) by [@lhajoosten](https://github.com/lhajoosten)
- document the pinned native decoder test ([#36](https://github.com/lhajoosten/stream-io/pull/36)) by [@lhajoosten](https://github.com/lhajoosten)
- separate laptop controls from native video ([#71](https://github.com/lhajoosten/stream-io/pull/71)) by [@lhajoosten](https://github.com/lhajoosten)
- document the laptop UI style guide ([#85](https://github.com/lhajoosten/stream-io/pull/85)) by [@lhajoosten](https://github.com/lhajoosten)
- specify native connection observability ([#91](https://github.com/lhajoosten/stream-io/pull/91)) by [@lhajoosten](https://github.com/lhajoosten)
- document native Windows packaging and private delivery ([#92](https://github.com/lhajoosten/stream-io/pull/92)) by [@lhajoosten](https://github.com/lhajoosten)
- specify the host picker and connection controls ([#97](https://github.com/lhajoosten/stream-io/pull/97)) by [@lhajoosten](https://github.com/lhajoosten)
- specify local health and optional metrics export ([#99](https://github.com/lhajoosten/stream-io/pull/99)) by [@lhajoosten](https://github.com/lhajoosten)
- specify owner-approved lan device enrollment ([#111](https://github.com/lhajoosten/stream-io/pull/111)) by [@lhajoosten](https://github.com/lhajoosten)
- define the manual physical-test handoff ([#116](https://github.com/lhajoosten/stream-io/pull/116)) by [@lhajoosten](https://github.com/lhajoosten)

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
- localize hosted surface fixture stalls ([#90](https://github.com/lhajoosten/stream-io/pull/90)) by [@lhajoosten](https://github.com/lhajoosten)
- probe inbox software H.264 round trip ([#93](https://github.com/lhajoosten/stream-io/pull/93)) by [@lhajoosten](https://github.com/lhajoosten)
- paint decoded frames in a native pane ([#95](https://github.com/lhajoosten/stream-io/pull/95)) by [@lhajoosten](https://github.com/lhajoosten)
- paint decoded frames beside offline controls ([#96](https://github.com/lhajoosten/stream-io/pull/96)) by [@lhajoosten](https://github.com/lhajoosten)
- verify native fixture stop and restart ([#101](https://github.com/lhajoosten/stream-io/pull/101)) by [@lhajoosten](https://github.com/lhajoosten)
- probe pinned Tauri split layout ([#103](https://github.com/lhajoosten/stream-io/pull/103)) by [@lhajoosten](https://github.com/lhajoosten)
- remeasure hosted Tauri split on restore ([#105](https://github.com/lhajoosten/stream-io/pull/105)) by [@lhajoosten](https://github.com/lhajoosten)
- prove fixed native preview menu intents ([#106](https://github.com/lhajoosten/stream-io/pull/106)) by [@lhajoosten](https://github.com/lhajoosten)
- play a fixed native clip beside hosted controls ([#107](https://github.com/lhajoosten/stream-io/pull/107)) by [@lhajoosten](https://github.com/lhajoosten)
- preserve active native preview across window changes ([#108](https://github.com/lhajoosten/stream-io/pull/108)) by [@lhajoosten](https://github.com/lhajoosten)
- fence stale preview workers and failed setup ([#109](https://github.com/lhajoosten/stream-io/pull/109)) by [@lhajoosten](https://github.com/lhajoosten)
- prove synthetic enrollment revocation ([#113](https://github.com/lhajoosten/stream-io/pull/113)) by [@lhajoosten](https://github.com/lhajoosten)
- reject wrong tls role and endpoint ([#114](https://github.com/lhajoosten/stream-io/pull/114)) by [@lhajoosten](https://github.com/lhajoosten)
- replay continuous offline cadence evidence ([#118](https://github.com/lhajoosten/stream-io/pull/118)) by [@lhajoosten](https://github.com/lhajoosten)
- verify native repeat paint stays non-unique ([#119](https://github.com/lhajoosten/stream-io/pull/119)) by [@lhajoosten](https://github.com/lhajoosten)
- limit expensive pull request runs ([#120](https://github.com/lhajoosten/stream-io/pull/120)) by [@lhajoosten](https://github.com/lhajoosten)
- add opt-in self-hosted runner smoke check ([#121](https://github.com/lhajoosten/stream-io/pull/121)) by [@lhajoosten](https://github.com/lhajoosten)
