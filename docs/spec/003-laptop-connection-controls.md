# Laptop host picker and connection controls

**Historical design.** The offline browser demo and its test suite were
retired. The proposal and acceptance examples below describe that prototype.
For current controls, see the [Windows client guide](../../apps/laptop/README.md).
The design tracked [#80](https://github.com/lhajoosten/stream-io/issues/80)
and [#128](https://github.com/lhajoosten/stream-io/issues/128).
[Playable LAN](001-playable-lan.md) defines the product acceptance gates,
and the [diagnostics spec](002-connection-diagnostics.md) owns measurement,
health and freshness.

## Baseline and layout

The former demo had three fixed devices, one unavailable, and a single selection. Its states are `idle`, `pending`, `preview` and `error`. Its offline recovery fixtures provided one explicit same-host retry. Dropping the illustration and invalidating the pending timer are synchronous local state changes. Inventory updates, unconfirmed cleanup and real connections remain outside this demo. Keep **Offline demo** visible; copy such as **Connecting to demo host**, **Demo preview active**, and **Local illustration, not video** makes simulation explicit in every view. Test data must not display real addresses, hardware, pairing, bandwidth, authentication or health claims.

Use the [UI style guide](../../apps/laptop/STYLE_GUIDE.md): dark canvas and panels, text-plus-state indicators, one cyan primary action, visible focus, native buttons, and no animation dependency. On narrow windows, stack the picker, status and actions instead of hiding them. Keep essential actions outside the native presentation layer. The landing screen is the picker, not a new splash screen:

```text
Landing                      Connecting                    In-session
[Stream I/O] [Offline demo]  [Stream I/O] [Offline demo]    [Stream I/O] [Offline demo]
Connect to a host            Connect to a host              Demo preview · Host A
[Host A · Available]         [Host A · selected, locked]   [Local illustration, not video]
[Host B · Unavailable]       Connecting to Host A…          [Disconnect] [Connection actions ▾]
[Connect to demo]            [Cancel]                       [Reconnect to Host A] [Switch host…]
```

Show immediate inline progress beside the selected host, with a visible **Cancel** when an attempt can be cancelled. Avoid countdowns or percentage progress without evidence. In-session actions stay compact: **Disconnect** remains directly available; an ordinary button disclosure contains **Reconnect to [host]** and **Switch host…**. Use regular buttons in the disclosure, not a custom menu widget. Expose open/closed state with `aria-expanded`; Escape closes the disclosure and returns focus to its trigger without triggering a transport action.

## Proposed state and action contract

Availability belongs to the selected host inventory, not the live session. Selection alone never connects. Disabled actions have a visible explanation; use native `disabled` when unavailable. The labels below illustrate future workflow; prefix states/action copy with **Demo** or describe the action as simulated in the offline prototype.

| State | Visible text and allowed actions | Focus and announcement |
| --- | --- | --- |
| Loading saved hosts | **Loading saved hosts…**; no fabricated rows or Connect action. Offer retry if loading fails. | Keep the picker heading and one polite status region; do not jump focus when rows arrive. |
| Empty or no available host | **No saved hosts** if there are no rows; otherwise keep unavailable rows and say **No available demo hosts** or **[host] is unavailable**. Keep explanation next to the disabled Connect action. No fake discovery. | Focus stays on the heading or selected row. If a refresh removes the focused row, move to the picker heading and announce the change once. |
| Idle, available selected | Show the selected device by text and pressed state; **Connect to demo** starts one explicit attempt. | Enter/Space selects a host or activates the focused action using native behavior. No connection starts from selection or focus alone. |
| Connecting | **Connecting to [host]…** and **Cancel**. Freeze the attempt host. Disable further Connect and host changes until cancellation or transition. If the attempt times out, show a specific error rather than spin indefinitely. | If the triggering control disappears, focus Cancel. Announce attempt and outcome once, not every spinner tick. |
| Connected / demo active | Name the current host and state. Maintain **Disconnect**, **Reconnect to [host]**, and **Switch host…**; no second active host. Production must not show **Connected** before authenticated success; the demo only shows **Demo preview active**. | Move to a stable session heading or Disconnect if initial controls were replaced; when reconnecting from the same view retain the logical focus target when possible. |
| Reconnecting | **Reconnecting to [same host]…**. Hide old video, prior health and active badge. An explicit Reconnect first closes the old session; a future approved automatic recovery may retry only the same host within a documented bound and expose **Cancel**. Exhaustion becomes Error. | Announce start and terminal result once. Move to Cancel if the triggering action is removed. Never move focus to a newly discovered host. |
| Disconnecting / cancelling / switching | **Disconnecting from [host]…** or **Cancelling connection to [host]…**. Clear prior presentation and diagnostics immediately. No Connect or switch while waiting for teardown. For **Switch host…**, reveal the picker only after confirmed shutdown; it is not permission to start a new connection. | If the focused action is removed, focus the persistent status heading. On confirmed return, restore the previous host row if present, otherwise the picker heading. |
| Error, cleanup confirmed | Distinguish **Could not connect to [host]**, **Connection timed out**, and **Connection lost** with a bounded safe reason. Offer **Retry [host]** only if still available and the previous attempt is closed, otherwise **Back to host picker**. No raw error payload. | Move focus to Retry or the error heading if the initiating control disappeared. Announce the reason once; avoid duplicate polite/alert announcements. |
| Error, cleanup unconfirmed | **Could not confirm the previous session closed.** No Connect, Reconnect, or host switch. Offer a bounded **Retry cleanup** and **Exit client**; exit is not evidence that a session closed. | Focus the cleanup message or action when the old view disappears. Remain accessible instead of trapping the user behind a progress screen. |

Use a persistent polite `role="status"` for transitions by default. Busy indicators may use `aria-busy` on a changing results region, not on the live status itself. Where a view changes, use a programmatically focusable heading without adding it to the normal Tab sequence. When controls remain mounted, do not steal focus on background changes. Convey errors, unavailable reasons and selection without color or motion; honor `prefers-reduced-motion` if motion is added.

## Session ordering and stale results

1. **One intent at a time.** Bind attempt status to the host chosen at Connect and a unique local attempt identity. Match asynchronous results to both and to the phase awaiting them; invalidate an attempt on Cancel, timeout or replacement. Duplicate activation cannot start a second operation. An old completion or error cannot change status, focus, selection, imagery or diagnostics. If a late success created resources, close those resources without reopening its UI.
2. **Close before opening.** Disconnect, Reconnect and Switch all stop the current attempt/session. Clear displayed media and diagnostics before awaiting completion. Treat teardown as complete only after the current attempt/session and its owned resources are confirmed released; a UI timeout is not close confirmation. A timeout ends indefinite progress, enters the cleanup error state, and keeps new connection actions blocked. There is no implicit fallback host and no atomic “switch to B” shortcut.
3. **Reconnect versus switch.** Reconnect is explicit and targets the same host after close verification. Switch closes, returns to the picker, and waits for selection and a fresh Connect. Reopen with the previous row selected only if it still exists; if it disappeared, leave selection empty. If a host becomes unavailable while selected, keep or clear the row as inventory dictates, announce why, and require an explicit new choice before any other connection.
4. **Bounded phases, no fabricated guarantees.** Specify finite connection, retry and cleanup budgets when implementing the demo. Drive their tests with a deterministic clock or deferred fixture outcomes and transition out of a progress view at each deadline. Production values and retry policy require separate native evidence and review. The demo never originates a request beyond its own local app origin, opens an application transport connection, or performs runtime work.

## Acceptance for the next Playwright demo

Extend the former browser flow with deterministic offline fixtures. Assert roles, names, focus, live-region text and observable state rather than private API shape. A real Windows connection is not part of this test.

- **Picker:** loading, empty, unavailable and load-error fixtures have correct text and no enabled Connect. Keyboard-select an available row; assert that selection alone does not start a connection and that updates never silently change target.
- **Connect and cancel:** one keyboard activation enters bounded Connecting, focuses Cancel, and announces the selected host. Double activation remains one attempt. Request Cancel; complete stale success/failure out of order after cancellation and confirm neither restores preview nor overwrites status or focus. Until cleanup confirms, no new attempt can start.
- **Disconnect, reconnect and switch:** activate each action keyboard-only. Verify imagery and stale metrics clear immediately; the active host never changes during close. Reconnect starts a single new attempt to the same host only after close. Switch returns to the picker after close without starting a connection; explicit selection and Connect are required for host B. A late host A event while B is active changes nothing.
- **Failures and focus:** simulate connection timeout, interrupted connection, retry exhaustion, unknown cleanup and changed host inventory. Show a visible next action; do not enable a new Connect while cleanup is unconfirmed. Verify Escape closes only the disclosure and returns focus, and disconnected/removed controls restore focus to a feasible target.
- **Responsive and honest offline:** verify the compact controls at 1280 × 720 and stacking with no horizontal overflow at 320 × 750. Keep visible mode and illustration labels in all derived views. Under reduced motion, check the text and actions remain present with no animation prerequisite. Block and count all requests outside the local origin; expect zero.
