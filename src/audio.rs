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
pub enum Sound {
    Clips(Vec<PathBuf>),
    Speech(String),
    Click(bool),
}
enum Request {
    Play {
        sound: Sound,
        level: u8,
        settings: Box<Settings>,
        ambient: bool,
    },
    Stop,
}
pub struct Audio {
    tx: SyncSender<Request>,
    pub errors: Receiver<String>,
}
impl Audio {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel(24);
        let (report, errors) = mpsc::channel();
        std::thread::spawn(move || {
            let mut sink = None;
            let mut current = String::new();
            let mut queue: Option<Player> = None;
            let mut tick: Option<Player> = None;
            while let Ok(request) = rx.recv() {
                let Request::Play {
                    sound,
                    level,
                    settings,
                    ambient,
                } = request
                else {
                    queue = None;
                    tick = None;
                    sink = None;
                    continue;
                };
                let result = (|| -> Result<()> {
                    if sink.is_none() || current != settings.audio_device_name {
                        let stream = output(&settings.audio_device_name)?;
                        current = settings.audio_device_name.clone();
                        queue = Some(Player::connect_new(stream.mixer()));
                        tick = Some(Player::connect_new(stream.mixer()));
                        sink = Some(stream);
                    }
                    let channel = if ambient { &tick } else { &queue };
                    let player = channel.as_ref().context("No output")?;
                    if ambient && !player.empty() {
                        return Ok(());
                    }
                    // Volume belongs to the queued source, never to a shared player.
                    use rodio::Source;
                    let gain = f32::from(level) / 100.;
                    match sound {
                        Sound::Click(tock) => player.append(click(tock).amplify(gain)),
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
    pub fn play(&self, s: &Settings, sound: Sound, level: u8, ambient: bool) -> Result<()> {
        if level > 0 {
            self.tx
                .try_send(Request::Play {
                    sound,
                    level,
                    settings: Box::new(s.clone()),
                    ambient,
                })
                .map_err(|_| anyhow::anyhow!("Playback queue unavailable"))?
        }
        Ok(())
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
}
