#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod audio;
mod clock;
mod form;
mod packs;
mod steve;
#[cfg(windows)]
mod windows;
use anyhow::{Context, Result, ensure};
use audio::{Audio, Channel, Sound};
use chrono::{Local, NaiveDate, NaiveDateTime};
use clock::{Scheduler, Settings};
use form::{Form, add, button, column, page, row};
use packs::Catalog;
use std::{
    cell::{Cell, RefCell},
    env, fs,
    io::Write,
    path::PathBuf,
    rc::Rc,
};
use wxdragon::prelude::*;

struct Paths {
    config: PathBuf,
    user: PathBuf,
    bundled: PathBuf,
    #[cfg(windows)]
    portable: bool,
}
impl Paths {
    fn new(portable: bool) -> Result<Self> {
        let exe = env::current_exe()?;
        let app = exe.parent().context("Installation directory missing")?;
        let root = if portable {
            app.join("data")
        } else {
            let base = env::var_os(if cfg!(windows) {
                "APPDATA"
            } else {
                "XDG_CONFIG_HOME"
            })
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|p| p.join(".config")))
            .context("Use --portable to save alongside the program")?;
            base.join("AccessiClock")
        };
        let mut bundled = app.join("clocks");
        if !bundled.exists() && cfg!(debug_assertions) {
            bundled = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/accessiclock/clocks")
        }
        Ok(Self {
            config: root.join("rust-config.json"),
            user: root.join("clocks"),
            bundled,
            #[cfg(windows)]
            portable,
        })
    }
    fn settings(&self) -> Result<Settings> {
        let legacy = self.config.with_file_name("config.json");
        let s = if self.config.try_exists()? {
            Settings::load(&self.config)?
        } else if legacy.try_exists()? {
            Settings::load(&legacy)?
        } else {
            Settings::default()
        };
        Ok(s)
    }
}

struct App {
    frame: Frame,
    book: Notebook,
    time: StaticText,
    say: Button,
    status: TextCtrl,
    alarm_message: RefCell<Option<String>>,
    form: Form,
    settings: RefCell<Settings>,
    packs: RefCell<Catalog>,
    paths: Paths,
    smoke: bool,
    audio: Audio,
    schedule: RefCell<Scheduler>,
    was_quiet: Cell<bool>,
    timer: Timer<Frame>,
    #[cfg(windows)]
    hotkey: RefCell<Option<windows::Hotkey>>,
    #[cfg(windows)]
    tray: RefCell<Option<Rc<TaskBarIcon>>>,
}

fn advisory(alarm: Option<&str>, warning: &str) -> String {
    match alarm {
        Some(text) => format!("{text} — {warning}"),
        None => warning.into(),
    }
}

