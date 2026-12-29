use crate::{audio, clock::Settings, packs::Catalog};
use std::{cell::RefCell, rc::Rc};
use wxdragon::prelude::*;

pub fn add(s: &BoxSizer, w: &impl WxWidget, weight: i32) {
    s.add(w, weight, SizerFlag::Expand | SizerFlag::All, 5);
}
pub fn button(parent: &Panel, s: &BoxSizer, label: &str) -> Button {
    let b = Button::builder(parent).with_label(label).build();
    add(s, &b, 0);
    b
}
pub fn column() -> BoxSizer {
    BoxSizer::builder(Orientation::Vertical).build()
}
pub fn row() -> BoxSizer {
    BoxSizer::builder(Orientation::Horizontal).build()
}
pub fn page(book: &Notebook, title: &str) -> (Panel, BoxSizer) {
    let panel = Panel::builder(book).build();
    book.add_page(&panel, title, false, None);
    (panel, column())
}
fn label(panel: &Panel, s: &BoxSizer, text: &str) {
    s.add(
        &StaticText::builder(panel).with_label(text).build(),
        0,
        SizerFlag::AlignCenterVertical | SizerFlag::All,
        5,
    );
}
fn field<W: WxWidget>(panel: &Panel, s: &BoxSizer, text: &str, create: impl FnOnce() -> W) -> W {
    let line = row();
    label(panel, &line, text);
    let control = create();
    control.set_name(text);
    control.set_accessibility_label(text);
    add(&line, &control, 1);
    s.add_sizer(&line, 0, SizerFlag::Expand, 0);
    control
}
type Choices = Vec<(String, String)>;
enum Update {
    Devices(Choices),
    #[cfg(windows)]
    Voices(Choices),
    Finished,
}
fn options(values: &[&str]) -> Choices {
    values
        .iter()
        .map(|v| (v.to_string(), v.to_string()))
        .collect()
}
struct Select {
    control: Choice,
    keys: RefCell<Vec<String>>,
}
impl Select {
    fn new(panel: &Panel, s: &BoxSizer, title: &str) -> Rc<Self> {
        let control = field(panel, s, title, || Choice::builder(panel).build());
        Rc::new(Self {
            control,
            keys: RefCell::new(vec![]),
        })
    }
    fn fill(&self, items: Choices) {
        self.control.clear();
        let mut keys = self.keys.borrow_mut();
        keys.clear();
        for (key, label) in items {
            self.control.append(&label);
            keys.push(key)
        }
    }
    fn read(&self) -> String {
        self.control
            .get_selection()
            .and_then(|i| self.keys.borrow().get(i as usize).cloned())
            .unwrap_or_default()
    }
    fn set(&self, value: &str) {
        let mut keys = self.keys.borrow_mut();
        let i = keys.iter().position(|k| k == value).unwrap_or_else(|| {
            keys.push(value.into());
            self.control.append(&format!("Unavailable: {value}"));
            keys.len() - 1
        });
        self.control.set_selection(i as u32);
    }
}
type Read = Box<dyn Fn(&mut Settings)>;
type Write = Box<dyn Fn(&Settings)>;
pub struct Form {
    read: Vec<Read>,
    smoke: bool,
    write: Vec<Write>,
    clock: Rc<Select>,
    voice: Rc<Select>,
    device: Rc<Select>,
    outputs: std::sync::mpsc::Sender<audio::Outputs>,
    discovery: RefCell<Option<std::sync::mpsc::Receiver<Update>>>,
    #[cfg(windows)]
    system: Rc<Select>,
    pub import: Button,
    pub zip: Button,
    pub archive: Button,
    pub test_voice: Button,
    pub reset: Button,
    pub logs: Button,
    pub sound: Choice,
    pub preview: Button,
    pub refresh: Button,
    pub load: Button,
    pub export: Button,
    pub test_alarm: Button,
    pub quiet_start: TextCtrl,
    pub quiet_end: TextCtrl,
}
impl Form {
    pub fn new(
        book: &Notebook,
        smoke: bool,
        outputs: std::sync::mpsc::Sender<audio::Outputs>,
    ) -> Self {
        let mut read: Vec<Read> = vec![];
        let mut write: Vec<Write> = vec![];
        macro_rules! check {
            ($p:expr,$s:expr,$id:ident,$label:expr) => {{
                let c = CheckBox::builder(&$p).with_label($label).build();
                c.set_name($label);
                add(&$s, &c, 0);
                read.push(Box::new(move |v| v.$id = c.is_checked()));
                write.push(Box::new(move |v| c.set_value(v.$id)));
            }};
        }
        macro_rules! edit {
            ($p:expr,$s:expr,$id:ident,$label:expr) => {{
                let c = field(&$p, &$s, $label, || TextCtrl::builder(&$p).build());
                read.push(Box::new(move |v| v.$id = c.get_value().trim().into()));
                write.push(Box::new(move |v| c.change_value(&v.$id)));
                c
            }};
        }
        macro_rules! spin {
            ($p:expr,$s:expr,$id:ident,$label:expr,$min:expr,$max:expr) => {{
                let c = field(&$p, &$s, $label, || {
                    SpinCtrl::builder(&$p)
                        .with_min_value($min)
                        .with_max_value($max)
                        .with_initial_value($min)
                        .build()
                });
                read.push(Box::new(move |v| v.$id = c.value() as _));
                write.push(Box::new(move |v| c.set_value(v.$id.into())));
            }};
        }
        macro_rules! select {
            ($p:expr,$s:expr,$id:ident,$label:expr,$items:expr) => {{
                let c = Select::new(&$p, &$s, $label);
                c.fill($items);
                let input = c.clone();
                let output = c.clone();
                read.push(Box::new(move |v| v.$id = input.read()));
                write.push(Box::new(move |v| output.set(&v.$id)));
                c
            }};
        }
        let (p, s) = page(book, "Alarm and quiet hours");
        check!(p, s, alarm_enabled, "Daily alarm (even during quiet hours)");
        edit!(p, s, alarm_time, "Alarm time (HH:MM, 24-hour)");
        check!(p, s, alarm_sound_enabled, "Play alarm sound");
        edit!(p, s, alarm_spoken_text, "Spoken alarm message");
        let test_alarm = button(&p, &s, "Test alarm");
        check!(
            p,
            s,
            quiet_hours_enabled,
            "Silence scheduled readings, chimes and ticks"
        );
        let quiet_start = edit!(p, s, quiet_start, "Quiet hours start (HH:MM, 24-hour)");
        let quiet_end = edit!(p, s, quiet_end, "Quiet hours end (HH:MM, 24-hour)");
        p.set_sizer(s, true);

        let (p, s) = page(book, "Chimes");
        check!(p, s, chime_hourly, "Hourly chime");
        check!(p, s, chime_half_hour, "Half-hour chime");
        check!(p, s, chime_quarter_hour, "Quarter-hour chime");
        select!(
            p,
            s,
            chime_style,
            "Chime style",
            options(&["classic", "grandfather"])
        );
        check!(p, s, hour_count_chimes, "Count the hours");
        check!(p, s, minute_tick, "Minute tick (chime volume)");
        check!(
            p,
            s,
            ambient_enabled,
            "Continuous tick and tock each second"
        );
        check!(p, s, tick_muted, "Mute continuous ticking");
        p.set_sizer(s, true);

        let (p, s) = page(book, "Audio");
        let device = select!(
            p,
            s,
            audio_device_name,
            "Output device",
            vec![(String::new(), "System default".into())]
        );
        spin!(p, s, volume, "Chime volume (%)", 0, 100);
        spin!(p, s, voice_volume, "Voice volume (%)", 0, 100);
        spin!(p, s, alarm_volume, "Alarm volume (%)", 0, 100);
        spin!(p, s, tick_volume, "Continuous tick volume (%)", 0, 100);
        p.set_sizer(s, true);

        let (p, s) = page(book, "Speech");
        select!(p, s, time_format, "Time format", options(&["12h", "24h"]));
        select!(
            p,
            s,
            announcement_style,
            "Announcement style",
            options(&["simple", "natural", "precise"])
        );
        let interval = Select::new(&p, &s, "Read every (minutes)");
        interval.fill(
            [0, 1, 5, 10, 15, 30, 60]
                .into_iter()
                .map(|n| {
                    (
                        n.to_string(),
                        if n == 0 { "Off".into() } else { n.to_string() },
                    )
                })
                .collect(),
        );
        let input = interval.clone();
        read.push(Box::new(move |v| {
            v.reading_interval = input.read().parse().unwrap_or_default()
        }));
        write.push(Box::new(move |v| {
            interval.set(&v.reading_interval.to_string())
        }));
        #[cfg(windows)]
        let system = {
            select!(
                p,
                s,
                system_voice,
                "System voice",
                vec![(String::new(), "Default SAPI voice".into())]
            )
        };
        spin!(p, s, speech_rate, "Speech rate (50 to 300)", 50, 300);
        let test_voice = button(&p, &s, "Test time voice");
        check!(
            p,
            s,
            announce_on_focus,
            "Speak time when the window gains focus"
        );
        p.set_sizer(s, true);

        let (p, s) = page(book, "Packs");
        let clock = select!(p, s, clock, "Chime pack", vec![]);
        let voice = select!(p, s, voice_pack, "Time voice", vec![]);
        let sound = field(&p, &s, "Preview sound", || Choice::builder(&p).build());
        for id in [
            "preview",
            "hour",
            "half_hour",
            "quarter_hour",
            "startup",
            "tick",
            "alarm",
            "ambient",
            "tock",
        ] {
            sound.append(id)
        }
        sound.set_selection(0);
        let preview = button(&p, &s, "Play selected sound");
        let import = button(&p, &s, "Import pack folder…");
        let zip = button(&p, &s, "Import ZIP…");
        let archive = button(&p, &s, "Remove a user pack…");
        let refresh = button(&p, &s, "Refresh packs and audio devices");
        p.set_sizer(s, true);

        let (p, s) = page(book, "General");
        check!(p, s, play_startup_sound, "Play startup sound");
        check!(p, s, start_minimized, "Start minimized");
        #[cfg(windows)]
        {
            check!(p, s, minimize_to_tray, "Minimize to notification area");
            check!(p, s, start_with_windows, "Start when I sign in to Windows");
            check!(
                p,
                s,
                global_hotkeys_enabled,
                "Enable global speak time shortcut"
            );
            edit!(p, s, speak_time_hotkey, "Global shortcut (e.g. Ctrl+Alt+T)");
        }
        check!(p, s, debug_logging, "Log errors to accessiclock.log");
        let load = button(&p, &s, "Import settings for review…");
        let export = button(&p, &s, "Export settings…");
        let reset = button(&p, &s, "Reset draft to defaults");
        let logs = button(&p, &s, "Open data and logs folder");
        p.set_sizer(s, true);
        Self {
            read,
            smoke,
            write,
            clock,
            voice,
            device,
            outputs,
            discovery: RefCell::new(None),
            #[cfg(windows)]
            system,
            import,
            zip,
            archive,
            test_voice,
            reset,
            logs,
            sound,
            preview,
            refresh,
            load,
            export,
            test_alarm,
            quiet_start,
            quiet_end,
        }
    }
    // Device drivers and speech engines can block during COM initialization.
    // Only the GUI thread updates controls, preserving edits made meanwhile.
    pub fn collect_audio_choices(&self, active: &RefCell<Settings>) {
        let mut pending = self.discovery.borrow_mut();
        if let Some(rx) = pending.as_ref() {
            while let Ok(update) = rx.try_recv() {
                match update {
                    Update::Devices(items) => {
                        let resolve = |value: &str| audio::device_id(value, &items);
                        let selected = resolve(&self.device.read());
                        let mut s = active.borrow_mut();
                        s.audio_device_name = resolve(&s.audio_device_name);
                        drop(s);
                        self.device.fill(items);
                        self.device.set(&selected);
                    }
                    #[cfg(windows)]
                    Update::Voices(items) => {
                        let selected = self.system.read();
                        self.system.fill(items);
                        self.system.set(&selected);
                    }
                    Update::Finished => {
                        *pending = None;
                        break;
                    }
                }
            }
        }
    }
    pub fn refresh(&self, all: &Catalog) {
        self.clock.fill(
            all.iter()
                .filter(|(_, p)| p.method.is_none())
                .map(|(id, p)| (id.clone(), format!("{id} — {}", p.name)))
                .collect(),
        );
        let mut voices = vec![(String::new(), "System speech".into())];
        voices.extend(
            all.iter()
                .filter(|(_, p)| p.method.is_some())
                .map(|(id, p)| (id.clone(), format!("{id} — {}", p.name))),
        );
        self.voice.fill(voices);
        let (tx, rx) = std::sync::mpsc::channel();
        self.discovery.replace(Some(rx));
        let outputs = self.outputs.clone();
        std::thread::spawn(move || {
            let items = audio::devices();
            let _ = outputs.send(items.clone());
            let _ = tx.send(Update::Devices(items));
            #[cfg(windows)]
            {
                let mut voices = vec![(String::new(), "Default SAPI voice".into())];
                for name in audio::voices().unwrap_or_default() {
                    voices.push((name.clone(), name))
                }
                let _ = tx.send(Update::Voices(voices));
            }
            let _ = tx.send(Update::Finished);
        });
    }
    pub fn show(&self, s: &Settings) {
        for (i, f) in self.write.iter().enumerate() {
            if self.smoke {
                crate::trace(true, &format!("Restoring control {i}"))
            }
            f(s)
        }
    }
    pub fn draft(&self, base: &Settings) -> Settings {
        let mut result = base.clone();
        for f in &self.read {
            f(&mut result)
        }
        result
    }
    pub fn focus_device(&self) {
        self.device.control.set_focus()
    }
}
