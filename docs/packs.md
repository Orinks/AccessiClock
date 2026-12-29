# AccessiClock pack contract

Use one folder per pack. The folder name is its persistent ID. Use a fresh name to install a variant. Select **Packs → Import pack folder** or **Import ZIP** (one pack, at most 2,048 entries and 512 MiB unpacked) and then **Apply settings**. Import copies referenced files only, refuses overwrites and validates decoder headers before installing. Manual installs go in the user data directory under `clocks/<id>`. Refresh the catalog after changing files.

Use **Remove a user pack** to move an inactive installed folder into `clocks/.removed`. Restore it by moving it back under its original folder name and refreshing. Bundled packs stay in place.

## Native clock.json

Keep the existing top-level `name` and `version` strings, optional `author` and `description`, and a `sounds` map from IDs to relative files. Use WAV, MP3, Ogg Vorbis or FLAC. The only new sound IDs are optional `ambient_tick` and `ambient_tock`.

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
    "ambient_tick": "tick.wav",
    "ambient_tock": "tock.wav"
  }
}
```

The minute tick precedes scheduled chimes and uses chime volume. Opt-in continuous ticking uses a separate mixer channel, mute and volume. Even seconds play ambient_tick and odd seconds play ambient_tock. Omit ambient_tock to repeat ambient_tick. Keep both below one second. A busy channel skips a beat. Older packs without either sound use a short built-in click. No audio delivery is required for this fallback. Quiet hours silence both tick modes. Missing declared files invalidate a pack. Missing requested sound IDs appear in Status.

## Steve’s Talking Clock

Import an extracted folder of authorized WAV files. The loader matches case-insensitive file stems against the file inventories in `concatenation.txt` bundled with [Steve's Talking Clock 2.06](https://clock.steve-audio.net/index.php), referenced in the [author’s manual](https://clock.steve-audio.net/readme.txt). No installer runs during import. No third-party voice assets are included.

The file lists describe methods 1–10. The implementation identifies simple, traditional, digits, full numbers, natural, Big Ben, cuckoo, hourly, split and Danish sets. It validates the full vocabulary and plans a sequence before opening clips. Choose the imported folder under **Time voice**. The system voice still reads dates and alarm text. Scheduled quarter readings can use announcement.wav. Hour readings can use hour1.wav and hour2.wav. Optional h.wav and m.wav follow spoken units.

The reference lists filenames and roles, without a complete algorithm. The sequence tests document our interpretation, including unpadded digit hours, 00 at zero minutes, omitted AM/PM in 24-hour mode, whole-hour cuckoo and hourly playback and quarter-only Big Ben. Other times for these limited methods report an error. No claim of bit-for-bit parity with the original program, VAL extensions, per-interval voices, or Steve’s optional alarm-specific announcement sequence. Check real recordings before relying on a particular voice.