impl App {
    fn status(&self, msg: &str) {
        self.alarm_message.take();
        self.status.change_value(msg);
        #[cfg(windows)]
        windows::announce_status(msg);
    }
    fn error(&self, msg: &str) {
        let display = advisory(self.alarm_message.borrow().as_deref(), msg);
        if self.status.get_value() == display {
            return;
        }
        self.status.change_value(&display);
        #[cfg(windows)]
        windows::announce_status(msg);
        eprintln!("{msg}");
        if self.settings.borrow().debug_logging
            && let Ok(mut f) = fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(self.paths.config.with_file_name("accessiclock.log"))
        {
            let _ = writeln!(f, "{} {msg}", Local::now());
        }
    }
    fn report(&self, result: Result<()>) {
        if let Err(err) = result {
            self.error(&format!("{err:#}"))
        }
    }
    fn draft(&self) -> Settings {
        self.form.draft(&self.settings.borrow())
    }
    fn background(&self, s: &Settings) -> Result<()> {
        let packs = self.packs.borrow();
        let p = packs
            .get(&s.clock)
            .or_else(|| packs.get("default"))
            .context("Select an available chime pack")?;
        let sound = if p.has("ambient") {
            Sound::Loop(p.resolve("ambient")?)
        } else if p.has("tock") {
            Sound::Pair(Some([p.resolve("tick")?, p.resolve("tock")?]))
        } else if p.has("ambient_tick") {
            Sound::Pair(Some([
                p.resolve("ambient_tick")?,
                p.resolve("ambient_tock")?,
            ]))
        } else {
            Sound::Pair(None)
        };
        self.audio.play(s, sound, s.tick_volume, Channel::Ambient)
    }
    fn preview(&self) {
        let s = self.settings.borrow();
        let id = if self
            .packs
            .borrow()
            .get(&s.clock)
            .is_some_and(|p| p.has("preview"))
        {
            "preview"
        } else {
            "hour"
        };
        self.report(self.clips(&s, &[id], s.volume))
    }
    fn clips(&self, s: &Settings, ids: &[&str], level: u8) -> Result<()> {
        if level == 0 || ids.is_empty() {
            return Ok(());
        }
        let (paths, warnings) = packs::cues(&self.packs.borrow(), &s.clock, ids);
        if !warnings.is_empty() {
            self.error(&warnings.join(". "))
        }
        if paths.is_empty() {
            return Ok(());
        }
        self.audio.play(s, Sound::Clips(paths), level, Channel::Cue)
    }
    fn read(&self, s: &Settings, t: NaiveDateTime, scheduled: bool) -> Result<()> {
        let text = s.spoken(t);
        if !scheduled {
            self.alarm_message.take();
            self.status.change_value(&text)
        }
        let sound = if s.voice_pack.is_empty() {
            Sound::Speech(text)
        } else {
            let packs = self.packs.borrow();
            let pack = packs
                .get(&s.voice_pack)
                .context("Time voice unavailable. Choose System speech")?;
            let ids = pack.method.context("Expected a Steve's Clock voice")?.ids(
                t.time(),
                s.time_format == "24h",
                scheduled,
                |id| pack.has(id),
            )?;
            Sound::Clips(
                ids.iter()
                    .map(|id| pack.resolve(id))
                    .collect::<Result<_>>()?,
            )
        };
        self.audio.play(s, sound, s.voice_volume, Channel::Voice)
    }
    fn announce(&self) {
        self.report(self.read(&self.settings.borrow(), Local::now().naive_local(), false))
    }
    fn alarm(&self, s: &Settings) {
        self.audio.stop();
        let message = format!("Alarm. {}", s.alarm_spoken_text);
        self.status(&message);
        self.alarm_message.replace(Some(message));
        if s.alarm_sound_enabled {
            self.report(self.clips(s, &["alarm"], s.alarm_volume))
        }
        if !s.alarm_spoken_text.trim().is_empty() {
            self.report(self.audio.play(
                s,
                Sound::Speech(s.alarm_spoken_text.clone()),
                s.alarm_volume,
                Channel::Cue,
            ))
        }
    }
    fn poll(&self) {
        self.form.collect_audio_choices(&self.settings);
        let t = Local::now().naive_local();
        let s = self.settings.borrow();
        let display = t
            .format(if s.time_format == "24h" {
                "%A, %B %-d, %Y    %H:%M:%S"
            } else {
                "%A, %B %-d, %Y    %-I:%M:%S %p"
            })
            .to_string();
        if self.time.get_label() != display {
            self.time.set_label(&display)
        }
        for error in self.audio.errors.try_iter() {
            self.error(&error)
        }
        #[cfg(windows)]
        {
            if self.hotkey.borrow().as_ref().is_some_and(|h| h.pressed()) {
                self.announce()
            }
            if s.minimize_to_tray
                && self.tray.borrow().is_some()
                && self.frame.is_iconized()
                && self.frame.is_shown()
            {
                self.frame.hide()
            }
        }
        let quiet = s.quiet(t);
        if !self.was_quiet.replace(quiet) && quiet {
            self.audio.silence_tick()
        }
        let due = self.schedule.borrow_mut().poll(&s, t);
        if due.alarm {
            self.alarm(&s)
        }
        if due.ambient.is_some() {
            self.report(self.background(&s))
        }
        self.report(self.clips(&s, &due.chimes, s.volume));
        if due.read {
            self.report(self.read(&s, t, true))
        }
    }
    fn save(&self) -> Result<()> {
        let s = self.draft();
        s.validate()?;
        {
            let packs = self.packs.borrow();
            packs.get(&s.clock).context("Select a chime pack")?;
            ensure!(
                s.voice_pack.is_empty() || packs.contains_key(&s.voice_pack),
                "Select an available time voice"
            );
        }
        #[cfg(windows)]
        let change = {
            let old = self.settings.borrow();
            s.global_hotkeys_enabled
                && (self.hotkey.borrow().is_none() || old.speak_time_hotkey != s.speak_time_hotkey)
        };
        #[cfg(windows)]
        let key = if change {
            Some(windows::Hotkey::register(&s.speak_time_hotkey)?)
        } else {
            None
        };
        s.save(&self.paths.config)?;
        #[cfg(windows)]
        {
            if !s.global_hotkeys_enabled || change {
                self.hotkey.replace(key);
            }
        }
        self.audio.stop();
        self.settings.replace(s.clone());
        #[cfg(windows)]
        windows::startup(s.start_with_windows, self.paths.portable)
            .context("Settings saved but could not update Windows startup")?;
        self.status("Settings saved");
        self.book.set_selection(0);
        self.say.set_focus();
        Ok(())
    }
    fn refresh(&self, mut draft: Settings, new: Option<String>) {
        let (packs, errors) = packs::scan(&self.paths.bundled, &self.paths.user);
        trace(self.smoke, "Populating pack controls");
        if let Some(id) = new
            && let Some(pack) = packs.get(&id)
        {
            if pack.method.is_some() {
                draft.voice_pack = id
            } else {
                draft.clock = id
            }
        }
        self.form.refresh(&packs);
        trace(self.smoke, "Restoring settings controls");
        self.form.show(&draft);
        self.packs.replace(packs);
        trace(self.smoke, "Settings restored");
        if !self.frame.is_shown() && errors.is_empty() {
            self.status
                .change_value("Ready. Use Tab to move between controls");
            return;
        }
        if errors.is_empty() {
            self.status("Packs refreshed. Apply to save selections")
        } else {
            self.error(&errors.join(". "))
        }
    }
    fn open_data(&self) -> Result<()> {
        let dir = self.paths.config.parent().context("Missing data folder")?;
        fs::create_dir_all(dir)?;
        ensure!(
            launch_default_application(&dir.to_string_lossy()),
            "Could not open {}",
            dir.display()
        );
        Ok(())
    }
    fn install_zip(&self) -> Result<()> {
        let dlg = FileDialog::builder(&self.frame)
            .with_style(FileDialogStyle::Open | FileDialogStyle::FileMustExist)
            .with_message("Import a single clock pack")
            .with_wildcard("Clock ZIP|*.zip")
            .build();
        if dlg.show_modal() == ID_OK {
            let path = PathBuf::from(dlg.get_path().context("No archive selected")?);
            let id = packs::import_zip(&path, &self.paths.user, &self.packs.borrow())?;
            self.refresh(self.draft(), Some(id))
        }
        Ok(())
    }
    fn remove(&self) -> Result<()> {
        let ids: Vec<_> = self
            .packs
            .borrow()
            .keys()
            .filter(|id| self.paths.user.join(id).is_dir() && !self.paths.bundled.join(id).exists())
            .cloned()
            .collect();
        ensure!(!ids.is_empty(), "No removable user packs");
        let options: Vec<_> = ids.iter().map(String::as_str).collect();
        let dlg = SingleChoiceDialog::builder(
            &self.frame,
            "Choose a pack to move to the .removed folder",
            "Remove user pack",
            &options,
        )
        .build();
        if dlg.show_modal() != ID_OK {
            return Ok(());
        }
        let id = dlg.get_string_selection().context("Select a pack")?;
        let active = self.settings.borrow().clone();
        ensure!(
            id != active.clock && id != active.voice_pack,
            "Apply a different selection before removing the active pack"
        );
        if MessageDialog::builder(
            &self.frame,
            &format!("Move {id} to the .removed folder?"),
            "Remove user pack",
        )
        .with_style(MessageDialogStyle::YesNo | MessageDialogStyle::NoDefault)
        .build()
        .show_modal()
            == ID_YES
        {
            let dest = packs::archive(&self.paths.user, &id)?;
            let mut draft = self.draft();
            if draft.clock == id {
                draft.clock = active.clock
            }
            if draft.voice_pack == id {
                draft.voice_pack = active.voice_pack
            }
            self.refresh(draft, None);
            self.status(&format!("Moved to {}", dest.display()));
        }
        Ok(())
    }
    fn import_pack(&self) -> Result<()> {
        let dlg = DirDialog::builder(
            &self.frame,
            "Choose a pack folder containing clock.json or Steve's WAV files",
            "",
        )
        .build();
        if dlg.show_modal() == ID_OK {
            let path = dlg.get_path().context("No folder selected")?;
            let id = packs::import(
                std::path::Path::new(&path),
                &self.paths.user,
                &self.packs.borrow(),
            )?;
            self.refresh(self.draft(), Some(id));
        }
        Ok(())
    }
    fn config_file(&self, export: bool) -> Result<()> {
        let (title, style) = if export {
            (
                "Export settings",
                FileDialogStyle::Save | FileDialogStyle::OverwritePrompt,
            )
        } else {
            (
                "Import settings for review",
                FileDialogStyle::Open | FileDialogStyle::FileMustExist,
            )
        };
        let dlg = FileDialog::builder(&self.frame)
            .with_message(title)
            .with_style(style)
            .with_wildcard("JSON files|*.json")
            .with_default_file("config.json")
            .build();
        if dlg.show_modal() == ID_OK {
            let path = PathBuf::from(dlg.get_path().context("No file selected")?);
            if export {
                self.draft().save(&path)?;
                self.status("Settings exported")
            } else {
                let mut draft = Settings::load(&path)?;
                // Imported files cannot opt the user into OS integration.
                draft.start_with_windows = self.settings.borrow().start_with_windows;
                draft.global_hotkeys_enabled = false;
                self.form.show(&draft);
                self.status("Imported for review. Apply to save or Cancel to discard");
            }
        }
        Ok(())
    }
    #[cfg(windows)]
    fn setup_tray(self: &Rc<Self>) {
        let icon = TaskBarIcon::builder().build();
        let mut pixels = vec![];
        for y in -16i32..16 {
            for x in -16i32..16 {
                pixels.extend_from_slice(if x * x + y * y > 225 {
                    &[0, 0, 0, 0]
                } else if (x.abs() < 2 && (-11..=1).contains(&y))
                    || (y.abs() < 2 && (0..=9).contains(&x))
                {
                    &[255, 255, 255, 255]
                } else {
                    &[22, 67, 130, 255]
                });
            }
        }
        let Some(bitmap) = Bitmap::from_rgba(&pixels, 32, 32) else {
            return;
        };
        self.frame.set_icon(&bitmap);
        if !icon.set_icon(&bitmap, "AccessiClock") {
            icon.destroy();
            self.error("Tray unavailable. Using taskbar");
            return;
        }
        let weak = Rc::downgrade(self);
        icon.on_left_down(move |_| {
            if let Some(a) = weak.upgrade() {
                a.restore()
            }
        });
        let weak = Rc::downgrade(self);
        icon.on_right_down(move |_| {
            if let Some(a) = weak.upgrade() {
                let mut menu = Menu::builder()
                    .append_item(10001, "&Show AccessiClock", "")
                    .append_item(10002, "Speak &time", "")
                    .append_item(10004, "Test &chime", "")
                    .append_item(10005, "Se&ttings…", "")
                    .append_item(10003, "E&xit", "")
                    .build();
                let tray = a.tray.borrow().clone();
                if let Some(icon) = tray {
                    icon.popup_menu(&mut menu);
                }
            }
        });
        let weak = Rc::downgrade(self);
        icon.on_menu(move |e| {
            if let Some(a) = weak.upgrade() {
                match e.get_id() {
                    10001 => a.restore(),
                    10002 => a.announce(),
                    10004 => a.preview(),
                    10005 => {
                        a.restore();
                        a.book.set_selection(1);
                        a.form.quiet_start.set_focus();
                    }
                    10003 => {
                        a.frame.close(true);
                    }
                    _ => {}
                }
            }
        });
        self.tray.replace(Some(Rc::new(icon)));
    }
    #[cfg(windows)]
    fn restore(&self) {
        self.frame.show(true);
        self.frame.iconize(false);
        self.frame.raise();
        self.book.set_selection(0);
        self.say.set_focus();
    }
}

