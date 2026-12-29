use crate::clock::Settings;
use anyhow::{Context, Result};
use rodio::{
    Decoder, DeviceSinkBuilder, MixerDeviceSink, Player,
    cpal::{
        self,
        traits::{DeviceTrait, HostTrait},
    },
};
use std::{
    fs::File,
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
};

pub type Outputs = Vec<(String, String)>;
pub fn device_id(saved: &str, items: &Outputs) -> String {
    if items.iter().any(|(id, _)| id == saved) {
        return saved.into();
    }
    items
        .iter()
        .find(|(_, label)| label == saved)
        .map(|(id, _)| id.clone())
        .unwrap_or_else(|| saved.into())
}

// Share discovery with the settings form. Only the playback worker waits,
// and only on the first non-default output. No dependency on GUI timer order.
struct DeviceList {
    updates: Receiver<Outputs>,
    items: Option<Outputs>,
}
impl DeviceList {
    fn resolve(&mut self, saved: &str, timeout: std::time::Duration) -> String {
        if saved.is_empty() {
            return String::new();
        }
        if self.items.is_none() {
            self.items = Some(self.updates.recv_timeout(timeout).unwrap_or_default());
        }
        for list in self.updates.try_iter() {
            self.items = Some(list)
        }
        device_id(saved, self.items.as_ref().unwrap())
    }
}
pub fn devices() -> Vec<(String, String)> {
    let mut result = vec![(String::new(), "System default".into())];
    if let Ok(list) = cpal::default_host().output_devices() {
        for d in list {
            if let Ok(id) = d.id() {
                let name = d
                    .description()
                    .map(|v| v.name().to_string())
                    .unwrap_or_else(|_| id.to_string());
                result.push((id.to_string(), name));
            }
        }
    }
    result
}
fn with_fallback<T>(
    device: &str,
    open: impl Fn(&str) -> Result<T>,
    warn: impl FnOnce(String),
) -> Result<T> {
    match open(device) {
        Err(e) if !device.is_empty() => {
            let default = open("")?;
            warn(format!(
                "Selected device unavailable ({e}). Using system default"
            ));
            Ok(default)
        }
        other => other,
    }
}
fn output(device: &str) -> Result<MixerDeviceSink> {
    if !device.is_empty() {
        let id = device.parse().ok().context("Invalid output device ID")?;
        let d = cpal::default_host()
            .device_by_id(&id)
            .context("Selected output disconnected. Choose System default")?;
        return Ok(DeviceSinkBuilder::from_device(d)?.open_sink_or_fallback()?);
    }
    Ok(DeviceSinkBuilder::open_default_sink()?)
}

#[cfg(windows)]
pub fn voices() -> Result<Vec<String>> {
    let prism = prismer::Prism::new()?;
    let voice = prism.create(prismer::BackendId::SAPI)?;
    voice.initialize()?;
    Ok(voice.voices()?.into_iter().map(|v| v.name).collect())
}

#[cfg(windows)]
fn speak(player: &Player, text: &str, s: &Settings) -> Result<()> {
    let prism = prismer::Prism::new()?;
    let voice = prism.create(prismer::BackendId::SAPI)?;
    voice.initialize()?;
    if !s.system_voice.is_empty() {
        let id = voice
            .voices()?
            .into_iter()
            .find(|v| v.name == s.system_voice)
            .context("Saved SAPI voice unavailable")?
            .id;
        voice.set_voice(id)?;
    }
    voice.set_rate((s.speech_rate as f32 - 50.) / 250.)?;
    let mut samples = vec![];
    let mut format = None;
    voice.speak_to_memory(text, |chunk, c, r| {
        samples.extend_from_slice(chunk);
        format.get_or_insert((c, r));
    })?;
    let (channels, rate) = format.context("Empty speech")?;
    player.append(rodio::buffer::SamplesBuffer::new(
        u16::try_from(channels)?.try_into()?,
        u32::try_from(rate)?.try_into()?,
        samples,
    ));
    Ok(())
}

