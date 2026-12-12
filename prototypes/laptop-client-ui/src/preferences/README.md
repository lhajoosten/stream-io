# Playback preferences in the local rehearsal

## Streaming targets

Choose a preset on the laptop in **Preferences → Streaming** after pairing.
The rehearsal checks the request at the next explicit start. Only the local
illustration runs. Resolution, frame rate and bitrate are requests, and
actual stream measurements remain unavailable.

| Preset | Target | Requested bitrate | Intent |
| --- | --- | --- | --- |
| Balanced | 1920 × 1080 at 60 fps | 8 Mb/s | Balance detail and response |
| Low Latency | 1920 × 1080 at 60 fps | 5 Mb/s | Request less data at the expense of detail |
| High Quality | 1920 × 1080 at 60 fps | 12 Mb/s | Favor detail at a higher bandwidth cost |

These synthetic values test selection, persistence and fallback. They do
not configure an encoder, change the gaming PC’s display or replace the
[playable LAN acceptance run](../../../../docs/spec/001-playable-lan.md).
Comparing quality or latency requires the same approved motion workload on
a real pair. No pair has been qualified here for 1440p60.

In **Session settings**, **Save as working** records the user's choice for
this rehearsal pair. To try the failure path, save Low Latency, disconnect,
choose High Quality and simulate the 8 Mb/s limit. The limit lasts until
restart or until cleared. A request over the limit stays visible but cannot
apply. Confirm the previous preset or another supported target before
trying again. The same check applies to a saved preset.

## Audio and reset

The laptop starts muted at 70%. Volume and mute are immediate local
preferences. Each session needs separate audio approval on the gaming PC
and an explicit simulated output on the laptop. Removing an output pauses
sound in the model and preserves the picture and mute choice. Reconnecting
an output makes it available again. Selecting it resumes the model.
Disconnecting discards the route. No playback or microphone device opens.

**General → Preview reset** lists the effects before confirmation. The
gaming PC can reset its own appearance. The laptop also offers this preview
in **Session settings**. Confirming restores Ocean Depths, mutes local
playback at 70% and clears the saved preset. The session keeps its output,
request and permissions. If the next request differs, both are shown and
**Save as working** waits until the next session tries Balanced. With
storage unavailable, previous choices may return after reload. Forgetting
the pair clears its quality choices and keeps volume, mute and appearance
on their respective devices.

Run `npm run build` and `npm test -- tests/preferences.spec.ts` from the UI
directory with all Everyday play components integrated. The tests use the
normal browser entry point. Windows audio continuity, hardware capabilities
and performance still need native verification.
