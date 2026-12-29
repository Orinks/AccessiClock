# AccessiClock pack contract

Use one folder per pack. The folder name is its persistent ID. Use a fresh name to install a variant. Select **Packs → Import pack folder** or **Import ZIP** (one pack, at most 2,048 entries and 512 MiB unpacked) and then **Apply settings**. Import copies referenced files only, refuses overwrites and validates decoder headers before installing. Manual installs go in the user data directory under `clocks/<id>`. Refresh the catalog after changing files.

Use **Remove a user pack** to move an inactive installed folder into `clocks/.removed`. Restore it by moving it back under its original folder name and refreshing. Bundled packs stay in place.

## Native clock.json

Keep the existing top-level `name` and `version` strings, optional `author` and `description`, and a `sounds` map from IDs to relative files. Use WAV, MP3, Ogg Vorbis or FLAC. The two optional mechanical pack IDs are `ambient` and `tock`.

```json
{
  "name": "Workshop",
  "version": "1.0.0",
  "author": "Example",
  "description": "Example file layout",
  "sounds": {
    "hour": "hour.wav",
    "half_hour": "half_hour.wav",
    "quarter_hour": "quarter_hour.wav",
    "preview": "preview.wav",
    "startup": "startup.wav",
    "alarm": "alarm.wav",
    "tick": "minute.wav",
    "ambient": "ambient.wav",
    "tock": "tock.wav"
  }
}
```

The minute tick precedes scheduled chimes and uses chime volume. Opt-in continuous ticking uses a separate mixer channel, mute and volume. When present, ambient loops the complete decoded file including trailing silence. The limit is 5,760,000 decoded samples. Without a loop, tock enables alternating tick and tock once per second. Older packs without either sound use a short built-in click. Continuous playback uses one source at a time. The prototype ambient_tick and ambient_tock one-shot names also work. Quiet hours silence both tick modes. Missing declared files invalidate a pack. Missing requested cues appear in Status. A missing minute tick is skipped independently. Chimes and alarms can use the default pack if the selected pack or cue is unavailable.

## Steve’s Talking Clock

Import an extracted folder of authorized WAV files. The loader matches case-insensitive file stems against the file inventories in `concatenation.txt` bundled with [Steve's Talking Clock 2.06](https://clock.steve-audio.net/index.php), referenced in the [author’s manual](https://clock.steve-audio.net/readme.txt). No installer runs during import. No third-party voice assets are included.

The file lists describe methods 1–10. The implementation identifies simple, traditional, digits, full numbers, natural, Big Ben, cuckoo, hourly, split and Danish sets. It validates the 12-hour vocabulary and plans a sequence before opening clips. A missing 24-hour word reports the exact unavailable clip on demand. Multi-folder voice archives are rejected so no voice is silently discarded. Choose the imported folder under **Time voice**. The system voice still reads dates and alarm text. Scheduled quarter readings can use announcement.wav. Hour readings can use hour1.wav and hour2.wav. Optional h.wav and m.wav follow spoken units.

The reference lists filenames and roles, without a complete algorithm. The sequence tests document our interpretation, including unpadded digit hours, optional 00 at zero minutes, omitted AM/PM in 24-hour mode, whole-hour cuckoo and hourly playback and quarter-only Big Ben. Other times for these limited methods report an error. Big Ben strike counts, Danish wording, leading o, optional units, cue order and traditional ty joins are provisional until checked with authorized voices. No claim of bit-for-bit parity with the original program, VAL extensions, per-interval voices, or Steve’s optional alarm-specific announcement sequence. Check real recordings before relying on a particular voice.

## Verify the mechanical packs

The [audio branch](https://github.com/Orinks/AccessiClock/tree/7b92fdb2e56090596985fb62ec2d32a2ed36eb35/src/accessiclock/clocks) is an independent fixture. The Rust tree contains no copies. To exercise the actual manifests, use a separate checkout and run this from the Rust branch.

```sh
git fetch origin codex/mechanical-clock-packs
git worktree add --detach ../clock-assets 7b92fdb2e56090596985fb62ec2d32a2ed36eb35
ACCESSICLOCK_FIXTURES=../clock-assets/src/accessiclock/clocks cargo test --locked -- --include-ignored
```

The integration test installs each folder into a temporary user directory and checks format, non-silence, shared alarm samples and exact repetition of both 480,000-frame loops. For GUI testing import the folders individually, choose Apply, use F5 for the pack demonstration and enable continuous ticking under Chimes. The stock Windows package includes only the packs present under the checkout's `src/accessiclock/clocks` at build time.