fn trace(smoke: bool, stage: &str) {
    if smoke {
        eprintln!("Smoke: {stage}");
        let path = env::temp_dir().join(format!("accessiclock-smoke-{}.log", std::process::id()));
        if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{stage}");
        }
    }
}
fn launch(paths: Paths, smoke: bool, passed: Rc<Cell<bool>>) {
    trace(smoke, "Creating window");
    let frame = Frame::builder()
        .with_title("AccessiClock")
        .with_size(Size::new(690, 580))
        .build();
    let panel = Panel::builder(&frame).build();
    let root = column();
    let time = StaticText::builder(&panel)
        .with_label("Current date and time")
        .build();
    add(&root, &time, 0);
    let book = Notebook::builder(&panel).build();
    book.set_name("Clock and settings");
    book.set_accessibility_label("Clock and settings");
    let (home, layout) = page(&book, "Clock");
    let say = button(&home, &layout, "Speak &time (Space)");
    let test = button(&home, &layout, "Test &chime (F5)");
    let calendar = CalendarCtrl::builder(&home).build();
    calendar.set_name("Calendar. Use arrows to select a date");
    calendar.set_accessibility_label("Calendar. Use arrows to select a date");
    add(&layout, &calendar, 1);
    let date = button(&home, &layout, "Speak selected &date");
    home.set_sizer(layout, true);
    trace(smoke, "Creating settings controls");
    let (outputs, updates) = std::sync::mpsc::channel();
    let form = Form::new(&book, smoke, outputs);
    add(&root, &book, 1);
    let buttons = row();
    let apply = button(&panel, &buttons, "&Apply settings");
    let cancel = button(&panel, &buttons, "Ca&ncel changes");
    let stop = button(&panel, &buttons, "&Stop audio");
    let exit = button(&panel, &buttons, "E&xit");
    root.add_sizer(&buttons, 0, SizerFlag::Expand, 0);
    let status = TextCtrl::builder(&panel)
        .with_style(TextCtrlStyle::ReadOnly)
        .build();
    status.set_name("Status");
    status.set_accessibility_label("Status");
    add(&root, &status, 0);
    panel.set_sizer(root, true);
    let outer = column();
    add(&outer, &panel, 1);
    frame.set_sizer(outer, true);
    trace(smoke, "Loading settings");
    let loaded = paths.settings();
    let warning = loaded
        .as_ref()
        .err()
        .map(|e| format!("Cannot load settings. Using defaults until Apply. {e:#}"));
    let settings = loaded.unwrap_or_default();
    trace(smoke, "Starting audio worker and timer");
    let app = Rc::new(App {
        frame,
        book,
        time,
        say,
        status,
        alarm_message: RefCell::new(None),
        form,
        paths,
        smoke,
        settings: RefCell::new(settings.clone()),
        packs: RefCell::new(Catalog::new()),
        audio: Audio::new(updates),
        schedule: RefCell::new(Scheduler::default()),
        was_quiet: Cell::new(false),
        timer: Timer::new(&frame),
        #[cfg(windows)]
        hotkey: RefCell::new(None),
        #[cfg(windows)]
        tray: RefCell::new(None),
    });
    trace(smoke, "Scanning clock packs");
    app.refresh(settings.clone(), None);
    trace(smoke, "Pack scan complete");
    if let Some(msg) = warning {
        app.error(&msg)
    }
    macro_rules! click {
        ($b:expr,$a:ident,$body:expr) => {{
            let $a = app.clone();
            $b.on_click(move |_| $body);
        }};
    }
    click!(say, a, a.announce());
    click!(test, a, a.preview());
    click!(date, a, {
        if let Some(d) = calendar.get_date()
            && let Some(d) = NaiveDate::from_ymd_opt(d.year(), d.month().into(), d.day() as u32)
        {
            let text = d.format("%A, %B %-d, %Y").to_string();
            a.alarm_message.take();
            a.status.change_value(&text);
            let s = a.settings.borrow();
            a.report(
                a.audio
                    .play(&s, Sound::Speech(text), s.voice_volume, Channel::Voice),
            );
        }
    });
    click!(apply, a, {
        if let Err(e) = a.save() {
            let msg = format!("{e:#}");
            a.error(&msg);
            MessageDialog::builder(&frame, &msg, "AccessiClock settings")
                .build()
                .show_modal();
            if msg.starts_with("Quiet hours") {
                book.set_selection(1);
                if msg.contains("start") {
                    a.form.quiet_start.set_focus()
                } else {
                    a.form.quiet_end.set_focus()
                }
            }
        }
    });
    click!(cancel, a, {
        a.form.show(&a.settings.borrow());
        a.status("Changes discarded");
        book.set_selection(0);
        say.set_focus()
    });
    click!(stop, a, {
        a.audio.stop();
        a.status("Playback stopped")
    });
    exit.on_click(move |_| {
        frame.close(true);
    });
    click!(app.form.preview, a, {
        let s = a.draft();
        let id = a.form.sound.get_string_selection().unwrap_or_default();
        let ambient = matches!(id.as_str(), "ambient" | "tock");
        let level = if ambient {
            s.tick_volume
        } else if id == "alarm" {
            s.alarm_volume
        } else {
            s.volume
        };
        a.report(a.clips(&s, &[&id], level))
    });
    click!(app.form.test_alarm, a, a.alarm(&a.draft()));
    click!(app.form.refresh, a, a.refresh(a.draft(), None));
    click!(app.form.import, a, a.report(a.import_pack()));
    click!(app.form.zip, a, a.report(a.install_zip()));
    click!(app.form.archive, a, a.report(a.remove()));
    click!(app.form.logs, a, a.report(a.open_data()));
    click!(app.form.reset, a, {
        a.form.show(&Settings::default());
        a.status("Defaults ready for review. Apply to save")
    });
    click!(
        app.form.test_voice,
        a,
        a.report(a.read(&a.draft(), Local::now().naive_local(), false))
    );
    click!(app.form.load, a, a.report(a.config_file(false)));
    click!(app.form.export, a, a.report(a.config_file(true)));
    let a = app.clone();
    frame.bind_internal(EventType::CHAR_HOOK, move |e: Event| {
        let key = e.get_key_code().unwrap_or_default();
        match (e.cmd_down(), key) {
            (false, WXK_F5) => a.preview(),
            (true, 44) => {
                book.set_selection(1);
                a.form.quiet_start.set_focus()
            }
            (true, 68) => {
                book.set_selection(3);
                a.form.focus_device()
            }
            (true, 83) => a.report(a.save()),
            _ => {
                e.skip(true);
                return;
            }
        }
        e.skip(false)
    });
    let a = app.clone();
    frame.bind_internal(EventType::ACTIVATE, move |e: Event| {
        e.skip(true);
        if a.settings.borrow().announce_on_focus
            && wxdragon::event::window_events::ActivateEventData::new(e).is_active()
        {
            a.announce()
        }
    });
    let a = app.clone();
    frame.bind_internal(EventType::CLOSE_WINDOW, move |e: Event| {
        #[cfg(windows)]
        if e.can_veto() && a.settings.borrow().minimize_to_tray && a.tray.borrow().is_some() {
            e.veto();
            a.frame.hide();
            return;
        }
        trace(smoke, "Closing window");
        a.timer.stop();
        a.audio.stop();
        #[cfg(windows)]
        {
            a.hotkey.take();
            if let Some(icon) = a.tray.take() {
                icon.remove_icon();
                icon.destroy()
            }
        }
        if let Some(wx) = wxdragon::app::get_app_instance() {
            wx.exit_main_loop()
        }
        e.skip(true);
    });
    #[cfg(windows)]
    {
        trace(smoke, "Creating tray icon");
        app.setup_tray();
        if settings.global_hotkeys_enabled {
            match windows::Hotkey::register(&settings.speak_time_hotkey) {
                Ok(key) => {
                    app.hotkey.replace(Some(key));
                }
                Err(e) => app.error(&format!("{e:#}")),
            }
        }
    }
    trace(smoke, "Showing frame");
    frame.show(true);
    book.set_selection(0);
    say.set_focus();
    if !smoke && settings.start_minimized {
        frame.iconize(true)
    }
    if settings.play_startup_sound && !settings.quiet(Local::now().naive_local()) {
        app.report(app.clips(&settings, &["startup"], settings.volume))
    }
    let a = app.clone();
    let mut ticks = 0;
    app.timer.on_tick(move |_| {
        if smoke && ticks == 0 {
            trace(smoke, "First timer event");
        }
        a.poll();
        if smoke {
            ticks += 1;
            if ticks == 5 {
                let valid = say.has_focus()
                    && a.form.quiet_start.get_name().contains("Quiet hours start")
                    && a.form.quiet_end.get_name().contains("Quiet hours end")
                    && a.packs.borrow().contains_key("default")
                    && time.get_label().contains(':')
                    && a.draft().validate().is_ok();
                eprintln!(
                    "Native smoke: focus={}, time={}, checks={valid}",
                    say.has_focus(),
                    time.get_label()
                );
                passed.set(valid);
                trace(
                    smoke,
                    &format!("Window checks passed: {valid}, focus: {}", say.has_focus()),
                );
                frame.close(true);
            }
        }
    });
    app.timer.start(200, false);
}

fn main() -> Result<()> {
    let portable = env::args_os().any(|s| s == "--portable");
    let smoke = env::args_os().any(|s| s == "--smoke-test");
    trace(smoke, "Entered main");
    let paths = Paths::new(portable)?;
    let passed = Rc::new(Cell::new(false));
    let flag = passed.clone();
    wxdragon::main(move |_| launch(paths, smoke, flag)).map_err(|e| anyhow::anyhow!("{e}"))?;
    trace(smoke, "Event loop finished");
    ensure!(!smoke || passed.get(), "Native smoke checks failed");
    Ok(())
}

#[test]
fn alarm_text_survives_pack_and_device_advisories() {
    for msg in ["gone: using default alarm", "Selected device unavailable"] {
        assert_eq!(
            advisory(Some("Alarm. Breakfast"), msg),
            format!("Alarm. Breakfast — {msg}")
        );
        assert_eq!(advisory(None, msg), msg);
    }
}