#[cfg(not(windows))]
fn speak(player: &Player, text: &str, s: &Settings) -> Result<()> {
    use std::process::Command;
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("speech.wav");
    #[cfg(target_os = "macos")]
    let status = Command::new("say")
        .args([
            "-r",
            &s.speech_rate.to_string(),
            "--file-format=WAVE",
            "--data-format=LEI16@22050",
            "-o",
        ])
        .arg(&file)
        .args(["--", text])
        .status()?;
    #[cfg(not(target_os = "macos"))]
    let status = Command::new("espeak-ng")
        .args(["-s", &s.speech_rate.to_string(), "-w"])
        .arg(&file)
        .args(["--", text])
        .status()
        .context("Install espeak-ng for speech")?;
    anyhow::ensure!(status.success(), "Speech synthesis failed");
    player.append(Decoder::try_from(File::open(file)?)?);
    Ok(())
}
// Decode once, with a bounded allocation. Repeating the entire source keeps
// trailing silence in the beat and eliminates UI timer jitter at loop joins.
fn ambient_loop(path: PathBuf) -> Result<impl rodio::Source<Item = f32>> {
    use rodio::Source;
    const MAX_SAMPLES: usize = 48_000 * 2 * 60;
    let decoder = Decoder::try_from(File::open(path)?)?;
    let (channels, rate) = (decoder.channels(), decoder.sample_rate());
    let samples: Vec<_> = decoder.take(MAX_SAMPLES + 1).collect();
    anyhow::ensure!(
        !samples.is_empty() && samples.len() <= MAX_SAMPLES,
        "Invalid or oversized ambient loop"
    );
    Ok(rodio::buffer::SamplesBuffer::new(channels, rate, samples).repeat_infinite())
}

