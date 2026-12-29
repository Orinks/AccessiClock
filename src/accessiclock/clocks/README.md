# Mechanical clock packs

**Maple Desk Clock** (`maple_desk`) has the close, crisp sound of a small
wooden case and a brass bell. **Oak Hall Grandfather Clock** (`oak_hall`)
has a lower, hollow return stroke and a bronze gong heard across a room.
Both use the same twin-bell alarm so it stays recognizable when you change
clocks. The quarter is the highest strike, the half hour is lower and the
hour is lowest. No voices are embedded.

## Use a pack

If the name is already in the **Clock** selector, select it and press
**F5**. You should hear a tick, a tock and an hour strike. **Test Alarm**
plays the shared ring and can also speak your configured alarm text.

For a separate ZIP in the wxPython app, open **Settings**, choose
**Advanced** and find the **Clocks** path under **Data Locations**.
Close the app, then extract the pack folder directly into that path.
For example, the manifest should be at `clocks/maple_desk/clock.json`.
Keep any existing packs. Restart AccessiClock and select the new name.

The source build scans `src/accessiclock/clocks`. The **Import** command
in **Clock → Manage Clocks** copies one ZIP at a time into **User Clocks**.
That directory is scanned only when the bundled clocks directory is absent.
If an import succeeds but the name is missing, use the **Clocks** path above.

## Playback contract

Each folder name is the pack ID. The `sounds` object in `clock.json` maps
each key to a relative filename. These two packs use `<key>.wav` for every
key. All files are mono 48 kHz, signed 16-bit PCM WAV.

| Key | Seconds | Playback |
| --- | ---: | --- |
| `preview` | 3.40 | F5 demonstration, including one hour strike |
| `hour` | 1.35 | One strike. For hour counts, play 1 to 12 times in sequence. |
| `half_hour` | 1.05 | One distinct half-hour strike |
| `quarter_hour` | 0.75 | One strike. The scheduler supplies the quarter count. |
| `startup` | 1.12 | Two quick contacts followed by a soft bell |
| `alarm` | 3.60 | One burst of ringing with its decay, identical in both packs |
| `tick` | 0.40 | One-shot minute cue |
| `tock` | 0.40 | Optional isolated return stroke |
| `ambient` | 10.00 | Optional continuous tick and tock loop |

The wxPython scheduler uses `tick` for the minute cue and does not play a
continuous loop. For the Rust port, keep background ticking off by default.
If enabled, loop `ambient` over frames 0 through 479999 without a gap.
The first tick is 20 ms in, followed by a tock one second later. The loop
contains five full pairs. The quiet space at the end
is part of the beat. Keep the loop on a separate gain control and respect
quiet hours. A player can instead alternate `tick` and `tock` at one-second
intervals. Use only one continuous source at a time. Older packs can omit
both optional keys.

## Origin and license

These two packs use original Foley generated with OpenAI Sound for
AccessiClock. The five sources were a desk escapement, a pendulum, a brass
bell, a coiled gong and a twin-bell alarm. Editing included mono mixing,
equalization, pitch and decay adjustment, onset alignment and level
matching. No external samples, tunes or speech were used.

The two packs and this guide use the project's MIT license.

Copyright (c) 2026 AccessiClock contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
