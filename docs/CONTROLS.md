# Controls & Input Mapping (Touch, Xbox/Android Gamepad, Mouse & Keyboard)

All three input modes route through `crates/client/src/input.rs` (`InputRouter`) into one shared `SemanticUiAction` enum. Every screen, menu, deck-builder, trade window, and duel action is 100% reachable from any single input device.

- **Auto-switching prompts:** HUD glyphs switch automatically to Touch, Gamepad, or Mouse & Keyboard based on the last input event or controller hot-plug.
- **Generic button glyphs:** Controller prompts render our own clean generic glyphs (`[A]`, `[B]`, `[X]`, `[Y]`, `[LB]`, `[RB]`, `[LT]`, `[RT]`) — never trademarked Microsoft/Xbox logos.
- **Hot-plugging & remapping:** Connecting or disconnecting a Bluetooth/USB controller (Android `GameActivity` / Windows XInput via `gilrs`) updates `InputMode` live without pausing or losing match state. All gamepad and keyboard bindings are remappable via `GamepadBindings::rebind` and `KeyboardBindings::rebind`.

## Unified Mapping Table

| Semantic Action | Touch (Android Phone/Tablet) | Gamepad (Xbox / Android TV / Windows XInput) | Mouse & Keyboard (Windows) |
| --- | --- | --- | --- |
| `Select` / `Confirm` | Tap | `[A]` (South) | Left-click / `Enter` |
| `Back` / Cancel | Back gesture / Back button | `[B]` (East) | `Esc` |
| `Inspect` card | Long-press card | `[Y]` (North) or Right Stick tilt/press | Right-click |
| `PlayCard` | Drag card from hand onto board | `[A]` on focused hand card | Drag card or click playable card |
| `Target` | Tap valid highlighted target | Move focus to target + `[A]` | Left-click highlighted target |
| `PassPriority` | Tap Pass, or Discard to choose a required discard | `[X]` (West) | `Space` |
| `AttackAll` | Tap "Attack All" button | Action Bar focus or remapped shortcut | `A` |
| `NoBlocks` | Tap "No Blocks" button | Action Bar focus or remapped shortcut | `N` |
| `ToggleFullControl` | Tap Full Control badge | `[VIEW]` (Select) | `F` |
| `OpenMenu` | Tap Menu icon | `[MENU]` (Start) | `Esc` |
| `NavigateUp/Down/Left/Right` | Direct tap | D-Pad / Left Stick (0.45 deadzone) | Arrow keys |
| `CycleZoneNext` / `Prev` | Direct tap on zone | `[RB]` / `[LB]` | `Tab` |
| `ScrollHandLeft` / `Right` | Swipe hand left / right | `[LT]` / `[RT]` | Mouse wheel scroll |
| `SelectHandSlot(0..8)` | Tap card in hand | D-Pad Left/Right in Hand zone | Number keys `1`–`9` |

## Focus-Based Navigation & Android TV Remotes

When `InputMode::Gamepad` is active (or on `LayoutProfile::AndroidTv`), a high-contrast visible focus ring highlights the active `FocusTarget { zone, index }` across five zones: `Hand`, `PlayerBoard`, `OpponentBoard`, `Stack`, and `ActionBar`. Basic Android TV D-pad remotes (Up/Down/Left/Right + Select + Back) can reach every action via the `ActionBar` zone without needing shoulder buttons.

## Unified focus navigation (v0.7.1)

Every screen renders all interactive controls with a UiAction. Left/Right (D-pad, arrow keys) move to the previous/next control; Up/Down move to the nearest control above or below. Tab and Shift+Tab move one control at a time, and the controller bumpers jump six controls. The left analog stick also moves focus. The focused control has a cyan outline, and the screen scrolls to keep it visible.

- **Activate:** Xbox A / Enter / Numpad Enter.
- **Back:** Xbox B / Esc. Closes card inspection first, then the active overlay, then leaves the screen.
- **Inspect:** Xbox Y / I toggles an enlarged view of the focused card. Tapping a booster card also inspects it.
- **Scroll:** LT/RT, Page Up/Page Down, mouse wheel, or touch drag.
- **Match shortcuts:** Space/X pass priority, T attacks with all, N declares no blocks, F toggles Auto-Pass, L opens All Legal Moves, and 1–9 select hand slots. Start moves focus to the Main Menu button.
- Tutorials and target pickers keep focus inside the open overlay.


## Android match controls

Pass stays centred while you scroll the battlefield. The bar moves inside the available screen when Android changes its navigation area or the device rotates. When a discard is required, tap **Discard** and choose a card.

On a phone, **Back** closes an inspection, tutorial or picker first. During play it focuses **Menu** and keeps the match connected. Tap **Menu** or confirm that selection to leave.

An attack highlights its source card and shows its name. A hit travels to the life badge and shows damage after prevention. Open **Moves** to review the last hits, including with reduced motion enabled. The results screen also keeps the recap.