// Construct two one-second slots on the mixer clock. GUI delays and TTS
// synthesis cannot stretch the beat of a running pair.
fn pair(paths: Option<[PathBuf; 2]>) -> Result<rodio::buffer::SamplesBuffer> {
    let channels = 1.try_into().unwrap();
    let rate = 48000.try_into().unwrap();
    let mut data = Vec::with_capacity(96000);
    for i in 0..2 {
        if let Some(files) = &paths {
            let decoded = Decoder::try_from(File::open(&files[i])?)?;
            data.extend(
                rodio::source::UniformSourceIterator::new(decoded, channels, rate).take(48000),
            );
        } else {
            data.extend(click(i == 1));
        }
        data.resize((i + 1) * 48000, 0.);
    }
    Ok(rodio::buffer::SamplesBuffer::new(channels, rate, data))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Channel {
    Cue,
    Voice,
    Ambient,
}
pub enum Sound {
    Loop(PathBuf),
    Clips(Vec<PathBuf>),
    Speech(String),
    Pair(Option<[PathBuf; 2]>),
}
enum Request {
    SilenceTick,
    Play {
        sound: Sound,
        level: u8,
        settings: Box<Settings>,
        channel: Channel,
    },
    Stop,
}
pub struct Audio {
    tx: SyncSender<Request>,
    pub errors: Receiver<String>,
}
impl Audio {
    pub fn new(updates: Receiver<Outputs>) -> Self {
        let (tx, rx) = mpsc::sync_channel(24);
        let (report, errors) = mpsc::channel();
        std::thread::spawn(move || {
            let mut devices = DeviceList {
                updates,
                items: None,
            };
            let mut sink = None;
            let mut current = String::new();
            let mut queue: Option<Player> = None;
            let mut tick: Option<Player> = None;
            let mut voice: Option<Player> = None;
            while let Ok(request) = rx.recv() {
                if matches!(request, Request::SilenceTick) {
                    if let Some(player) = &tick {
                        player.skip_one()
                    }
                    continue;
                }
                let Request::Play {
                    sound,
                    level,
                    settings,
                    channel,
                } = request
                else {
                    queue = None;
                    tick = None;
                    voice = None;
                    sink = None;
                    continue;
                };
                let result = (|| -> Result<()> {
                    let device = devices.resolve(
                        &settings.audio_device_name,
                        std::time::Duration::from_secs(2),
                    );
                    if sink.is_none() || current != device {
                        let stream = with_fallback(&device, output, |msg| {
                            let _ = report.send(msg);
                        })?;
                        current = device;
                        queue = Some(Player::connect_new(stream.mixer()));
                        tick = Some(Player::connect_new(stream.mixer()));
                        voice = Some(Player::connect_new(stream.mixer()));
                        sink = Some(stream);
                    }
                    let target = match channel {
                        Channel::Cue => &queue,
                        Channel::Voice => &voice,
                        Channel::Ambient => &tick,
                    };
                    let player = target.as_ref().context("No output")?;
                    if channel == Channel::Ambient && !player.empty() {
                        return Ok(());
                    }
                    // Volume belongs to the queued source, never to a shared player.
                    use rodio::Source;
                    let gain = f32::from(level) / 100.;
                    match sound {
                        Sound::Loop(path) => player.append(ambient_loop(path)?.amplify(gain)),
                        Sound::Pair(paths) => {
                            player.append(pair(paths)?.repeat_infinite().amplify(gain))
                        }
                        Sound::Clips(paths) => {
                            let clips = paths
                                .into_iter()
                                .map(|p| -> Result<_> {
                                    Ok(Decoder::try_from(File::open(&p).with_context(|| {
                                        format!("Cannot open {}", p.display())
                                    })?)?)
                                })
                                .collect::<Result<Vec<_>>>()?;
                            for clip in clips {
                                player.append(clip.amplify(gain))
                            }
                        }
                        Sound::Speech(text) => {
                            // Render into a separate queue source so alarm and chime levels remain independent.
                            let (speech, source) = Player::new();
                            speak(&speech, &text, &settings)?;
                            speech.detach();
                            player.append(source.amplify(gain));
                        }
                    }
                    Ok(())
                })();
                if let Err(e) = result {
                    let _ = report.send(format!("{e:#}"));
                }
            }
        });
        Self { tx, errors }
    }
    pub fn play(&self, s: &Settings, sound: Sound, level: u8, channel: Channel) -> Result<()> {
        if level > 0 {
            self.tx
                .try_send(Request::Play {
                    sound,
                    level,
                    settings: Box::new(s.clone()),
                    channel,
                })
                .map_err(|_| anyhow::anyhow!("Playback queue unavailable"))?
        }
        Ok(())
    }
    pub fn silence_tick(&self) {
        let _ = self.tx.try_send(Request::SilenceTick);
    }
    pub fn stop(&self) {
        let _ = self.tx.try_send(Request::Stop);
    }
}

// A brief damped mechanical impulse for packs predating the ambient fields.
fn click(tock: bool) -> rodio::buffer::SamplesBuffer {
    let frequency = if tock { 860.0 } else { 1250.0 };
    let samples = (0..1440)
        .map(|i| {
            let time = i as f32 / 48000.;
            let phase = time * std::f32::consts::TAU * frequency;
            (-time * 220.).exp() * (phase.sin() * 0.55 + (phase * 2.38).sin() * 0.22)
        })
        .collect::<Vec<f32>>();
    rodio::buffer::SamplesBuffer::new(1.try_into().unwrap(), 48000.try_into().unwrap(), samples)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_clicks_are_short_distinct_and_bounded() {
        let a: Vec<_> = click(false).collect();
        let b: Vec<_> = click(true).collect();
        assert_ne!(a, b);
        assert_eq!(a.len(), 1440);
        assert!(a.iter().chain(&b).all(|s| s.abs() < 1.0))
    }
    #[test]
    #[ignore = "set ACCESSICLOCK_FIXTURES to the independent mechanical packs directory"]
    fn mechanical_pack_integration() -> Result<()> {
        use crate::packs::{self, Catalog};
        use rodio::Source;
        let root = PathBuf::from(
            std::env::var_os("ACCESSICLOCK_FIXTURES").context("Missing fixture folder")?,
        );
        let user = tempfile::tempdir()?;
        let mut previous = None;
        for id in ["maple_desk", "oak_hall"] {
            let installed = packs::import(&root.join(id), user.path(), &Catalog::new())?;
            assert_eq!(installed, id);
            let pack = packs::Pack::load(&user.path().join(id))?;
            for key in [
                "tick",
                "tock",
                "alarm",
                "quarter_hour",
                "half_hour",
                "hour",
                "startup",
                "preview",
            ] {
                let decoder = Decoder::try_from(File::open(pack.resolve(key)?)?)?;
                assert_eq!(decoder.sample_rate().get(), 48000);
                assert_eq!(decoder.channels().get(), 1);
                let data: Vec<_> = decoder.collect();
                assert!(data.iter().any(|v| v.abs() > 0.001), "{id} {key} silent");
                if key == "alarm" {
                    if let Some(first) = previous.take() {
                        assert_eq!(data, first)
                    }
                    previous = Some(data);
                }
            }
            let original: Vec<_> =
                Decoder::try_from(File::open(pack.resolve("ambient")?)?)?.collect();
            assert_eq!(original.len(), 480000);
            let repeated: Vec<_> = ambient_loop(pack.resolve("ambient")?)?
                .take(960000)
                .collect();
            assert_eq!(repeated.len(), 960000);
            assert!(
                repeated
                    .chunks_exact(original.len())
                    .all(|cycle| cycle == original)
            );
        }
        Ok(())
    }
    #[test]
    fn absent_saved_device_uses_default() {
        let mut warning = None;
        let opened = with_fallback(
            "unplugged",
            |id| {
                anyhow::ensure!(id.is_empty(), "Disconnected");
                Ok("default")
            },
            |w| warning = Some(w),
        )
        .unwrap();
        assert_eq!(opened, "default");
        assert!(warning.unwrap().contains("Using system default"));
    }
    #[test]
    fn fallback_pairs_stay_one_second_apart() {
        let data: Vec<_> = pair(None).unwrap().collect();
        assert_eq!(data.len(), 96000);
        assert!(data[1440..48000].iter().all(|v| *v == 0.));
        assert_eq!(data[48000..49440], click(true).collect::<Vec<_>>());
    }
    #[test]
    fn startup_waits_for_named_headset_without_false_fallback() {
        use std::time::Duration;
        let (tx, updates) = mpsc::channel();
        let mut list = DeviceList {
            updates,
            items: None,
        };
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            tx.send(vec![("wasapi:42".into(), "My Headset".into())])
                .unwrap();
        });
        let device = list.resolve("My Headset", Duration::from_secs(2));
        let opened = with_fallback(
            &device,
            |id| {
                anyhow::ensure!(id == "wasapi:42", "wrong output");
                Ok(())
            },
            |_| panic!("unexpected warning"),
        );
        assert!(opened.is_ok());
        assert_eq!(list.resolve("wasapi:42", Duration::ZERO), "wasapi:42");
    }
    #[test]
    fn slow_device_list_can_recover_after_timeout() {
        let (tx, updates) = mpsc::channel();
        let mut list = DeviceList {
            updates,
            items: None,
        };
        assert_eq!(
            list.resolve("My Headset", std::time::Duration::ZERO),
            "My Headset"
        );
        tx.send(vec![("alsa:headset".into(), "My Headset".into())])
            .unwrap();
        assert_eq!(
            list.resolve("My Headset", std::time::Duration::ZERO),
            "alsa:headset"
        );
    }
}
